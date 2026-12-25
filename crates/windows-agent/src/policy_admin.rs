//! Agent'ta yerel ebeveyn politika yönetimi (P2.A, ADR-0018).
//!
//! - **Varsayılan kapalı.** Yalnız `--dev-parent-policy` ile açılır (DEV/CI).
//!   Kapalıyken istek dosyası okunmaz, politika deposu açılmaz.
//! - Tek yazma yolu: agent'ın kurulum klasöründeki istek dosyası
//!   ([`policy_admin::REQUEST_FILE_NAME`]). Dosya, DEV kısıtlama denetim
//!   dosyasıyla **aynı** güven denetimlerinden geçer
//!   ([`restriction_control::load_bytes`]): klasör ve dosya yalnız SYSTEM /
//!   Administrators / TrustedInstaller tarafından yazılabiliyorsa kabul edilir.
//! - Bu, yönetici olmayan bir sürecin (çocuk arayüzü dahil) politika
//!   değiştirmesini engeller. **Ebeveyn kimlik doğrulaması değildir:** hesap
//!   yöneticiyse (ADR-0012) dosyayı yazabilir.
//! - IPC'de yazma komutu yoktur; sonuç salt okunur `GET_POLICY` ile görülür.
//! - Kısıtlama uygulamaz: yalnız P1.F politika motorunun kurallarını değiştirir.

use ipc_protocol::{
    PolicyAdminStatus, PolicyChange, PolicyChangeOutcome, PolicySource, PolicyStatus,
    PolicyWriteGate, MAX_POLICY_HISTORY, POLICY_ADMIN_SNAPSHOT_VERSION,
};
use policy_admin::request::MAX_REQUEST_FILE_BYTES;
use policy_admin::{
    parse_request, Decision, Managed, Manager, PolicyStore, AUTHORITY_DEV_ADMIN_FILE,
    REQUEST_FILE_NAME,
};
use restriction_control::FileError;
use screen_time::engine::LifecycleEvent;
use screen_time::policy::Resolution;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Politika isteği dosyasının kaynağı. Gerçek kaynak güven denetimi yapar;
/// testler yerine sahte kaynak koyar.
pub trait PolicyRequestSource: Send + Sync + std::fmt::Debug {
    /// `Ok(None)`: istek yok. `Err`: dosya ya da klasör güvenilir değil.
    fn load(&self) -> Result<Option<Vec<u8>>, FileError>;
}

/// Agent'ın kurulum klasöründeki istek dosyası, güven denetimleriyle.
#[derive(Debug)]
pub struct TrustedDirSource {
    pub dir: PathBuf,
}

impl PolicyRequestSource for TrustedDirSource {
    fn load(&self) -> Result<Option<Vec<u8>>, FileError> {
        restriction_control::load_bytes(&self.dir, REQUEST_FILE_NAME, MAX_REQUEST_FILE_BYTES)
    }
}

#[derive(Debug, Clone)]
pub struct ParentPolicyConfig {
    pub source: Arc<dyn PolicyRequestSource>,
    pub poll_every: Duration,
}

impl ParentPolicyConfig {
    /// İstek dosyası agent'ın çalıştırılabilir dosyasının klasöründe aranır.
    pub fn beside_exe() -> Option<Self> {
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        Some(ParentPolicyConfig {
            source: Arc::new(TrustedDirSource { dir }),
            poll_every: Duration::from_secs(3),
        })
    }
}

fn event(wall_ms: u64, kind: &'static str, detail: String) -> LifecycleEvent {
    LifecycleEvent {
        wall_ms,
        kind,
        detail,
    }
}

fn change_detail(c: &PolicyChange) -> String {
    format!(
        "request_id={} outcome={} code={} from_revision={} to_revision={} authority={}",
        c.request_id,
        c.outcome.as_str(),
        c.code.as_deref().unwrap_or("-"),
        c.from_revision,
        c.to_revision,
        c.authority
    )
}

fn new_policy_id() -> Option<String> {
    let a = crate::platform::random_u64()?;
    let b = crate::platform::random_u64()?;
    Some(format!("{a:016x}{b:016x}"))
}

/// Yönetilen politikanın motor için çözümü.
pub fn managed_resolution(m: &Managed) -> Resolution {
    Resolution {
        active: m.policy,
        info: m.policy.info(PolicySource::ParentLocal, PolicyStatus::Ok),
        store: None,
        detail: None,
    }
}

/// Motor döngüsünün sahip olduğu durum (tek iş parçacığı).
#[derive(Debug)]
pub struct PolicyAdminRuntime {
    gate: PolicyWriteGate,
    gate_detail: Option<String>,
    manager: Option<Manager>,
    source: Option<Arc<dyn PolicyRequestSource>>,
    managed: Option<Managed>,
    last_request: Option<PolicyChange>,
    /// Kullanılamayan dosyanın son hata kodu (aynı hata yinelenmez).
    last_unusable: Option<String>,
    poll_every: Duration,
    last_poll: Option<Instant>,
}

impl PolicyAdminRuntime {
    /// Kapı kapalı (varsayılan).
    pub fn disabled() -> Self {
        PolicyAdminRuntime {
            gate: PolicyWriteGate::Disabled,
            gate_detail: Some("not_enabled".into()),
            manager: None,
            source: None,
            managed: None,
            last_request: None,
            last_unusable: None,
            poll_every: Duration::from_secs(3600),
            last_poll: None,
        }
    }

    fn unavailable(detail: &str) -> Self {
        PolicyAdminRuntime {
            gate: PolicyWriteGate::Unavailable,
            gate_detail: Some(detail.to_owned()),
            ..Self::disabled()
        }
    }

    /// Kapıyı açar. Kalıcı depo yoksa, açılamıyorsa ya da kayıt okunamıyorsa
    /// kapı `UNAVAILABLE` olur: istek okunmaz, yönetilen politika kullanılmaz.
    pub fn start(
        cfg: ParentPolicyConfig,
        data_dir: Option<&Path>,
        wall_ms: u64,
    ) -> (Self, Vec<LifecycleEvent>) {
        let rt = match data_dir {
            None => Self::unavailable("no_persistent_store"),
            Some(dir) => match PolicyStore::open(dir) {
                Err(e) => Self::unavailable(e.code()),
                Ok(store) => {
                    let manager = Manager::new(store, AUTHORITY_DEV_ADMIN_FILE);
                    match manager.current() {
                        Err(e) => Self::unavailable(e.code()),
                        Ok(managed) => PolicyAdminRuntime {
                            gate: PolicyWriteGate::DevAdminFile,
                            gate_detail: None,
                            manager: Some(manager),
                            source: Some(cfg.source),
                            managed,
                            last_request: None,
                            last_unusable: None,
                            poll_every: cfg.poll_every,
                            last_poll: None,
                        },
                    }
                }
            },
        };
        let detail = format!(
            "gate={:?} detail={} revision={}",
            rt.gate,
            rt.gate_detail.as_deref().unwrap_or("-"),
            rt.managed.as_ref().map_or(0, |m| m.meta.revision)
        );
        (rt, vec![event(wall_ms, "PARENT_POLICY_GATE", detail)])
    }

    pub fn managed(&self) -> Option<&Managed> {
        self.managed.as_ref()
    }

    fn unusable(
        &mut self,
        outcome: PolicyChangeOutcome,
        code: &str,
        wall_ms: u64,
        out: &mut Vec<LifecycleEvent>,
    ) {
        if self.last_unusable.as_deref() == Some(code) {
            return;
        }
        self.last_unusable = Some(code.to_owned());
        if let Some(m) = self.manager.as_mut() {
            let change = m.record_unusable(outcome, code, wall_ms);
            out.push(event(
                wall_ms,
                "PARENT_POLICY_REJECTED",
                change_detail(&change),
            ));
            self.last_request = Some(change);
        }
    }

    /// İstek dosyasını (aralığı geldiyse) denetler. Dönüş: yönetilen politika
    /// değişti mi, ve kayda geçecek olaylar.
    pub fn poll(&mut self, now: Instant, wall_ms: u64) -> (bool, Vec<LifecycleEvent>) {
        let mut out = vec![];
        let Some(source) = self.source.clone() else {
            return (false, out);
        };
        if self
            .last_poll
            .is_some_and(|t| now.saturating_duration_since(t) < self.poll_every)
        {
            return (false, out);
        }
        self.last_poll = Some(now);
        let bytes = match source.load() {
            Ok(None) => {
                self.last_unusable = None;
                return (false, out);
            }
            Err(FileError::Unsupported) => {
                // Bu platformda dosya güveni doğrulanamaz: kapı kullanılamaz.
                if self.gate != PolicyWriteGate::Unavailable {
                    self.gate = PolicyWriteGate::Unavailable;
                    self.gate_detail = Some("unsupported_platform".into());
                    self.source = None;
                    out.push(event(
                        wall_ms,
                        "PARENT_POLICY_GATE",
                        "gate=Unavailable detail=unsupported_platform".into(),
                    ));
                }
                return (false, out);
            }
            // Meşgul dosya geçicidir: sonraki denetimde yeniden okunur.
            Err(FileError::FileBusy) => return (false, out),
            Err(e) => {
                self.unusable(
                    PolicyChangeOutcome::RejectedUntrusted,
                    e.code(),
                    wall_ms,
                    &mut out,
                );
                return (false, out);
            }
            Ok(Some(b)) => b,
        };
        let req = match parse_request(&bytes) {
            Ok(r) => r,
            Err(e) => {
                self.unusable(
                    PolicyChangeOutcome::RejectedInvalid,
                    e.code(),
                    wall_ms,
                    &mut out,
                );
                return (false, out);
            }
        };
        self.last_unusable = None;
        let Some(manager) = self.manager.as_mut() else {
            return (false, out);
        };
        match manager.handle(&req, wall_ms, &mut new_policy_id) {
            Decision::AlreadyHandled => (false, out),
            Decision::Applied(managed, change) => {
                out.push(event(
                    wall_ms,
                    "PARENT_POLICY_APPLIED",
                    change_detail(&change),
                ));
                self.managed = Some(*managed);
                self.last_request = Some(change);
                (true, out)
            }
            Decision::Rejected(change) => {
                // Kaydedilemeyen istek her denetimde yeniden denenir; aynı
                // sonuç yinelenerek kayda geçmez.
                let same = self.last_request.as_ref().is_some_and(|l| {
                    (l.request_id, l.outcome, &l.code)
                        == (change.request_id, change.outcome, &change.code)
                });
                if !same {
                    out.push(event(
                        wall_ms,
                        "PARENT_POLICY_REJECTED",
                        change_detail(&change),
                    ));
                }
                self.last_request = Some(change);
                (false, out)
            }
        }
    }

    /// `GET_POLICY` yanıtı. `effective`: motorun şu an uyguladığı politika.
    pub fn status(&self, effective: &Resolution, wall_ms: u64) -> PolicyAdminStatus {
        let history = self
            .manager
            .as_ref()
            .map(|m| m.store().history(MAX_POLICY_HISTORY))
            .unwrap_or_default();
        PolicyAdminStatus {
            snapshot_version: POLICY_ADMIN_SNAPSHOT_VERSION,
            write_gate: self.gate,
            gate_detail: self.gate_detail.clone(),
            source: effective.info.source,
            policy_status: effective.info.status,
            base_revision: self.managed.as_ref().map_or(0, |m| m.meta.revision),
            managed: self.managed.as_ref().map(|m| m.meta.clone()),
            rules: effective.active.to_rules(),
            last_request: self
                .last_request
                .clone()
                .or_else(|| history.first().cloned()),
            history,
            computed_at_ms: wall_ms,
        }
    }
}
