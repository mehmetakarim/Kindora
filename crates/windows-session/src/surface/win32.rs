//! `RestrictionSurface` — Win32 tanılama penceresi ve iş parçacıkları
//! (P1.E.6A, ADR-0016 §18).
//!
//! Pencere **bilerek zararsızdır**: normal boyut, başlık çubuğu ve kapatma
//! düğmesi var; `WS_EX_TOPMOST` yok; `SW_SHOWNOACTIVATE` ile gösterilir ve
//! `WS_EX_NOACTIVATE` taşır (odak almaz); girdi okumaz, kanca kurmaz, başka
//! pencereye veya sürece dokunmaz. Gerektiğinde oluşturulur, gizlenmesi
//! gerektiğinde **yok edilir** (gizli pencere bırakılmaz).
//!
//! P1.E.6B.2 (ADR-0016 §24): "ekran" artık bir pencere **kümesidir**. Tam
//! boyutlu kiplerde her pencere tek bir monitörün çalışma alanını kaplar;
//! monitör düzeni değişince (bağlama/çıkarma, çözünürlük, ölçek, ana monitör,
//! görev çubuğu) süreç yeniden başlatılmadan pencereler yeniden yerleştirilir.
//! Küme tek bir birim gibi davranır: kanıt kaybında hepsi kalkar, kullanıcı
//! birini kapatırsa hepsi kapanır, watchdog "herhangi biri görünür mü" diye
//! bakar. Süreç monitör başına DPI farkındadır (Per-Monitor v2).

use super::layout::{self, Mode, Monitor, Op, Target, BASE_DPI};
use super::{
    render, render_full, watchdog_action, Controller, Desired, Observation, StatusSource,
    SurfaceOptions, Verdict, WatchdogAction, POLL_INTERVAL, UI_TICK, WATCHDOG_EXIT_CODE,
    WATCHDOG_TICK, WINDOW_TITLE, WINDOW_TITLE_FULL,
};
use crate::log_event;
use ipc_protocol::now_ms;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontIndirectW,
    CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    EnumDisplayMonitors, FillRect, GetMonitorInfoW, GetObjectW, GetStockObject, InvalidateRect,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, COLOR_WINDOW, DEFAULT_CHARSET,
    DEFAULT_GUI_FONT, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, HBRUSH, HDC, HMONITOR,
    LOGFONTW, MONITORINFO, MONITORINFOEXW, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowRect, IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, CW_USEDEFAULT,
    MONITORINFOF_PRIMARY, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_PAINT, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_OVERLAPPED, WS_SYSMENU,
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

/// Pencere kaydı sayısı. Aynı anda en çok [`layout::MAX_WINDOWS`] pencere
/// istenir; yeniden yerleşimde yeniler eskiler yok edilmeden oluşturulduğu
/// için iki katı yer ayrılır.
const SLOTS: usize = 2 * layout::MAX_WINDOWS;
/// Ekran düzeni iletisi gelmese de düzenin yeniden okunma aralığı (ms).
const LAYOUT_RECHECK_MS: u64 = 2_000;
/// Düzenin yeniden okunma nedenleri (`Inner::layout_dirty` bitleri).
const DIRTY_DISPLAY: u32 = 1;
const DIRTY_SETTING: u32 = 2;
const DIRTY_DPI: u32 = 4;

/// Açık bir pencerenin kilitsiz okunan kaydı. `hwnd == 0`: boş.
#[derive(Default)]
struct Slot {
    hwnd: AtomicIsize,
    /// Pencerenin monitörünün DPI'ı (tam boyutlu görünümün yazı alt sınırı).
    dpi: AtomicU32,
    /// Tam boyutlu görünüm mü (bir monitörün çalışma alanını kaplıyor).
    full: AtomicBool,
}

/// Çizilecek metinler: normal pencere tek blok, tam boyut altı blok.
#[derive(Default, PartialEq, Eq)]
struct Texts {
    normal: Vec<u16>,
    full: Vec<Vec<u16>>,
}

/// İş parçacıkları arasında paylaşılan durum.
struct Inner {
    controller: Mutex<Controller>,
    text: Mutex<Texts>,
    /// Görünüm: normal · birincil monitör (P1.E.6B.1) · her monitör (P1.E.6B.2).
    mode: Mode,
    /// Monitör düzeni benzetim dosyasından mı okunuyor (yalnız DEV/CI).
    simulated: bool,
    /// Benzetilen düzen; `None`: gerçek monitörler. Dosyayı yalnız
    /// `surface-dev-flags` iş parçacığı okur; kilit yalnız kopyalamak için
    /// tutulur (dosya okunurken tutulmaz).
    sim: Mutex<Option<Arc<Vec<Monitor>>>>,
    sim_gen: AtomicU64,
    /// Pencere yordamının "düzen değişmiş olabilir" işareti (`DIRTY_*`).
    layout_dirty: AtomicU32,
    slots: [Slot; SLOTS],
    base: Instant,
    /// Watchdog'un kilitsiz okuduğu değerler. `proof_ms`: kanıtın alındığı an
    /// (`base`'ten beri ms) + 1; 0 = kanıt yok. `untrusted_since_ms`: kanıtın
    /// kaybolduğu an.
    proof_ms: AtomicU64,
    untrusted_since_ms: AtomicU64,
    ui_beat_ms: AtomicU64,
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
    layout_changes: AtomicU64,
    monitor_windows_created: AtomicU64,
    monitor_windows_moved: AtomicU64,
    monitor_windows_destroyed: AtomicU64,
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
    /// Pencere kümesini değiştiren yeniden yerleşim sayısı (ilk açılış hariç).
    pub layout_changes: u64,
    /// Oluşturulan / yeniden yerleştirilen / yok edilen tekil pencereler.
    pub monitor_windows_created: u64,
    pub monitor_windows_moved: u64,
    pub monitor_windows_destroyed: u64,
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
            layout_changes: l(&self.layout_changes),
            monitor_windows_created: l(&self.monitor_windows_created),
            monitor_windows_moved: l(&self.monitor_windows_moved),
            monitor_windows_destroyed: l(&self.monitor_windows_destroyed),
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

/// UI iş parçacığının sorgu iş parçacığına yazdırdığı kayıtlar.
enum UiNote {
    Gap(UiGap),
    /// Pencere kümesi yeniden yerleştirildi.
    Layout(Vec<(&'static str, String)>),
}

impl Inner {
    fn ms(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }

    /// Açık pencereler (kilitsiz).
    fn open_windows(&self) -> Vec<isize> {
        self.slots
            .iter()
            .map(|s| s.hwnd.load(Ordering::SeqCst))
            .filter(|h| *h != 0)
            .collect()
    }

    /// İşletim sistemine göre kümeden **herhangi bir** pencere görünür mü.
    fn any_visible(&self) -> bool {
        self.slots.iter().any(|s| {
            let h = s.hwnd.load(Ordering::SeqCst);
            // SAFETY: yalnız durum sorgusu; ileti göndermez, bloke olmaz.
            h != 0 && unsafe { IsWindowVisible(h as HWND) } != 0
        })
    }

    fn slot_of(&self, hwnd: HWND) -> Option<&Slot> {
        let h = hwnd as isize;
        (h != 0)
            .then(|| {
                self.slots
                    .iter()
                    .find(|s| s.hwnd.load(Ordering::SeqCst) == h)
            })
            .flatten()
    }

    /// Pencereyi kaydeder; boş kayıt yoksa `false`.
    fn register(&self, hwnd: HWND, target: &Target) -> bool {
        for s in &self.slots {
            if s.hwnd
                .compare_exchange(0, hwnd as isize, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                s.dpi.store(target.dpi, Ordering::SeqCst);
                s.full.store(target.is_full(), Ordering::SeqCst);
                return true;
            }
        }
        false
    }

    /// Kaydı siler. Dönüş: bu pencere kayıtlıydı ve **başka pencere kalmadı**.
    fn unregister(&self, hwnd: HWND) -> bool {
        match self.slot_of(hwnd) {
            Some(s) => {
                s.hwnd.store(0, Ordering::SeqCst);
                self.open_windows().is_empty()
            }
            None => false,
        }
    }
}

/// Kümedeki bütün pencereleri yok eder (yalnız UI iş parçacığından çağrılır).
fn destroy_all(inner: &Inner) {
    for h in inner.open_windows() {
        // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
        unsafe { DestroyWindow(h as HWND) };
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
            let (full, dpi) = inner
                .as_ref()
                .and_then(|i| i.slot_of(hwnd))
                .map_or((false, BASE_DPI), |s| {
                    (s.full.load(Ordering::SeqCst), s.dpi.load(Ordering::SeqCst))
                });
            let (normal, blocks) = inner
                .as_ref()
                .and_then(|i| {
                    i.text
                        .lock()
                        .ok()
                        .map(|t| (t.normal.clone(), t.full.clone()))
                })
                .unwrap_or_default();
            // SAFETY: standart boyama; yapılar bu çağrı boyunca yaşar.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                if full {
                    paint_full(hdc, &rc, &blocks, dpi);
                } else {
                    paint_normal(hdc, rc, &normal, GetDpiForWindow(hwnd));
                }
                EndPaint(hwnd, &ps);
            }
            0
        }
        // Tam boyutta arka planı boyama kendisi çizer (titreme olmasın).
        WM_ERASEBKGND
            if current().is_some_and(|i| {
                i.slot_of(hwnd)
                    .is_some_and(|s| s.full.load(Ordering::SeqCst))
            }) =>
        {
            1
        }
        // Kullanıcı bir pencereyi kapattı: küme tek birimdir, **bütün**
        // pencereler kapanır (geride gözetimi belirsiz pencere kalmaz).
        // Agent'ın kısıtlama durumuna dokunulmaz.
        WM_CLOSE => {
            match current() {
                Some(i) => {
                    if let Ok(mut c) = i.controller.lock() {
                        c.dismissed_by_user();
                    }
                    log_event(
                        "surface_dismissed_by_user",
                        &[("windows", i.open_windows().len().to_string())],
                    );
                    destroy_all(&i);
                }
                // SAFETY: kendi penceremiz.
                None => unsafe {
                    DestroyWindow(hwnd);
                },
            }
            0
        }
        WM_FORCE_HIDE => {
            match current() {
                Some(i) => destroy_all(&i),
                // SAFETY: kendi penceremiz.
                None => unsafe {
                    DestroyWindow(hwnd);
                },
            }
            0
        }
        WM_DESTROY => {
            if let Some(i) = current() {
                // Yalnız kümenin **son** penceresi kalkınca "ekran kapandı".
                if i.unregister(hwnd) {
                    if let Ok(mut c) = i.controller.lock() {
                        c.window_hidden();
                    }
                }
            }
            0
        }
        // Ekran düzeni değişmiş olabilir: yalnız işaret konur; düzen sonraki UI
        // adımında (en çok 200 ms) yeniden okunur ve uygulanır.
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if let Some(i) = current() {
                let bit = if msg == WM_DISPLAYCHANGE {
                    DIRTY_DISPLAY
                } else {
                    DIRTY_SETTING
                };
                i.layout_dirty.fetch_or(bit, Ordering::SeqCst);
            }
            // SAFETY: Windows'un verdiği parametrelerle varsayılan işleyici.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED => {
            let full = current().is_some_and(|i| {
                i.layout_dirty.fetch_or(DIRTY_DPI, Ordering::SeqCst);
                i.slot_of(hwnd)
                    .is_some_and(|s| s.full.load(Ordering::SeqCst))
            });
            // Tam boyutlu pencereyi yerleşim konumlandırır. Normal pencere
            // Windows'un önerdiği (yeni ölçeğe göre) dikdörtgene alınır.
            if !full && lparam != 0 {
                // SAFETY: WM_DPICHANGED'de lparam önerilen RECT'i gösterir.
                unsafe {
                    let r = &*(lparam as *const RECT);
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                    );
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
            }
            0
        }
        // SAFETY: Windows'un verdiği parametrelerle varsayılan işleyici.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Normal boyutlu pencerenin metni. %100 ölçekte sistem yazı tipi olduğu gibi
/// kullanılır; başka ölçekte aynı yazı tipi DPI oranında büyütülür.
///
/// # Safety
/// `hdc` geçerli bir boyama bağlamı olmalıdır.
unsafe fn paint_normal(hdc: HDC, mut rc: RECT, text: &[u16], dpi: u32) {
    rc.left += layout::scale(16, dpi);
    rc.top += layout::scale(14, dpi);
    rc.right -= layout::scale(16, dpi);
    // SAFETY: oluşturulan yazı tipi bu işlev içinde seçilir, bırakılır, silinir.
    unsafe {
        let stock = GetStockObject(DEFAULT_GUI_FONT);
        let mut scaled = std::ptr::null_mut();
        if dpi != BASE_DPI && dpi != 0 {
            let mut lf: LOGFONTW = std::mem::zeroed();
            let got = GetObjectW(
                stock,
                std::mem::size_of::<LOGFONTW>() as i32,
                &mut lf as *mut LOGFONTW as *mut core::ffi::c_void,
            );
            if got != 0 {
                lf.lfHeight = layout::scale(lf.lfHeight, dpi);
                lf.lfWidth = 0;
                scaled = CreateFontIndirectW(&lf);
            }
        }
        let old = SelectObject(hdc, if scaled.is_null() { stock } else { scaled });
        SetBkMode(hdc, TRANSPARENT as _);
        if text.len() > 1 {
            DrawTextW(
                hdc,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
        }
        SelectObject(hdc, old);
        if !scaled.is_null() {
            DeleteObject(scaled);
        }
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
/// pencere yüksekliğiyle ölçeklenir, alt sınırı monitörün DPI'ıyla
/// ([`layout::full_font_px`]); hareket (animasyon) yoktur.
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
unsafe fn paint_full(hdc: HDC, rc: &RECT, blocks: &[Vec<u16>], dpi: u32) {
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
            let px = layout::full_font_px(h, size, min_px, dpi);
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

/// Süreci monitör başına DPI farkında yapar (Per-Monitor v2): koordinatlar
/// gerçek pikseldir, başlık çubuğu ve kapatma düğmesi her monitörün ölçeğinde
/// çizilir. Süreçte bir kez denenir; farkındalık zaten ayarlıysa değişmez.
fn ensure_dpi_awareness() -> &'static str {
    static RESULT: OnceLock<&'static str> = OnceLock::new();
    RESULT.get_or_init(|| {
        // SAFETY: parametre sabit bir bağlam değeridir.
        let ok =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if ok != 0 {
            "per_monitor_v2"
        } else {
            "unchanged"
        }
    })
}

unsafe extern "system" fn monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: `data`, `real_monitors` içindeki vektörün işaretçisidir ve
    // EnumDisplayMonitors çağrısı boyunca yaşar; yapı boyutu ayarlanır.
    unsafe {
        let out = &mut *(data as *mut Vec<Monitor>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
            let (mut dx, mut dy) = (0u32, 0u32);
            let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 {
                dx
            } else {
                BASE_DPI
            };
            let len = info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len());
            let w = info.monitorInfo.rcWork;
            out.push(Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                work: layout::Rect {
                    x: w.left,
                    y: w.top,
                    w: w.right - w.left,
                    h: w.bottom - w.top,
                },
                dpi,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
    }
    1
}

/// Windows'un bildirdiği etkin monitörler ve çalışma alanları. Sayım hiçbir
/// şey döndürmezse birincil çalışma alanı tek monitör olarak denenir; o da
/// okunamazsa liste boştur (çağıran normal boyutlu pencereye düşer).
pub fn real_monitors() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = Vec::new();
    // SAFETY: geri çağırma yalnız bu çağrı sırasında, bu iş parçacığında çalışır.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(monitor_cb),
            &mut out as *mut Vec<Monitor> as LPARAM,
        );
    }
    if out.is_empty() {
        if let Some((x, y, w, h)) = primary_work_area() {
            out.push(Monitor {
                name: layout::KEY_PRIMARY.into(),
                work: layout::Rect { x, y, w, h },
                dpi: BASE_DPI,
                primary: true,
            });
        }
    }
    out
}

/// Pencereyi oluşturur; **göstermez**. Çağıran önce kaydı günceller, sonra
/// [`show_window`] ile gösterir: pencereyi görünür bulan herkes tutarlı bir
/// iç durum görür.
///
/// Hedefin dikdörtgeni varsa pencere tam olarak o çalışma alanını kaplar
/// (tek monitör; görev çubuğu açıkta kalır); yoksa normal boyutludur. İki
/// görünümde de biçem aynıdır: başlık çubuğu ve kapatma düğmesi vardır,
/// `WS_EX_TOPMOST` yoktur, `WS_EX_NOACTIVATE` vardır (odak almaz).
fn create_window(target: &Target) -> HWND {
    let class = wide(WINDOW_CLASS);
    let title = wide(if target.is_full() {
        WINDOW_TITLE_FULL
    } else {
        WINDOW_TITLE
    });
    let (x, y, w, h) = target.rect.map_or(
        (CW_USEDEFAULT, CW_USEDEFAULT, WINDOW_WIDTH, WINDOW_HEIGHT),
        |r| (r.x, r.y, r.w, r.h),
    );
    // SAFETY: dizeler çağrı boyunca yaşar; üst pencere ve menü yok.
    unsafe {
        let hwnd = CreateWindowExW(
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
        );
        // Normal pencere, açıldığı monitörün ölçeğine getirilir (%100'de aynı).
        if !hwnd.is_null() && !target.is_full() {
            let dpi = GetDpiForWindow(hwnd);
            if dpi != 0 && dpi != BASE_DPI {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    layout::scale(WINDOW_WIDTH, dpi),
                    layout::scale(WINDOW_HEIGHT, dpi),
                    SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
        }
        hwnd
    }
}

/// Pencerenin ekrandaki dikdörtgeni.
fn window_rect(hwnd: HWND) -> Option<layout::Rect> {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: çıktı işaretçisi geçerli.
    (unsafe { GetWindowRect(hwnd, &mut rc) } != 0).then_some(layout::Rect {
        x: rc.left,
        y: rc.top,
        w: rc.right - rc.left,
        h: rc.bottom - rc.top,
    })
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
fn dev_flags_thread(inner: Arc<Inner>, opts: SurfaceOptions, mut display_seen: Option<String>) {
    let exists = |p: &Option<std::path::PathBuf>| p.as_ref().is_some_and(|p| p.exists());
    while !inner.shutdown.load(Ordering::SeqCst) {
        if let Some(path) = &opts.display_file {
            load_display_file(&inner, path, &mut display_seen);
        }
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

/// Yalnız DEV/CI: monitör benzetim dosyasını okur; içerik değiştiyse düzeni
/// değiştirir. UI iş parçacığından **çağrılmaz**; dosya okunurken kilit
/// tutulmaz. `seen`: son okunan içerik (`None`: dosya yoktu).
fn load_display_file(inner: &Inner, path: &std::path::Path, seen: &mut Option<String>) {
    let text = std::fs::read_to_string(path).ok();
    if text == *seen && inner.sim_gen.load(Ordering::SeqCst) != 0 {
        return;
    }
    let (next, status) = match &text {
        None => (None, "absent_using_real_monitors".to_string()),
        Some(t) => match layout::parse_display_file(t) {
            Ok(m) => {
                let n = m.len();
                (Some(Arc::new(m)), format!("simulated:{n}"))
            }
            Err(e) => (None, format!("invalid_using_real_monitors:{e}")),
        },
    };
    *seen = text;
    if let Ok(mut sim) = inner.sim.lock() {
        *sim = next;
    }
    inner.sim_gen.fetch_add(1, Ordering::SeqCst);
    log_event("surface_display_file", &[("status", status)]);
}

/// UI iş parçacığının pencere kümesi.
struct Win {
    hwnd: HWND,
    target: Target,
}

#[derive(Default)]
struct UiState {
    wins: Vec<Win>,
    /// Önceki adımın anı.
    last_tick: u64,
    /// Düzenin son okunduğu an ve o andaki benzetim sürümü.
    last_layout_ms: u64,
    sim_gen: u64,
}

/// Şu anki monitörler ve "hiç monitör yoksa pencere de olmasın mı" (yalnız
/// benzetilen düzen için doğru).
fn current_monitors(inner: &Inner) -> (Vec<Monitor>, bool) {
    if inner.simulated {
        if let Some(m) = inner.sim.lock().ok().and_then(|s| s.clone()) {
            return (m.as_ref().clone(), true);
        }
    }
    (real_monitors(), false)
}

/// Pencere kümesini monitör düzenine getirir. Dönüş: bu adımda oluşturulan
/// (henüz gösterilmemiş) pencereler ve kayıt alanları (değişiklik yoksa boş).
fn apply_layout(
    inner: &Inner,
    ui: &mut UiState,
    force: bool,
) -> (Vec<HWND>, Vec<(&'static str, String)>) {
    let (monitors, allow_empty) = current_monitors(inner);
    let wanted = layout::targets(inner.mode, &monitors, allow_empty);
    let existing: Vec<Target> = ui.wins.iter().map(|w| w.target.clone()).collect();
    let (mut created, mut moved, mut destroyed, mut failed) = (Vec::new(), 0u64, 0u64, 0u64);
    for op in layout::plan(&existing, &wanted, force) {
        match op {
            Op::Create(target) => {
                let hwnd = create_window(&target);
                if hwnd.is_null() {
                    failed += 1;
                    continue;
                }
                if !inner.register(hwnd, &target) {
                    // SAFETY: az önce bu iş parçacığında oluşturulan pencere.
                    unsafe { DestroyWindow(hwnd) };
                    failed += 1;
                    continue;
                }
                created.push(hwnd);
                ui.wins.push(Win { hwnd, target });
            }
            Op::Move { index, target } => {
                let win = &mut ui.wins[index];
                let mut changed = win.target != target;
                if let Some(r) = target.rect {
                    if window_rect(win.hwnd) != Some(r) {
                        changed = true;
                        // Yalnız konum ve boyut: sıra (Z) ve odak değişmez.
                        // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
                        unsafe {
                            SetWindowPos(
                                win.hwnd,
                                std::ptr::null_mut(),
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                            );
                        }
                    }
                }
                if let Some(slot) = inner.slot_of(win.hwnd) {
                    slot.dpi.store(target.dpi, Ordering::SeqCst);
                    slot.full.store(target.is_full(), Ordering::SeqCst);
                }
                win.target = target;
                if changed {
                    moved += 1;
                    // SAFETY: kendi penceremiz; tümü yeniden boyanır.
                    unsafe { InvalidateRect(win.hwnd, std::ptr::null(), 0) };
                }
            }
            Op::Destroy { index } => {
                let win = ui.wins.remove(index);
                // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
                unsafe { DestroyWindow(win.hwnd) };
                destroyed += 1;
            }
        }
    }
    let c = &inner.ui;
    c.monitor_windows_created
        .fetch_add(created.len() as u64, Ordering::Relaxed);
    c.monitor_windows_moved.fetch_add(moved, Ordering::Relaxed);
    c.monitor_windows_destroyed
        .fetch_add(destroyed, Ordering::Relaxed);
    if created.is_empty() && moved == 0 && destroyed == 0 && failed == 0 {
        return (created, Vec::new());
    }
    let fields = vec![
        ("mode", inner.mode.as_str().to_string()),
        (
            "source",
            if allow_empty { "simulated" } else { "windows" }.to_string(),
        ),
        ("monitors", monitors.len().to_string()),
        ("windows", ui.wins.len().to_string()),
        ("created", created.len().to_string()),
        ("moved", moved.to_string()),
        ("destroyed", destroyed.to_string()),
        ("failed", failed.to_string()),
        ("layout", layout::describe(&wanted)),
    ];
    (created, fields)
}

/// UI adımları arasındaki bu süreyi aşan boşluk tanılama için kaydedilir.
const UI_GAP_LOG_MS: u64 = 1000;

/// UI iş parçacığının bir adımı: kararı uygular.
///
/// Bu adımda dosya sistemi çağrısı **yoktur**; kayıt yalnız ekran açılıp
/// kapandığında yazılır (yeniden yerleşim kayıtlarını sorgu iş parçacığı yazar).
fn ui_tick(inner: &Inner, ui: &mut UiState, notes: &mpsc::Sender<UiNote>) {
    let entered = inner.ms();
    let step_started = Instant::now();
    let injected = stalled(&inner.stall_ui, &inner.shutdown);
    if injected {
        inner.ui.injected_stalls.fetch_add(1, Ordering::Relaxed);
        log_event("surface_ui_stall_ended", &[]);
    }
    inner.ui_beat_ms.store(inner.ms(), Ordering::SeqCst);
    // Pencereler, pencere yordamında (kullanıcı / watchdog) yok edilmiş olabilir.
    ui.wins.retain(|w| inner.slot_of(w.hwnd).is_some());
    let now = Instant::now();
    let lock_started = Instant::now();
    let desired = match inner.controller.lock() {
        Ok(c) => c.desired(now),
        Err(_) => Desired::Hide("internal_error".into()),
    };
    let lock_us = lock_started.elapsed().as_micros() as u64;
    // Ölçüm: adım aralığı ve adımın buraya kadarki süresi (yalnız atomikler).
    let prev = std::mem::replace(&mut ui.last_tick, entered);
    if injected {
        // Bilerek takılan adım ve ondan sonraki aralık dağılıma katılmaz.
        ui.last_tick = inner.ms();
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
                let _ = notes.send(UiNote::Gap(UiGap {
                    at_ms: now_ms(),
                    gap_ms: gap,
                    step_us,
                    lock_us,
                }));
            }
        }
    }
    match desired {
        Desired::Show(view) => {
            let text = Texts {
                normal: wide(&render(&view)),
                full: render_full(&view)
                    .blocks()
                    .iter()
                    .map(|b| wide(b))
                    .collect(),
            };
            let changed = inner.text.lock().is_ok_and(|mut t| {
                let changed = *t != text;
                *t = text;
                changed
            });
            // Düzen: ilk açılışta, ekran değişikliği bildiriminde, benzetim
            // dosyası değişince ve seyrek aralıkla yeniden okunur.
            let dirty = inner.layout_dirty.swap(0, Ordering::SeqCst);
            let sim_gen = inner.sim_gen.load(Ordering::SeqCst);
            let sim_changed = sim_gen != ui.sim_gen;
            let first = ui.wins.is_empty();
            let periodic = entered.saturating_sub(ui.last_layout_ms) >= LAYOUT_RECHECK_MS;
            let mut fresh: Vec<HWND> = Vec::new();
            if first || dirty != 0 || sim_changed || periodic {
                ui.sim_gen = sim_gen;
                ui.last_layout_ms = entered;
                let (created, mut fields) = apply_layout(inner, ui, dirty != 0 || sim_changed);
                fresh = created;
                if first && !fresh.is_empty() {
                    let created_n = inner.controller.lock().map_or(0, |mut c| {
                        c.window_shown();
                        c.stats.windows_created
                    });
                    for h in &fresh {
                        show_window(*h);
                    }
                    let full = ui.wins.iter().any(|w| w.target.is_full());
                    let mut shown = vec![
                        ("request_id", view.request_id.to_string()),
                        ("remaining_ms", view.remaining_ms.to_string()),
                        ("snapshot_age_ms", view.snapshot_age_ms.to_string()),
                        ("windows_created", created_n.to_string()),
                        ("size", if full { "full" } else { "normal" }.into()),
                    ];
                    shown.append(&mut fields);
                    log_event("surface_shown", &shown);
                } else if !fields.is_empty() {
                    for h in &fresh {
                        show_window(*h);
                    }
                    let reason = if dirty & DIRTY_DISPLAY != 0 {
                        "display_change"
                    } else if dirty & DIRTY_DPI != 0 {
                        "dpi_change"
                    } else if dirty & DIRTY_SETTING != 0 {
                        "setting_change"
                    } else if sim_changed {
                        "simulated_change"
                    } else if first {
                        "no_window"
                    } else {
                        "periodic_check"
                    };
                    // Pencere açılamadıysa her adımda kayıt üretilmez.
                    if !(first && fresh.is_empty() && ui.wins.is_empty() && !sim_changed) {
                        inner.ui.layout_changes.fetch_add(1, Ordering::Relaxed);
                        fields.insert(0, ("reason", reason.to_string()));
                        let _ = notes.send(UiNote::Layout(fields));
                    }
                }
            }
            if changed {
                for w in &ui.wins {
                    if fresh.contains(&w.hwnd) {
                        continue;
                    }
                    // SAFETY: kendi penceremiz; tüm istemci alanı yeniden boyanır.
                    // Tam boyutta arka plan silinmez (boyama tek seferde aktarır).
                    unsafe {
                        InvalidateRect(w.hwnd, std::ptr::null(), i32::from(!w.target.is_full()))
                    };
                }
            }
        }
        Desired::Hide(reason) => {
            if !ui.wins.is_empty() {
                let n = ui.wins.len();
                for w in ui.wins.drain(..) {
                    // SAFETY: kendi penceremiz, bu iş parçacığında oluşturuldu.
                    unsafe { DestroyWindow(w.hwnd) };
                }
                log_event(
                    "surface_hidden",
                    &[("reason", reason), ("windows", n.to_string())],
                );
            }
        }
    }
}

fn ui_thread(inner: Arc<Inner>, notes: mpsc::Sender<UiNote>) {
    register_class();
    let mut ui = UiState::default();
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
                ui_tick(&inner, &mut ui, &notes);
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        KillTimer(std::ptr::null_mut(), timer);
        // Temiz kapanış: pencere bırakılmaz.
        let open = inner.open_windows();
        if !open.is_empty() {
            destroy_all(&inner);
            log_event(
                "surface_hidden",
                &[
                    ("reason", "helper_stopping".into()),
                    ("windows", open.len().to_string()),
                ],
            );
        }
    }
}

fn log_ui_gaps(notes: &mpsc::Receiver<UiNote>) {
    while let Ok(note) = notes.try_recv() {
        match note {
            UiNote::Gap(g) => log_event(
                "surface_ui_gap",
                &[
                    ("at_ms", g.at_ms.to_string()),
                    ("gap_ms", g.gap_ms.to_string()),
                    ("step_us", g.step_us.to_string()),
                    ("lock_us", g.lock_us.to_string()),
                ],
            ),
            UiNote::Layout(fields) => log_event("surface_layout", &fields),
        }
    }
}

fn query_thread(
    inner: Arc<Inner>,
    mut source: Box<dyn StatusSource>,
    gaps: mpsc::Receiver<UiNote>,
) {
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
            ("open_windows", inner.open_windows().len().to_string()),
            ("layout_changes", ui.layout_changes.to_string()),
            (
                "monitor_windows_created_moved_destroyed",
                format!(
                    "{}/{}/{}",
                    ui.monitor_windows_created,
                    ui.monitor_windows_moved,
                    ui.monitor_windows_destroyed
                ),
            ),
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
        // Kümeden herhangi bir pencere görünürse "ekran görünür".
        let visible = inner.any_visible();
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
                    // Her pencereye gönderilir (ilki bütün kümeyi kapatır).
                    for hwnd in inner.open_windows() {
                        // SAFETY: ileti kuyruğa konur; çağrı bloke olmaz.
                        unsafe { PostMessageW(hwnd as HWND, WM_FORCE_HIDE, 0, 0) };
                    }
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
    /// İşletim sistemine göre kümeden herhangi bir pencere görünür mü.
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
        let visible = self.0.any_visible();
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
    let dpi_awareness = ensure_dpi_awareness();
    let inner = Arc::new(Inner {
        controller: Mutex::new(Controller::new()),
        text: Mutex::new(Texts::default()),
        mode: opts.mode(),
        simulated: opts.display_file.is_some(),
        sim: Mutex::new(None),
        sim_gen: AtomicU64::new(0),
        layout_dirty: AtomicU32::new(0),
        slots: Default::default(),
        base: Instant::now(),
        proof_ms: AtomicU64::new(0),
        untrusted_since_ms: AtomicU64::new(0),
        ui_beat_ms: AtomicU64::new(0),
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
                if opts.mode() == Mode::Normal {
                    "normal"
                } else {
                    "full"
                }
                .into(),
            ),
            ("windows", opts.mode().as_str().into()),
            ("dpi_awareness", dpi_awareness.into()),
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
    if opts.stall_ui.is_some()
        || opts.stall_query.is_some()
        || opts.stall_diag.is_some()
        || opts.display_file.is_some()
    {
        // Benzetilen düzen ilk pencereden önce okunur (bu iş parçacığında).
        let mut display_seen = None;
        if let Some(path) = &opts.display_file {
            load_display_file(&inner, path, &mut display_seen);
        }
        let (i, o) = (inner.clone(), opts);
        threads.push(
            thread::Builder::new()
                .name("surface-dev-flags".into())
                .spawn(move || dev_flags_thread(i, o, display_seen))?,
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
