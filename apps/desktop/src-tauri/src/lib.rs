//! Kindora Desktop — P1.B masaüstü kabuğu.
//!
//! Güven sınırı (ADR-0013): bu süreç agent'a **bağlanmaz**. Agent durumunu
//! yanındaki `kindora-helper.exe`'yi `bridge` modunda alt süreç olarak çalıştırıp
//! stdio üzerinden okur. Ön yüz yalnız iki komut çağırabilir
//! (`get_agent_state`, `refresh_agent`) ve `agent-state` olayını dinleyebilir.
//!
//! P2.A: `--parent` ile ebeveyn kipi açılır ([`parent`]); çocuk kipinde ebeveyn
//! komutları reddedilir ve hiçbir yazma yolu yoktur.
//!
//! Bu sürüm hiçbir kısıtlama uygulamaz: tam ekran, always-on-top, giriş
//! engelleme, otomatik başlatma, yetki yükseltme veya servis kurulumu yoktur.
//! Pencereyi kapatmak yalnız masaüstü uygulamasını ve onun köprü helper'ını
//! kapatır; Windows servisi (agent) SCM tarafından, bağımsız arka plan helper'ı
//! (`kindora-helper activity`, P1.D) oturum açılışı görevi tarafından yönetilir
//! ve ikisi de çalışmaya devam eder. Bu uygulama arka plan helper'ını başlatmaz
//! veya durdurmaz; köprü yalnız arka plan helper'ı yokken yedek raporlayıcıdır.

pub mod logging;
pub mod parent;
pub mod supervisor;
pub mod view;

use ipc_protocol::{ApprovalSubject, PairingStatus, PolicyAdminStatus, PolicyPreview, PolicyRules};
use logging::Logger;
use parent::{AppMode, SaveReceipt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use supervisor::{HelperCommand, Supervisor};
use tauri::{Emitter, Manager, RunEvent, State, WindowEvent};
use view::AgentView;

pub const AGENT_STATE_EVENT: &str = "agent-state";
/// Maskotun "güvenli kapanış" mesajının görünmesi için kısa süre.
const CLOSE_MESSAGE_DELAY: Duration = Duration::from_millis(700);
const HELPER_STOP_TIMEOUT: Duration = Duration::from_secs(2);

struct AppState {
    supervisor: Supervisor,
    closing: AtomicBool,
    mode: AppMode,
    /// `kindora-helper` dosyasının yolu (tek seferlik salt okunur komutlar için).
    helper: PathBuf,
    log: Arc<Logger>,
}

#[tauri::command]
fn get_agent_state(state: State<'_, AppState>) -> AgentView {
    state.supervisor.view()
}

#[tauri::command]
fn refresh_agent(state: State<'_, AppState>) -> Result<(), String> {
    state.supervisor.refresh()
}

/// Uygulamanın kipi. Ön yüz hangi arayüzü göstereceğine buna göre karar verir;
/// yetki bu değerden **gelmez** (kaydetme, dosya sistemi izniyle sınırlıdır).
#[tauri::command]
fn get_app_mode(state: State<'_, AppState>) -> AppMode {
    state.mode
}

fn require_parent(state: &AppState) -> Result<(), String> {
    if state.mode == AppMode::Parent {
        Ok(())
    } else {
        Err("not_parent_mode".into())
    }
}

/// Salt okunur: yürürlükteki kurallar, yazma kapısı ve değişiklik geçmişi.
#[tauri::command]
async fn parent_get_policy(state: State<'_, AppState>) -> Result<PolicyAdminStatus, String> {
    require_parent(&state)?;
    parent::get_policy(&state.helper)
}

/// Salt okunur: taslağın agent'taki doğrulaması ve değerlendirmesi.
#[tauri::command]
async fn parent_preview_policy(
    state: State<'_, AppState>,
    rules: PolicyRules,
) -> Result<PolicyPreview, String> {
    require_parent(&state)?;
    parent::preview_policy(&state.helper, &rules)
}

/// Kuralları agent klasöründeki istek dosyasına yazar. Yazabilmek yönetici
/// izni ister; uygulayıp uygulamamaya agent karar verir.
#[tauri::command]
async fn parent_save_policy(
    state: State<'_, AppState>,
    base_revision: u32,
    rules: PolicyRules,
) -> Result<SaveReceipt, String> {
    require_parent(&state)?;
    let request_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let dir = parent::request_dir(&state.helper)?;
    let result = parent::write_request(&dir, request_id, base_revision, &rules);
    // Yalnız sonuç kodu: kurallar kayda yazılmaz.
    state.log.event(
        "parent_policy_request",
        &[(
            "result",
            match &result {
                Ok(_) => "written".to_string(),
                Err(code) => code.clone(),
            },
        )],
    );
    result
}

/// Cihaz eşleştirme (P2.B, ADR-0019). İki kipte de çalışır; yetki vermez:
/// cihazı aileye yalnız ebeveynin sunucudaki onayı bağlar. Yanıtta anahtar,
/// imza veya cihaz kimliği yoktur; eşleştirme kodu kayda yazılmaz.
#[tauri::command]
async fn pairing_status(state: State<'_, AppState>) -> Result<PairingStatus, String> {
    parent::pairing(&state.helper, "pairing")
}

#[tauri::command]
async fn pairing_start(state: State<'_, AppState>) -> Result<PairingStatus, String> {
    let r = parent::pairing(&state.helper, "pairing-start");
    log_pairing(&state.log, "start", &r);
    r
}

#[tauri::command]
async fn pairing_cancel(state: State<'_, AppState>) -> Result<PairingStatus, String> {
    let r = parent::pairing(&state.helper, "pairing-cancel");
    log_pairing(&state.log, "cancel", &r);
    r
}

/// Kurtarma kodu ister (P2.C, ADR-0020). Sahipliği değiştirmez.
#[tauri::command]
async fn recovery_start(state: State<'_, AppState>) -> Result<PairingStatus, String> {
    let r = parent::pairing(&state.helper, "recovery-start");
    log_pairing(&state.log, "recovery", &r);
    r
}

/// Cihazdaki sahiplik onayı: yalnız ebeveyn kipinde ve yalnız yönetici izniyle
/// yazılabilen dosyayla. Anahtar kayda yazılmaz.
#[tauri::command]
async fn parent_approve_ownership(
    state: State<'_, AppState>,
    subject: ApprovalSubject,
    check_number: String,
    approval_key: String,
) -> Result<(), String> {
    require_parent(&state)?;
    let dir = parent::request_dir(&state.helper)?;
    let result = parent::write_ownership_approval(&dir, subject, &check_number, &approval_key);
    let code = match &result {
        Ok(()) => "written".to_string(),
        Err(code) => code.clone(),
    };
    state.log.event("ownership_approval", &[("result", code)]);
    result
}

fn log_pairing(log: &Logger, op: &str, r: &Result<PairingStatus, String>) {
    let result = match r {
        Ok(s) => s.request_result.clone().unwrap_or_default(),
        Err(code) => code.clone(),
    };
    log.event("pairing_request", &[("op", op.into()), ("result", result)]);
}

fn helper_command() -> std::io::Result<HelperCommand> {
    // Yalnız geliştirme derlemesi: `tauri dev` sırasında helper başka klasördedir.
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("KINDORA_HELPER_PATH") {
        return Ok(HelperCommand {
            program: p.into(),
            args: vec!["bridge".into()],
        });
    }
    HelperCommand::beside_current_exe()
}

pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_agent_state,
            refresh_agent,
            get_app_mode,
            parent_get_policy,
            parent_preview_policy,
            parent_save_policy,
            pairing_status,
            pairing_start,
            pairing_cancel,
            recovery_start,
            parent_approve_ownership
        ])
        .setup(|app| {
            let log = Arc::new(Logger::open_in(app.path().app_log_dir().ok()));
            let cmd = helper_command()?;
            let mode = AppMode::from_args(std::env::args());
            let helper = cmd.program.clone();
            if mode == AppMode::Parent {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_title("Kindora — Ebeveyn paneli");
                }
            }
            log.event(
                "app_started",
                &[
                    ("version", env!("CARGO_PKG_VERSION").into()),
                    ("mode", format!("{mode:?}")),
                    ("pid", std::process::id().to_string()),
                    ("helper", cmd.program.display().to_string()),
                    (
                        "log",
                        log.path()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    ),
                ],
            );
            let handle = app.handle().clone();
            let supervisor = Supervisor::start(
                cmd,
                log.clone(),
                Box::new(move |v: &AgentView| {
                    let _ = handle.emit(AGENT_STATE_EVENT, v);
                }),
            );
            app.manage(AppState {
                supervisor,
                closing: AtomicBool::new(false),
                mode,
                helper,
                log,
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.closing.swap(true, Ordering::SeqCst) {
                    return; // ikinci kapatma isteği: beklemeden kapan
                }
                api.prevent_close();
                state.supervisor.set_closing();
                let supervisor = state.supervisor.clone();
                let app = window.app_handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(CLOSE_MESSAGE_DELAY);
                    supervisor.shutdown(HELPER_STOP_TIMEOUT);
                    app.exit(0);
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build Kindora Desktop");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.supervisor.shutdown(HELPER_STOP_TIMEOUT);
            }
        }
    });
}
