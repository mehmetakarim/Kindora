//! `RestrictionSurface` — Win32 tanılama penceresi ve iş parçacıkları
//! (P1.E.6A, ADR-0016 §18).
//!
//! Pencere **bilerek zararsızdır**: normal boyut, başlık çubuğu ve kapatma
//! düğmesi var; `WS_EX_TOPMOST` yok; `SW_SHOWNOACTIVATE` ile gösterilir ve
//! `WS_EX_NOACTIVATE` taşır (odak almaz); girdi okumaz, kanca kurmaz, başka
//! pencereye veya sürece dokunmaz. Gerektiğinde oluşturulur, gizlenmesi
//! gerektiğinde **yok edilir** (gizli pencere bırakılmaz).

use super::{
    render, render_full, watchdog_action, Controller, Desired, Observation, StatusSource,
    SurfaceOptions, Verdict, WatchdogAction, POLL_INTERVAL, UI_TICK, WATCHDOG_EXIT_CODE,
    WATCHDOG_TICK, WINDOW_TITLE, WINDOW_TITLE_FULL,
};
use crate::log_event;
use ipc_protocol::now_ms;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject, InvalidateRect,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, COLOR_WINDOW, DEFAULT_CHARSET,
    DEFAULT_GUI_FONT, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, HBRUSH, HDC, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    ShowWindow, SystemParametersInfoW, TranslateMessage, CW_USEDEFAULT, MSG, SPI_GETWORKAREA,
    SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_OVERLAPPED, WS_SYSMENU,
};

/// Pencere sınıfı (testler ve CI pencereyi bununla bulur).
pub const WINDOW_CLASS: &str = "KindoraRestrictionSurfaceDev";
/// Pencere boyutu (piksel). Tam ekran değildir.
pub const WINDOW_WIDTH: i32 = 520;
pub const WINDOW_HEIGHT: i32 = 300;
/// Watchdog'un pencereye gönderdiği "kapan" iletisi.
const WM_FORCE_HIDE: u32 = WM_APP + 1;
/// Test kancalarının bir takılmayı en çok sürdürebileceği süre.
const MAX_STALL: Duration = Duration::from_secs(120);

/// İş parçacıkları arasında paylaşılan durum.
struct Inner {
    controller: Mutex<Controller>,
    /// Çizilecek metin blokları (normal pencere: tek blok; tam boyut: altı).
    text: Mutex<Vec<Vec<u16>>>,
    /// Tam boyutlu görünüm (P1.E.6B.1; yalnız DEV/CI bayrağıyla).
    full_size: bool,
    base: Instant,
    /// Watchdog'un kilitsiz okuduğu değerler. `proof_ms`: kanıtın alındığı an
    /// (`base`'ten beri ms) + 1; 0 = kanıt yok. `untrusted_since_ms`: kanıtın
    /// kaybolduğu an.
    proof_ms: AtomicU64,
    untrusted_since_ms: AtomicU64,
    ui_beat_ms: AtomicU64,
    hwnd: AtomicIsize,
    shutdown: Arc<AtomicBool>,
    terminations: AtomicU64,
    /// DEV takılma bayrakları. Dosyaları yalnız `surface-dev-flags` iş
    /// parçacığı okur; UI ve sorgu iş parçacıkları yalnız bu atomikleri okur
    /// (dosya sistemi gecikmesi onları bloke edemez; OBS-016).
    stall_ui: AtomicBool,
    stall_query: AtomicBool,
    ui: UiCounters,
}

/// UI adım aralığı dağılımının üst sınırları (ms); son kova "daha uzun".
pub const UI_GAP_BUCKETS_MS: [u64; 4] = [250, 500, 1000, 3000];

/// UI iş parçacığının kilitsiz sayaçları (enjekte edilmiş takılmalar hariç).
#[derive(Default)]
struct UiCounters {
    ticks: AtomicU64,
    gap_buckets: [AtomicU64; 5],
    gap_max_ms: AtomicU64,
    step_max_us: AtomicU64,
    injected_stalls: AtomicU64,
}

/// [`UiCounters`] anlık görüntüsü.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiMetrics {
    /// Zamanlayıcı adımı sayısı.
    pub ticks: u64,
    /// İki adım arasındaki süre: ≤ 250, ≤ 500, ≤ 1000, ≤ 3000, > 3000 ms.
    pub gap_buckets: [u64; 5],
    pub gap_max_ms: u64,
    /// Bir adımın kendi süresinin en yükseği (µs).
    pub step_max_us: u64,
    /// Test bayrağıyla bilerek takılan adım sayısı (dağılıma katılmaz).
    pub injected_stalls: u64,
}

impl UiCounters {
    fn snapshot(&self) -> UiMetrics {
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        UiMetrics {
            ticks: l(&self.ticks),
            gap_buckets: [
                l(&self.gap_buckets[0]),
                l(&self.gap_buckets[1]),
                l(&self.gap_buckets[2]),
                l(&self.gap_buckets[3]),
                l(&self.gap_buckets[4]),
            ],
            gap_max_ms: l(&self.gap_max_ms),
            step_max_us: l(&self.step_max_us),
            injected_stalls: l(&self.injected_stalls),
        }
    }
}

/// UI iş parçacığının kaydetmek istediği, 1 sn'yi aşan adım boşluğu. Kaydı
/// sorgu iş parçacığı yazar: UI iş parçacığı bunun için dosyaya dokunmaz.
struct UiGap {
    at_ms: u64,
    gap_ms: u64,
    step_us: u64,
    lock_us: u64,
}

impl Inner {
    fn ms(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }
}

/// Süreçte aynı anda tek ekran vardır; pencere yordamı buradan erişir.
static CURRENT: Mutex<Option<Arc<Inner>>> = Mutex::new(None);

fn current() -> Option<Arc<Inner>> {
    CURRENT.lock().ok().and_then(|c| c.clone())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let inner = current();
            let blocks = inner
                .as_ref()
                .and_then(|i| i.text.lock().ok().map(|t| t.clone()))
                .unwrap_or_default();
            let full = inner.is_some_and(|i| i.full_size);
            // SAFETY: standart boyama; yapılar bu çağrı boyunca yaşar.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                if full {
                    paint_full(hdc, &rc, &blocks);
                } else {
                    rc.left += 16;
                    rc.top += 14;
                    rc.right -= 16;
                    SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
                    SetBkMode(hdc, TRANSPARENT as _);
                    if let Some(text) = blocks.first().filter(|t| t.len() > 1) {
                        DrawTextW(
                            hdc,
                            text.as_ptr(),
                            (text.len() - 1) as i32,
                            &mut rc,
                            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
                        );
                    }
                }
                EndPaint(hwnd, &ps);
            }
            0
        }
        // Tam boyutta arka planı boyama kendisi çizer (titreme olmasın).
        WM_ERASEBKGND if current().is_some_and(|i| i.full_size) => 1,
        // Kullanıcı pencereyi kapattı: yalnız pencere kapanır; agent'ın
        // kısıtlama durumuna dokunulmaz.
        WM_CLOSE => {
            if let Some(i) = current() {
                if let Ok(mut c) = i.controller.lock() {
                    c.dismissed_by_user();
                }
                log_event("surface_dismissed_by_user", &[]);
            }
            // SAFETY: kendi penceremiz.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_FORCE_HIDE => {
            // SAFETY: kendi penceremiz.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            if let Some(i) = current() {
                i.hwnd.store(0, Ordering::SeqCst);
                if let Ok(mut c) = i.controller.lock() {
                    c.window_hidden();
                }
            }
            0
        }
        // SAFETY: Windows'un verdiği parametrelerle varsayılan işleyici.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// `0x00BBGGRR` renk değeri.
const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

// Onaylı tasarım tokenlarından sakin renkler (danger rengi yoktur).
const FULL_BG: u32 = rgb(0xF7, 0xF9, 0xFC);
const FULL_INK: u32 = rgb(0x1A, 0x20, 0x33);
const FULL_INK_2: u32 = rgb(0x4A, 0x53, 0x70);
const FULL_INK_3: u32 = rgb(0x5D, 0x66, 0x80);
const FULL_PRIMARY: u32 = rgb(0x52, 0x65, 0xD8);
const FULL_PRIMARY_TEXT: u32 = rgb(0x3F, 0x50, 0xB8);
const FULL_DEV: u32 = rgb(0x8A, 0x5A, 0x0C);

/// Tam boyutlu görünümün blok yerleşimi: (üst, alt) istemci yüksekliğinin
/// binde biri; yazı yüksekliği istemci yüksekliğinin binde biri (en az piksel);
/// kalınlık; renk. Sıra [`super::FullText::blocks`] ile aynıdır. Yazı boyutu
/// pencere yüksekliğiyle ölçeklenir; hareket (animasyon) yoktur.
const FULL_LAYOUT: [(i32, i32, i32, i32, i32, u32); 6] = [
    (20, 80, 26, 14, 600, FULL_DEV),
    (150, 290, 110, 40, 700, FULL_PRIMARY),
    (300, 400, 64, 26, 600, FULL_INK),
    (420, 590, 34, 16, 400, FULL_INK_2),
    (610, 720, 72, 28, 700, FULL_PRIMARY_TEXT),
    (800, 960, 26, 14, 400, FULL_INK_3),
];

/// Tam boyutlu görünümü bellekte çizer ve tek seferde ekrana aktarır.
///
/// # Safety
/// `hdc` geçerli bir boyama bağlamı olmalıdır.
unsafe fn paint_full(hdc: HDC, rc: &RECT, blocks: &[Vec<u16>]) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let face = wide("Segoe UI");
    // SAFETY: oluşturulan her GDI nesnesi bu işlev içinde seçilir, geri
    // bırakılır ve silinir.
    unsafe {
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem, bmp);
        let brush = CreateSolidBrush(FULL_BG);
        let all = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        FillRect(mem, &all, brush);
        DeleteObject(brush);
        SetBkMode(mem, TRANSPARENT as _);
        let margin = w / 8;
        for (text, (top, bottom, size, min_px, weight, color)) in blocks.iter().zip(FULL_LAYOUT) {
            if text.len() <= 1 {
                continue;
            }
            let px = (h * size / 1000).max(min_px);
            let font = CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                face.as_ptr(),
            );
            let old_font = SelectObject(mem, font);
            SetTextColor(mem, color);
            let mut area = RECT {
                left: margin,
                top: h * top / 1000,
                right: w - margin,
                bottom: h * bottom / 1000,
            };
            DrawTextW(
                mem,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
            );
            SelectObject(mem, old_font);
            DeleteObject(font);
        }
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        DeleteObject(bmp);
        DeleteDC(mem);
    }
}

fn register_class() {
    let class = wide(WINDOW_CLASS);
    // SAFETY: geçerli sınıf yapısı. Sınıf zaten kayıtlıysa çağrı başarısız
    // olur; pencere oluşturma yine çalışır.
    unsafe {
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: (COLOR_WINDOW + 1) as usize as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}

/// Birincil monitörün çalışma alanı (görev çubuğu hariç): (sol, üst, genişlik,
/// yükseklik). Okunamazsa `None`.
pub fn primary_work_area() -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: çıktı işaretçisi geçerli bir RECT'tir.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rc as *mut RECT as *mut core::ffi::c_void,
            0,
        )
    };
    (ok != 0 && rc.right > rc.left && rc.bottom > rc.top).then_some((
        rc.left,
        rc.top,
        rc.right - rc.left,
        rc.bottom - rc.top,
    ))
}

/// Pencereyi oluşturur; **göstermez**. Çağıran önce kaydı günceller, sonra
/// [`show_window`] ile gösterir: pencereyi görünür bulan herkes tutarlı bir
/// iç durum görür.
///
/// `full_size`: pencere yalnız **birincil** monitörün çalışma alanını kaplar.
/// İki görünümde de biçem aynıdır: başlık çubuğu ve kapatma düğmesi vardır,
/// `WS_EX_TOPMOST` yoktur, `WS_EX_NOACTIVATE` vardır (odak almaz). Çalışma
/// alanı okunamazsa normal boyut kullanılır (ekranı kaplamaz: güvenli yön).
fn create_window(full_size: bool) -> HWND {
    let class = wide(WINDOW_CLASS);
    let area = full_size.then(primary_work_area).flatten();
    let title = wide(if area.is_some() {
        WINDOW_TITLE_FULL
    } else {
        WINDOW_TITLE
    });
    let (x, y, w, h) = area.unwrap_or((CW_USEDEFAULT, CW_USEDEFAULT, WINDOW_WIDTH, WINDOW_HEIGHT));
    // SAFETY: dizeler çağrı boyunca yaşar; üst pencere ve menü yok.
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    }
}

/// Pencereyi odak almadan gösterir.
fn show_window(hwnd: HWND) {
    // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
}

/// Bayrak kalktığında (veya süre dolduğunda) döner; bayrak hiç yoksa hemen.
/// Yalnız bir atomik okur: dosya sistemine dokunmaz.
fn stalled(flag: &AtomicBool, shutdown: &AtomicBool) -> bool {
    let started = Instant::now();
    let mut any = false;
    while flag.load(Ordering::SeqCst)
        && started.elapsed() < MAX_STALL
        && !shutdown.load(Ordering::SeqCst)
    {
        any = true;
        thread::sleep(Duration::from_millis(50));
    }
    any
}

/// DEV takılma bayraklarının okunma aralığı.
const DEV_FLAG_POLL: Duration = Duration::from_millis(50);

/// Yalnız DEV/CI: takılma işaret dosyalarını izler ve atomiklere yansıtır.
/// Hiçbir bayrak verilmemişse bu iş parçacığı **başlatılmaz**.
///
/// `stall_diag` dosyası varken bu iş parçacığının kendisi takılır (yavaş veya
/// donmuş dosya sistemi / tanılama benzetimi): atomikler güncellenmez, UI ve
/// sorgu iş parçacıkları bundan etkilenmemelidir.
fn dev_flags_thread(inner: Arc<Inner>, opts: SurfaceOptions) {
    let exists = |p: &Option<std::path::PathBuf>| p.as_ref().is_some_and(|p| p.exists());
    while !inner.shutdown.load(Ordering::SeqCst) {
        if exists(&opts.stall_diag) {
            log_event("surface_diag_stall_started", &[]);
            let started = Instant::now();
            while exists(&opts.stall_diag)
                && started.elapsed() < MAX_STALL
                && !inner.shutdown.load(Ordering::SeqCst)
            {
                thread::sleep(DEV_FLAG_POLL);
            }
            log_event(
                "surface_diag_stall_ended",
                &[("stalled_ms", started.elapsed().as_millis().to_string())],
            );
        }
        inner
            .stall_ui
            .store(exists(&opts.stall_ui), Ordering::SeqCst);
        inner
            .stall_query
            .store(exists(&opts.stall_query), Ordering::SeqCst);
        thread::sleep(DEV_FLAG_POLL);
    }
}

/// UI adımları arasındaki bu süreyi aşan boşluk tanılama için kaydedilir.
const UI_GAP_LOG_MS: u64 = 1000;

/// UI iş parçacığının bir adımı: kararı uygular.
///
/// Bu adımda dosya sistemi çağrısı ve kayıt yazımı **yoktur** (yalnız pencere
/// durumu değiştiğinde bir satır yazılır). `last_tick`: önceki adımın anı.
fn ui_tick(inner: &Inner, hwnd: &mut HWND, last_tick: &mut u64, gaps: &mpsc::Sender<UiGap>) {
    let entered = inner.ms();
    let step_started = Instant::now();
    let injected = stalled(&inner.stall_ui, &inner.shutdown);
    if injected {
        inner.ui.injected_stalls.fetch_add(1, Ordering::Relaxed);
        log_event("surface_ui_stall_ended", &[]);
    }
    inner.ui_beat_ms.store(inner.ms(), Ordering::SeqCst);
    // Pencere, pencere yordamında (kullanıcı / watchdog) yok edilmiş olabilir.
    if inner.hwnd.load(Ordering::SeqCst) == 0 {
        *hwnd = std::ptr::null_mut();
    }
    let now = Instant::now();
    let lock_started = Instant::now();
    let desired = match inner.controller.lock() {
        Ok(c) => c.desired(now),
        Err(_) => Desired::Hide("internal_error".into()),
    };
    let lock_us = lock_started.elapsed().as_micros() as u64;
    // Ölçüm: adım aralığı ve adımın buraya kadarki süresi (yalnız atomikler).
    let prev = std::mem::replace(last_tick, entered);
    if injected {
        // Bilerek takılan adım ve ondan sonraki aralık dağılıma katılmaz.
        *last_tick = inner.ms();
    } else {
        let step_us = step_started.elapsed().as_micros() as u64;
        inner.ui.ticks.fetch_add(1, Ordering::Relaxed);
        inner.ui.step_max_us.fetch_max(step_us, Ordering::Relaxed);
        if prev != 0 {
            let gap = entered.saturating_sub(prev);
            let bucket = UI_GAP_BUCKETS_MS
                .iter()
                .position(|&limit| gap <= limit)
                .unwrap_or(UI_GAP_BUCKETS_MS.len());
            inner.ui.gap_buckets[bucket].fetch_add(1, Ordering::Relaxed);
            inner.ui.gap_max_ms.fetch_max(gap, Ordering::Relaxed);
            if gap > UI_GAP_LOG_MS {
                // Kaydı sorgu iş parçacığı yazar; gönderme bloke olmaz.
                let _ = gaps.send(UiGap {
                    at_ms: now_ms(),
                    gap_ms: gap,
                    step_us,
                    lock_us,
                });
            }
        }
    }
    match desired {
        Desired::Show(view) => {
            let text: Vec<Vec<u16>> = if inner.full_size {
                render_full(&view)
                    .blocks()
                    .iter()
                    .map(|b| wide(b))
                    .collect()
            } else {
                vec![wide(&render(&view))]
            };
            let changed = inner.text.lock().is_ok_and(|mut t| {
                let changed = *t != text;
                *t = text;
                changed
            });
            if hwnd.is_null() {
                let created = create_window(inner.full_size);
                if created.is_null() {
                    log_event(
                        "surface_window_failed",
                        &[("error", std::io::Error::last_os_error().to_string())],
                    );
                    return;
                }
                *hwnd = created;
                inner.hwnd.store(created as isize, Ordering::SeqCst);
                let created_n = inner.controller.lock().map_or(0, |mut c| {
                    c.window_shown();
                    c.stats.windows_created
                });
                show_window(created);
                log_event(
                    "surface_shown",
                    &[
                        ("request_id", view.request_id.to_string()),
                        ("remaining_ms", view.remaining_ms.to_string()),
                        ("snapshot_age_ms", view.snapshot_age_ms.to_string()),
                        ("windows_created", created_n.to_string()),
                        (
                            "size",
                            if inner.full_size { "full" } else { "normal" }.into(),
                        ),
                    ],
                );
            } else if changed {
                // SAFETY: kendi penceremiz; tüm istemci alanı yeniden boyanır.
                // Tam boyutta arka plan silinmez (boyama tek seferde aktarır).
                unsafe { InvalidateRect(*hwnd, std::ptr::null(), i32::from(!inner.full_size)) };
            }
        }
        Desired::Hide(reason) => {
            if !hwnd.is_null() {
                // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
                unsafe { DestroyWindow(*hwnd) };
                *hwnd = std::ptr::null_mut();
                log_event("surface_hidden", &[("reason", reason)]);
            }
        }
    }
}

fn ui_thread(inner: Arc<Inner>, gaps: mpsc::Sender<UiGap>) {
    register_class();
    let mut hwnd: HWND = std::ptr::null_mut();
    let mut last_tick = 0u64;
    // SAFETY: iş parçacığı zamanlayıcısı (pencere yok) ve standart ileti döngüsü.
    unsafe {
        let timer = SetTimer(std::ptr::null_mut(), 0, UI_TICK.as_millis() as u32, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            // "UI yaşı" ileti döngüsünün canlılığıdır: döngü herhangi bir ileti
            // aldıysa yanıt veriyordur. Zamanlayıcı iletisi düşük önceliklidir;
            // başka iletiler işlenirken gecikmesi takılma sayılmaz.
            inner.ui_beat_ms.store(inner.ms(), Ordering::SeqCst);
            if msg.hwnd.is_null() && msg.message == WM_TIMER {
                if inner.shutdown.load(Ordering::SeqCst) {
                    PostQuitMessage(0);
                    continue;
                }
                ui_tick(&inner, &mut hwnd, &mut last_tick, &gaps);
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        KillTimer(std::ptr::null_mut(), timer);
        // Temiz kapanış: pencere bırakılmaz.
        let open = inner.hwnd.load(Ordering::SeqCst);
        if open != 0 {
            DestroyWindow(open as HWND);
            log_event("surface_hidden", &[("reason", "helper_stopping".into())]);
        }
    }
}

fn log_ui_gaps(gaps: &mpsc::Receiver<UiGap>) {
    while let Ok(g) = gaps.try_recv() {
        log_event(
            "surface_ui_gap",
            &[
                ("at_ms", g.at_ms.to_string()),
                ("gap_ms", g.gap_ms.to_string()),
                ("step_us", g.step_us.to_string()),
                ("lock_us", g.lock_us.to_string()),
            ],
        );
    }
}

fn query_thread(inner: Arc<Inner>, mut source: Box<dyn StatusSource>, gaps: mpsc::Receiver<UiGap>) {
    let mut last_verdict = String::new();
    let mut last_stats = Instant::now();
    while !inner.shutdown.load(Ordering::SeqCst) {
        let started = Instant::now();
        if stalled(&inner.stall_query, &inner.shutdown) {
            log_event("surface_query_stall_ended", &[]);
        }
        let obs = source.poll();
        let now = Instant::now();
        let (verdict, proof_at) = match inner.controller.lock() {
            Ok(mut c) => {
                let v = c.observe(&obs, now, now_ms());
                (v, c.proof_at())
            }
            Err(_) => (Verdict::Untrusted("internal_error".into()), None),
        };
        // Watchdog için kilitsiz iz.
        match proof_at {
            Some(at) => {
                let ms = at.saturating_duration_since(inner.base).as_millis() as u64;
                inner.proof_ms.store(ms + 1, Ordering::SeqCst);
            }
            None => {
                if inner.proof_ms.swap(0, Ordering::SeqCst) != 0 {
                    inner.untrusted_since_ms.store(inner.ms(), Ordering::SeqCst);
                }
            }
        }
        // Yalnız değerlendirme değiştiğinde kaydedilir.
        let label = match &verdict {
            Verdict::Restricted(p) => format!("restricted:{}", p.request_id),
            Verdict::NotRestricted { code, .. } => (*code).to_string(),
            Verdict::Untrusted(reason) => format!("untrusted:{reason}"),
        };
        if label != last_verdict {
            let rtt = match &obs {
                Observation::Status { rtt, .. } => rtt.as_micros().to_string(),
                Observation::Disconnected(_) => "-".into(),
            };
            log_event(
                "surface_observed",
                &[("verdict", label.clone()), ("rtt_us", rtt)],
            );
            last_verdict = label;
        }
        if last_stats.elapsed() >= Duration::from_secs(30) {
            last_stats = Instant::now();
            log_stats(&inner);
        }
        // Sabit aralık; sorgu süresi aralıktan düşülür. Yoğun döngü olmaz.
        let wait = POLL_INTERVAL.saturating_sub(started.elapsed());
        let end = Instant::now() + wait.max(Duration::from_millis(100));
        while Instant::now() < end && !inner.shutdown.load(Ordering::SeqCst) {
            log_ui_gaps(&gaps);
            thread::sleep(Duration::from_millis(25));
        }
    }
    log_ui_gaps(&gaps);
}

fn log_stats(inner: &Inner) {
    // Kilit yalnız kopyalamak için tutulur; kayıt yazılırken **bırakılmıştır**
    // (yavaş bir dosya yazımı UI iş parçacığını kilitte bekletmesin).
    let Ok(s) = inner.controller.lock().map(|c| c.stats) else {
        return;
    };
    let ui = inner.ui.snapshot();
    let avg = s.rtt_total_us.checked_div(s.status_replies).unwrap_or(0);
    let gaps = ui
        .gap_buckets
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("/");
    log_event(
        "surface_stats",
        &[
            ("polls", s.polls.to_string()),
            ("replies", s.status_replies.to_string()),
            ("rtt_avg_us", avg.to_string()),
            ("rtt_max_us", s.rtt_max_us.to_string()),
            ("windows_created", s.windows_created.to_string()),
            ("windows_closed", s.windows_closed.to_string()),
            ("dismissed", s.dismissed_by_user.to_string()),
            ("uptime_ms", inner.ms().to_string()),
            ("ui_ticks", ui.ticks.to_string()),
            ("ui_gaps_le250_le500_le1000_le3000_gt3000", gaps),
            ("ui_gap_max_ms", ui.gap_max_ms.to_string()),
            ("ui_step_max_us", ui.step_max_us.to_string()),
            ("ui_injected_stalls", ui.injected_stalls.to_string()),
        ],
    );
}

/// Watchdog. Kilit almaz: UI veya sorgu iş parçacığı bir kilidi tutarak
/// takılsa bile çalışır. Pencerenin görünürlüğünü işletim sisteminden okur.
fn watchdog_thread(inner: Arc<Inner>, terminate: Arc<dyn Fn() + Send + Sync>) {
    let mut asked = false;
    let mut warned_ui = false;
    while !inner.shutdown.load(Ordering::SeqCst) {
        thread::sleep(WATCHDOG_TICK);
        let now = inner.ms();
        let hwnd = inner.hwnd.load(Ordering::SeqCst);
        // SAFETY: yalnız durum sorgusu; ileti göndermez, bloke olmaz.
        let visible = hwnd != 0 && unsafe { IsWindowVisible(hwnd as HWND) } != 0;
        let proof = inner.proof_ms.load(Ordering::SeqCst);
        let untrusted_for = if proof != 0 {
            // Kanıt var ama sorgu iş parçacığı takılmış olabilir: yaşı sayılır.
            now.saturating_sub(proof - 1)
        } else {
            now.saturating_sub(inner.untrusted_since_ms.load(Ordering::SeqCst))
        };
        let beat_age = now.saturating_sub(inner.ui_beat_ms.load(Ordering::SeqCst));
        if visible && beat_age > 3_000 && !warned_ui {
            warned_ui = true;
            log_event(
                "surface_watchdog",
                &[
                    ("action", "ui_unresponsive".into()),
                    ("ui_beat_age_ms", beat_age.to_string()),
                ],
            );
        } else if beat_age <= 3_000 {
            warned_ui = false;
        }
        match watchdog_action(visible, Duration::from_millis(untrusted_for)) {
            WatchdogAction::None => asked = false,
            WatchdogAction::ForceHide => {
                if !asked {
                    asked = true;
                    log_event(
                        "surface_watchdog",
                        &[
                            ("action", "force_hide".into()),
                            ("untrusted_ms", untrusted_for.to_string()),
                            ("ui_beat_age_ms", beat_age.to_string()),
                        ],
                    );
                    // SAFETY: ileti kuyruğa konur; çağrı bloke olmaz.
                    unsafe { PostMessageW(hwnd as HWND, WM_FORCE_HIDE, 0, 0) };
                }
            }
            WatchdogAction::Terminate => {
                log_event(
                    "surface_watchdog",
                    &[
                        ("action", "terminate".into()),
                        ("untrusted_ms", untrusted_for.to_string()),
                        ("ui_beat_age_ms", beat_age.to_string()),
                    ],
                );
                inner.terminations.fetch_add(1, Ordering::SeqCst);
                terminate();
                // Testlerde sonlandırma yerine geçen işlev döner: yinelenmesin.
                thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

/// Süreci hemen sonlandırır; pencereleri işletim sistemi kaldırır.
fn terminate_process() {
    // SAFETY: kendi sürecimiz. Çıkış işleyicileri çalıştırılmaz (takılabilirler).
    unsafe { TerminateProcess(GetCurrentProcess(), WATCHDOG_EXIT_CODE) };
}

/// Ekranın kilitsiz okunan anlık durumu (dış gözetmenin kalp atışı için).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beat {
    /// İşletim sistemine göre pencere görünür mü.
    pub visible: bool,
    /// UI iş parçacığının son adımından beri geçen süre.
    pub ui_age_ms: u64,
    /// Kanıtın yaşı; kanıt yoksa `None`.
    pub proof_age_ms: Option<u64>,
}

/// [`Beat`] üreten, başka iş parçacığına taşınabilen tutamak. Yalnız atomikleri
/// ve işletim sisteminin pencere durumunu okur; hiçbir kilidi beklemez.
#[derive(Clone)]
pub struct BeatSource(Arc<Inner>);

impl BeatSource {
    pub fn beat(&self) -> Beat {
        let now = self.0.ms();
        let hwnd = self.0.hwnd.load(Ordering::SeqCst);
        // SAFETY: yalnız durum sorgusu; ileti göndermez, bloke olmaz.
        let visible = hwnd != 0 && unsafe { IsWindowVisible(hwnd as HWND) } != 0;
        let proof = self.0.proof_ms.load(Ordering::SeqCst);
        Beat {
            visible,
            ui_age_ms: now.saturating_sub(self.0.ui_beat_ms.load(Ordering::SeqCst)),
            proof_age_ms: (proof != 0).then(|| now.saturating_sub(proof - 1)),
        }
    }
}

/// Çalışan ekran. Düşerken iş parçacıklarını durdurur ve pencereyi kapatır.
pub struct SurfaceHandle {
    inner: Arc<Inner>,
    threads: Vec<JoinHandle<()>>,
}

impl SurfaceHandle {
    pub fn state(&self) -> super::SurfaceState {
        self.inner
            .controller
            .lock()
            .map_or(super::SurfaceState::Unavailable, |c| {
                c.state(Instant::now())
            })
    }

    pub fn stats(&self) -> super::Stats {
        self.inner
            .controller
            .lock()
            .map(|c| c.stats)
            .unwrap_or_default()
    }

    /// UI iş parçacığının adım ölçümleri (kilitsiz).
    pub fn ui_metrics(&self) -> UiMetrics {
        self.inner.ui.snapshot()
    }

    /// Kilitsiz durum okuyucusu (kalp atışı iş parçacığı için).
    pub fn beat_source(&self) -> BeatSource {
        BeatSource(self.inner.clone())
    }

    /// Watchdog'un "sonlandır" kararı kaç kez verildi (testler).
    pub fn terminations(&self) -> u64 {
        self.inner.terminations.load(Ordering::SeqCst)
    }

    /// İş parçacıklarını durdurur; pencere varsa kapanır.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        log_stats(&self.inner);
        let end = Instant::now() + Duration::from_secs(5);
        for t in self.threads.drain(..) {
            while !t.is_finished() && Instant::now() < end {
                thread::sleep(Duration::from_millis(10));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
        if let Ok(mut c) = CURRENT.lock() {
            *c = None;
        }
        log_event("surface_stopped", &[]);
    }
}

impl Drop for SurfaceHandle {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.shutdown();
        }
    }
}

/// Ekranı başlatır. Başlangıçta pencere **yoktur**; yalnız doğrulanmış taze
/// `RESTRICTED` anlık görüntüsüyle oluşturulur.
pub fn start(
    source: Box<dyn StatusSource>,
    opts: SurfaceOptions,
) -> std::io::Result<SurfaceHandle> {
    start_with(source, opts, Arc::new(terminate_process))
}

/// [`start`], sonlandırma işlevi verilerek (testler süreci öldürmez).
pub fn start_with(
    source: Box<dyn StatusSource>,
    opts: SurfaceOptions,
    terminate: Arc<dyn Fn() + Send + Sync>,
) -> std::io::Result<SurfaceHandle> {
    let inner = Arc::new(Inner {
        controller: Mutex::new(Controller::new()),
        text: Mutex::new(Vec::new()),
        full_size: opts.full_size,
        base: Instant::now(),
        proof_ms: AtomicU64::new(0),
        untrusted_since_ms: AtomicU64::new(0),
        ui_beat_ms: AtomicU64::new(0),
        hwnd: AtomicIsize::new(0),
        shutdown: Arc::new(AtomicBool::new(false)),
        terminations: AtomicU64::new(0),
        stall_ui: AtomicBool::new(false),
        stall_query: AtomicBool::new(false),
        ui: UiCounters::default(),
    });
    {
        let mut current = CURRENT
            .lock()
            .map_err(|_| std::io::Error::other("surface state poisoned"))?;
        if current.is_some() {
            return Err(std::io::Error::other("restriction surface already running"));
        }
        *current = Some(inner.clone());
    }
    log_event(
        "surface_started",
        &[
            ("mode", "dev_diagnostic_window".into()),
            (
                "size",
                if opts.full_size { "full" } else { "normal" }.into(),
            ),
            ("poll_ms", POLL_INTERVAL.as_millis().to_string()),
            (
                "max_proof_age_ms",
                super::MAX_PROOF_AGE.as_millis().to_string(),
            ),
            (
                "watchdog_terminate_ms",
                super::WATCHDOG_TERMINATE_AFTER.as_millis().to_string(),
            ),
        ],
    );
    let mut threads = Vec::new();
    // Yalnız DEV/CI bayrağı verildiyse: dosyaları izleyen ayrı iş parçacığı.
    if opts.stall_ui.is_some() || opts.stall_query.is_some() || opts.stall_diag.is_some() {
        let (i, o) = (inner.clone(), opts);
        threads.push(
            thread::Builder::new()
                .name("surface-dev-flags".into())
                .spawn(move || dev_flags_thread(i, o))?,
        );
    }
    let (gap_tx, gap_rx) = mpsc::channel();
    let i = inner.clone();
    threads.push(
        thread::Builder::new()
            .name("surface-ui".into())
            .spawn(move || ui_thread(i, gap_tx))?,
    );
    let i = inner.clone();
    threads.push(
        thread::Builder::new()
            .name("surface-query".into())
            .spawn(move || query_thread(i, source, gap_rx))?,
    );
    let i = inner.clone();
    threads.push(
        thread::Builder::new()
            .name("surface-watchdog".into())
            .spawn(move || watchdog_thread(i, terminate))?,
    );
    Ok(SurfaceHandle { inner, threads })
}
