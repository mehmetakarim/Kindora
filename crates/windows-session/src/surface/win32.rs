//! `RestrictionSurface` — Win32 tanılama penceresi ve iş parçacıkları
//! (P1.E.6A, ADR-0016 §18).
//!
//! Pencere **bilerek zararsızdır**: normal boyut, başlık çubuğu ve kapatma
//! düğmesi var; `WS_EX_TOPMOST` yok; `SW_SHOWNOACTIVATE` ile gösterilir ve
//! `WS_EX_NOACTIVATE` taşır (odak almaz); girdi okumaz, kanca kurmaz, başka
//! pencereye veya sürece dokunmaz. Gerektiğinde oluşturulur, gizlenmesi
//! gerektiğinde **yok edilir** (gizli pencere bırakılmaz).

use super::{
    render, watchdog_action, Controller, Desired, Observation, StatusSource, SurfaceOptions,
    Verdict, WatchdogAction, POLL_INTERVAL, UI_TICK, WATCHDOG_EXIT_CODE, WATCHDOG_TICK,
    WINDOW_TITLE,
};
use crate::log_event;
use ipc_protocol::now_ms;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DrawTextW, EndPaint, GetStockObject, InvalidateRect, SelectObject, SetBkMode,
    COLOR_WINDOW, DEFAULT_GUI_FONT, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, HBRUSH, PAINTSTRUCT,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    ShowWindow, TranslateMessage, CW_USEDEFAULT, MSG, SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_OVERLAPPED, WS_SYSMENU,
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
    text: Mutex<Vec<u16>>,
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
            let text = current()
                .and_then(|i| i.text.lock().ok().map(|t| t.clone()))
                .unwrap_or_default();
            // SAFETY: standart boyama; yapılar bu çağrı boyunca yaşar.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                rc.left += 16;
                rc.top += 14;
                rc.right -= 16;
                SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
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
                EndPaint(hwnd, &ps);
            }
            0
        }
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

/// Pencereyi oluşturur; **göstermez**. Çağıran önce kaydı günceller, sonra
/// [`show_window`] ile gösterir: pencereyi görünür bulan herkes tutarlı bir
/// iç durum görür.
fn create_window() -> HWND {
    let class = wide(WINDOW_CLASS);
    let title = wide(WINDOW_TITLE);
    // SAFETY: dizeler çağrı boyunca yaşar; üst pencere ve menü yok.
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WINDOW_WIDTH,
            WINDOW_HEIGHT,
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

fn stalled(path: &Option<std::path::PathBuf>, shutdown: &AtomicBool) -> bool {
    let Some(path) = path else { return false };
    let started = Instant::now();
    let mut any = false;
    while path.exists() && started.elapsed() < MAX_STALL && !shutdown.load(Ordering::SeqCst) {
        any = true;
        thread::sleep(Duration::from_millis(50));
    }
    any
}

/// UI adımları arasındaki bu süreyi aşan boşluk tanılama için kaydedilir.
const UI_GAP_LOG_MS: u64 = 1000;

/// UI iş parçacığının bir adımı: kararı uygular.
fn ui_tick(inner: &Inner, opts: &SurfaceOptions, hwnd: &mut HWND) {
    // Tanılama: iki adım arasındaki boşluk ve bu adımın nerede beklediği.
    let prev_beat = inner.ui_beat_ms.load(Ordering::SeqCst);
    let entered = inner.ms();
    let injected = stalled(&opts.stall_ui, &inner.shutdown);
    if injected {
        log_event("surface_ui_stall_ended", &[]);
    }
    let after_stall_check = inner.ms();
    inner.ui_beat_ms.store(after_stall_check, Ordering::SeqCst);
    // Pencere, pencere yordamında (kullanıcı / watchdog) yok edilmiş olabilir.
    if inner.hwnd.load(Ordering::SeqCst) == 0 {
        *hwnd = std::ptr::null_mut();
    }
    let now = Instant::now();
    let desired = match inner.controller.lock() {
        Ok(c) => c.desired(now),
        Err(_) => Desired::Hide("internal_error".into()),
    };
    let after_lock = inner.ms();
    // Bilerek takılma (test) dışında 1 sn'yi aşan boşluk kaydedilir: zamanlayıcı
    // iletisi mi gecikti, takılma dosyası denetimi mi, kilit mi?
    let gap = after_lock.saturating_sub(prev_beat);
    if prev_beat != 0 && !injected && gap > UI_GAP_LOG_MS {
        log_event(
            "surface_ui_gap",
            &[
                ("gap_ms", gap.to_string()),
                (
                    "since_prev_tick_ms",
                    entered.saturating_sub(prev_beat).to_string(),
                ),
                (
                    "stall_check_ms",
                    after_stall_check.saturating_sub(entered).to_string(),
                ),
                (
                    "lock_ms",
                    after_lock.saturating_sub(after_stall_check).to_string(),
                ),
            ],
        );
    }
    match desired {
        Desired::Show(view) => {
            let text = wide(&render(&view));
            let changed = inner.text.lock().is_ok_and(|mut t| {
                let changed = *t != text;
                *t = text;
                changed
            });
            if hwnd.is_null() {
                let created = create_window();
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
                    ],
                );
            } else if changed {
                // SAFETY: kendi penceremiz; tüm istemci alanı yeniden boyanır.
                unsafe { InvalidateRect(*hwnd, std::ptr::null(), 1) };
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

fn ui_thread(inner: Arc<Inner>, opts: SurfaceOptions) {
    register_class();
    let mut hwnd: HWND = std::ptr::null_mut();
    // SAFETY: iş parçacığı zamanlayıcısı (pencere yok) ve standart ileti döngüsü.
    unsafe {
        let timer = SetTimer(std::ptr::null_mut(), 0, UI_TICK.as_millis() as u32, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.hwnd.is_null() && msg.message == WM_TIMER {
                if inner.shutdown.load(Ordering::SeqCst) {
                    PostQuitMessage(0);
                    continue;
                }
                ui_tick(&inner, &opts, &mut hwnd);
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

fn query_thread(inner: Arc<Inner>, opts: SurfaceOptions, mut source: Box<dyn StatusSource>) {
    let mut last_verdict = String::new();
    let mut last_stats = Instant::now();
    while !inner.shutdown.load(Ordering::SeqCst) {
        let started = Instant::now();
        if stalled(&opts.stall_query, &inner.shutdown) {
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
            thread::sleep(Duration::from_millis(25));
        }
    }
}

fn log_stats(inner: &Inner) {
    if let Ok(c) = inner.controller.lock() {
        let s = c.stats;
        let avg = s.rtt_total_us.checked_div(s.status_replies).unwrap_or(0);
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
            ],
        );
    }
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
        base: Instant::now(),
        proof_ms: AtomicU64::new(0),
        untrusted_since_ms: AtomicU64::new(0),
        ui_beat_ms: AtomicU64::new(0),
        hwnd: AtomicIsize::new(0),
        shutdown: Arc::new(AtomicBool::new(false)),
        terminations: AtomicU64::new(0),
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
    let (i, o) = (inner.clone(), opts.clone());
    threads.push(
        thread::Builder::new()
            .name("surface-ui".into())
            .spawn(move || ui_thread(i, o))?,
    );
    let (i, o) = (inner.clone(), opts);
    threads.push(
        thread::Builder::new()
            .name("surface-query".into())
            .spawn(move || query_thread(i, o, source))?,
    );
    let i = inner.clone();
    threads.push(
        thread::Builder::new()
            .name("surface-watchdog".into())
            .spawn(move || watchdog_thread(i, terminate))?,
    );
    Ok(SurfaceHandle { inner, threads })
}
