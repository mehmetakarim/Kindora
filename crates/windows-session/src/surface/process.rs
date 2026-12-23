//! Kısıtlama ekranı **süreci** ve onu başlatan taraf (P1.E.6B.0, ADR-0016 §19;
//! yalnız Windows).
//!
//! `kindora-helper surface` ayrı bir kullanıcı oturumu sürecidir. Yaptığı tek
//! iş: agent'ın salt okunur `GET_RESTRICTION` yanıtına göre tanılama ekranını
//! (bir pencere; P1.E.6B.2'den beri DEV bayrağıyla monitör başına bir pencere)
//! göstermek ve ekranın kapanması gerektiğinde çıkmaktır.
//!
//! - Etkinlik raporu göndermez, kısıtlama uygulamaz/kaldırmaz, SQLite açmaz,
//!   DEV dosyasına dokunmaz.
//! - Yalnız `kindora-helper activity` gözetmeni tarafından başlatılabilir:
//!   üst süreç aynı `kindora-helper.exe` olmalı, aynı oturumda olmalı ve
//!   `stdin` üzerinden el sıkışmalıdır. Aksi halde pencere oluşturmadan çıkar.
//! - Oturum başına tek ekran süreci (`Local\` adlandırılmış mutex).
//! - Gözetmen ölür, kanalı kapatır veya susarsa kendiliğinden çıkar (fail-open).
//!   Ayrıca gözetmen süreci ölürse Job Object bu süreci sonlandırır.
//!
//! Aynı kullanıcı adına çalışan başka bir program bu denetimleri aşabilir
//! (aynı kullanıcının süreçleri birbirine tam erişebilir); bunlar güvenlik
//! sınırı değil, yanlışlıkla veya basit yolla kötüye kullanıma karşı önlemdir.

use super::supervisor::{
    encode_heartbeat, exit_code, parse_supervisor_line, Heartbeat, Launched, Launcher,
    SupervisorLine, CHILD_PROOF_WAIT, HEARTBEAT_INTERVAL, HELLO_TIMEOUT, SUPERVISOR_SILENCE_EXIT,
};
use super::{AgentSource, SurfaceOptions};
use crate::{log_event, HelperConfig};
use std::io::{BufRead, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess,
    QueryFullProcessImageNameW, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

/// Oturum başına tek ekran süreci.
pub const SURFACE_MUTEX_NAME: &str = r"Local\Kindora.SessionHelper.Surface";

struct Handle(HANDLE);
// SAFETY: çekirdek tanıtıcıları iş parçacıkları arasında taşınabilir.
unsafe impl Send for Handle {}
impl Handle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: sahibi biziz; bir kez kapatılır.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn session_of(pid: u32) -> Option<u32> {
    let mut s = 0u32;
    // SAFETY: çıktı işaretçisi geçerli.
    (unsafe { ProcessIdToSessionId(pid, &mut s) } != 0).then_some(s)
}

fn image_path(process: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 32 * 1024];
    let mut len = buf.len() as u32;
    // SAFETY: tampon ve uzunluk tutarlı.
    let ok = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
    };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn creation_time(process: HANDLE) -> Option<u64> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: dört çıktı işaretçisi geçerli.
    let ok = unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
    (ok != 0).then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// İşletim sisteminin bildirdiği üst süreç kimliği (argümandan alınmaz).
fn parent_pid() -> Option<u32> {
    // SAFETY: anlık görüntü tanıtıcısı aşağıda kapatılır.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return None;
    }
    let snap = Handle(snap);
    // SAFETY: düz C yapısı; boyut alanı ayarlanır.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: geçerli tanıtıcı ve yapı.
    let me = unsafe { GetCurrentProcessId() };
    // SAFETY: aynı.
    let mut more = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
    while more {
        if entry.th32ProcessID == me {
            return Some(entry.th32ParentProcessID);
        }
        // SAFETY: aynı.
        more = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
    }
    None
}

/// Üst sürecin gerçekten bu `kindora-helper.exe` olduğunu doğrular ve onun
/// tanıtıcısını döndürür. PID tek başına kimlik sayılmaz: tanıtıcı açılır,
/// exe yolu, oturum ve oluşturulma zamanı (PID yeniden kullanımına karşı)
/// denetlenir; sürecin yaşadığı tanıtıcı üzerinden izlenir.
fn verify_supervisor() -> Result<Handle, String> {
    let ppid = parent_pid().ok_or("parent_unknown")?;
    // SAFETY: yalnız sorgu ve bekleme hakkı istenir.
    let raw = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            ppid,
        )
    };
    if raw.is_null() {
        return Err("parent_not_accessible".into());
    }
    let parent = Handle(raw);
    let own = std::env::current_exe().map_err(|_| "own_path_unknown")?;
    let theirs = image_path(parent.0).ok_or("parent_path_unknown")?;
    if !own.to_string_lossy().eq_ignore_ascii_case(&theirs) {
        return Err("parent_is_not_kindora_helper".into());
    }
    // SAFETY: sözde tanıtıcı.
    let me = unsafe { GetCurrentProcess() };
    match (creation_time(parent.0), creation_time(me)) {
        (Some(p), Some(c)) if p <= c => {}
        _ => return Err("parent_started_after_child".into()),
    }
    // SAFETY: parametresiz.
    let my_pid = unsafe { GetCurrentProcessId() };
    if session_of(ppid).is_none() || session_of(ppid) != session_of(my_pid) {
        return Err("parent_in_another_session".into());
    }
    // SAFETY: geçerli tanıtıcı; beklemeden durum sorgusu.
    if unsafe { WaitForSingleObject(parent.0, 0) } != WAIT_TIMEOUT {
        return Err("parent_not_running".into());
    }
    Ok(parent)
}

fn refuse(code: i32, reason: &str) -> i32 {
    log_event(
        "surface_refused",
        &[("reason", reason.to_string()), ("code", code.to_string())],
    );
    code
}

fn leave(code: i32, reason: &str) -> ! {
    log_event(
        "surface_child_exit",
        &[("reason", reason.to_string()), ("code", code.to_string())],
    );
    // Pencere varsa işletim sistemi kaldırır. Çıkış işleyicileri beklenmez:
    // amaç pencerenin kalmamasıdır.
    std::process::exit(code)
}

/// Ekran sürecinin ana işlevi. Dönüş: çıkış kodu ([`exit_code`]).
pub fn run_surface_process(cfg: HelperConfig, opts: SurfaceOptions) -> i32 {
    // SAFETY: parametresiz.
    let pid = unsafe { GetCurrentProcessId() };
    // Oturum 0'da (servis oturumu) pencere oluşturulmaz.
    match session_of(pid) {
        Some(0) | None => return refuse(exit_code::UNSUPPORTED, "session_zero_or_unknown"),
        Some(_) => {}
    }
    // Oturum başına tek ekran süreci.
    let name = wide(SURFACE_MUTEX_NAME);
    // SAFETY: ad sıfır sonlu; tanıtıcı süreç ömrünce tutulur.
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    // SAFETY: CreateMutexW'den hemen sonra.
    if mutex.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return refuse(exit_code::ALREADY_RUNNING, "another_surface_process");
    }
    let _mutex = Handle(mutex);

    let parent = match verify_supervisor() {
        Ok(h) => h,
        Err(reason) => return refuse(exit_code::UNSUPERVISED, &reason),
    };

    // Denetim kanalı: stdin. İlk satır el sıkışmadır.
    let (tx, rx) = mpsc::channel::<Result<SupervisorLine, &'static str>>();
    let last_ping = Arc::new(AtomicU64::new(0));
    let base = Instant::now();
    let pings = last_ping.clone();
    let reader = thread::Builder::new()
        .name("surface-control".into())
        .spawn(move || {
            let mut nonce: Option<String> = None;
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                match parse_supervisor_line(nonce.as_deref(), line.trim_end()) {
                    Ok(SupervisorLine::Hello(n)) => {
                        nonce = Some(n.clone());
                        pings.store(base.elapsed().as_millis() as u64 + 1, Ordering::SeqCst);
                        let _ = tx.send(Ok(SupervisorLine::Hello(n)));
                    }
                    Ok(SupervisorLine::Ping(_)) => {
                        pings.store(base.elapsed().as_millis() as u64 + 1, Ordering::SeqCst);
                    }
                    Err(code) => {
                        if nonce.is_none() {
                            let _ = tx.send(Err(code));
                            return;
                        }
                        leave(exit_code::UNSUPERVISED, code);
                    }
                }
            }
            if nonce.is_none() {
                let _ = tx.send(Err("control_channel_closed"));
                return;
            }
            // Kanal kapandı: gözetmen durdu veya öldü.
            leave(exit_code::SUPERVISOR_LOST, "control_channel_closed");
        });
    if reader.is_err() {
        return refuse(exit_code::START_FAILED, "control_thread");
    }
    let nonce = match rx.recv_timeout(HELLO_TIMEOUT) {
        Ok(Ok(SupervisorLine::Hello(n))) => n,
        Ok(Ok(_)) => return refuse(exit_code::UNSUPERVISED, "unexpected_first_line"),
        Ok(Err(code)) => return refuse(exit_code::UNSUPERVISED, code),
        Err(_) => return refuse(exit_code::UNSUPERVISED, "no_hello"),
    };

    // Gözetmen süreci ölürse (tanıtıcı üzerinden) hemen çık.
    let _ = thread::Builder::new()
        .name("surface-parent-watch".into())
        .spawn(move || {
            // SAFETY: geçerli tanıtıcı; süreç bitene kadar bekler.
            unsafe { WaitForSingleObject(parent.raw(), INFINITE) };
            leave(exit_code::SUPERVISOR_LOST, "supervisor_process_ended");
        });
    // Gözetmen susarsa (süreç donmuş olabilir) çık.
    let pings = last_ping.clone();
    let _ = thread::Builder::new()
        .name("surface-supervisor-watch".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_millis(250));
            let last = pings.load(Ordering::SeqCst).saturating_sub(1);
            let silent = (base.elapsed().as_millis() as u64).saturating_sub(last);
            if silent > SUPERVISOR_SILENCE_EXIT.as_millis() as u64 {
                leave(exit_code::SUPERVISOR_LOST, "supervisor_silent");
            }
        });

    // Ekran süreci de sunucuyu kendisi doğrular (gözetmenden bağımsız).
    let mut cfg = cfg;
    cfg.verify_agent_server = true;
    let source = Box::new(AgentSource::new(cfg));
    let handle = match super::win32::start(source, opts) {
        Ok(h) => h,
        Err(e) => {
            log_event("surface_start_failed", &[("error", e.to_string())]);
            return exit_code::START_FAILED;
        }
    };
    log_event(
        "surface_child_started",
        &[
            ("pid", pid.to_string()),
            (
                "session",
                session_of(pid).map(|s| s.to_string()).unwrap_or_default(),
            ),
            ("supervised", "true".into()),
        ],
    );

    // Kalp atışı: yalnız kilitsiz değerler; UI/sorgu takılsa da gönderilir.
    let beats = handle.beat_source();
    let _ = thread::Builder::new()
        .name("surface-heartbeat".into())
        .spawn(move || {
            let mut seq = 0u64;
            loop {
                seq += 1;
                let b = beats.beat();
                let line = encode_heartbeat(
                    &nonce,
                    &Heartbeat {
                        seq,
                        visible: b.visible,
                        ui_age_ms: b.ui_age_ms,
                        proof_age_ms: b.proof_age_ms,
                    },
                );
                let mut out = std::io::stdout().lock();
                if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
                    // Gözetmen çıkış borusunu kapattı.
                    leave(exit_code::SUPERVISOR_LOST, "heartbeat_channel_closed");
                }
                drop(out);
                thread::sleep(HEARTBEAT_INTERVAL);
            }
        });

    // Süreç = bir ekran ömrü. Ekran (pencere kümesinin tamamı) kapanınca, her
    // nedenle, çıkılır. Monitör düzeni değişince süreç yeniden başlamaz.
    let started = Instant::now();
    let code = loop {
        thread::sleep(Duration::from_millis(100));
        let stats = handle.stats();
        if stats.windows_created == 0 {
            if started.elapsed() > CHILD_PROOF_WAIT {
                break exit_code::NO_PROOF;
            }
        } else if stats.windows_closed >= stats.windows_created {
            break if stats.dismissed_by_user > 0 {
                exit_code::DISMISSED
            } else {
                exit_code::HIDDEN
            };
        }
    };
    handle.stop();
    log_event("surface_child_exit", &[("code", code.to_string())]);
    code
}

/// `KILL_ON_JOB_CLOSE` Job Object: tanıtıcı kapanınca (gözetmen süreci
/// ölünce de) içindeki süreç sonlandırılır.
struct KillOnCloseJob(#[allow(dead_code)] Handle);

fn bind_to_job(process: HANDLE) -> std::io::Result<KillOnCloseJob> {
    // SAFETY: adsız, devralınmayan Job Object.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let job = Handle(raw);
    // SAFETY: düz C yapısı.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: yapı ve boyutu tutarlı.
    let ok = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: iki geçerli tanıtıcı.
    if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(KillOnCloseJob(job))
}

/// Ekran sürecini aynı `kindora-helper.exe` ile başlatır ve Job Object'e bağlar.
pub struct HelperLauncher {
    pub exe: PathBuf,
    pub args: Vec<String>,
}

impl HelperLauncher {
    /// `log_file`: ekran sürecinin kendi kayıt dosyası.
    pub fn new(opts: &SurfaceOptions, log_file: Option<PathBuf>) -> std::io::Result<Self> {
        let mut args = vec!["surface".to_string()];
        if let Some(p) = log_file {
            args.extend(["--log-file".into(), p.display().to_string()]);
        }
        if let Some(p) = &opts.stall_ui {
            args.extend(["--dev-surface-stall-ui".into(), p.display().to_string()]);
        }
        if let Some(p) = &opts.stall_query {
            args.extend(["--dev-surface-stall-query".into(), p.display().to_string()]);
        }
        if opts.full_size {
            args.push("--dev-surface-full-size".into());
        }
        if opts.all_monitors {
            args.push("--dev-surface-all-monitors".into());
        }
        if let Some(p) = &opts.display_file {
            args.extend(["--dev-surface-display-file".into(), p.display().to_string()]);
        }
        if let Some(p) = &opts.stall_diag {
            args.extend(["--dev-surface-stall-diag".into(), p.display().to_string()]);
        }
        Ok(HelperLauncher {
            exe: std::env::current_exe()?,
            args,
        })
    }
}

impl Launcher for HelperLauncher {
    fn launch(&mut self) -> std::io::Result<Launched> {
        let mut child = Command::new(&self.exe)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        match bind_to_job(child.as_raw_handle() as HANDLE) {
            Ok(job) => Ok(Launched {
                child,
                lifetime: Some(Box::new(job)),
            }),
            Err(e) => {
                // Gözetmenin ömrüne bağlanamayan süreç çalıştırılmaz.
                let _ = child.kill();
                let _ = child.wait();
                Err(std::io::Error::other(format!("job object: {e}")))
            }
        }
    }
}
