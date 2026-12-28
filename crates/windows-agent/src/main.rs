use ipc_protocol::RunMode;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows_agent::restriction::RestrictionFlags;
use windows_agent::screen_time::{dev_policy_beside_exe, ScreenTimeConfig};
use windows_agent::{log, run_agent, AgentConfig};

const USAGE: &str = "\
Kindora Agent (P1.C önizleme — kullanım süresi ölçer; kilit/engelleme yok)

Kullanım:
  kindora-agent console [--idle-timeout-ms N] [--socket PATH]
                        [--data-dir DIR | --no-store] [--dev-policy FILE]
                        [--dev-engine-start-gate FILE]
                        [--dev-restriction [--dev-restriction-migrate]]
                        [--dev-parent-policy] [--dev-cloud-config FILE]
      Ön planda çalışır. Ctrl+C ile güvenli kapanır.
      --socket yalnız Unix geliştirme taşımasında geçerlidir.
      --data-dir: SQLite klasörü (varsayılan: Windows %LOCALAPPDATA%\\Kindora\\dev-console,
        Unix soket klasörü/data). --no-store: yalnız bellek.
      --dev-policy: DEV test politika dosyası (varsayılan: agent klasöründeki
        kindora-dev-policy.json). Üretim yetkilendirmesi değildir.
      --dev-engine-start-gate: yalnız test; kullanım süresi motoru bu dosya
        oluşana kadar (en çok 60 sn) başlamaz. Servis modunda yoktur.
      --dev-restriction: DEV/CI. Kısıtlama DURUMUNU etkinleştirir (yalnız iç
        durum; ekran, kilit veya engelleme yok). İstekler yalnız agent
        klasöründeki güvenli kindora-dev-restriction.json dosyasından okunur.
        Veritabanı şema v2 değilse özellik kapalı kalır.
      --dev-restriction-migrate: DEV/CI. --dev-restriction ile birlikte; şema
        v1 veritabanını doğrulanmış yedek aldıktan sonra v2'ye geçirir.
        Yayımlanmış P1.D ikilisi v2 dosyada kalıcı çalışmaz.
      --dev-parent-policy: DEV/CI. Yerel ebeveyn politika yazma kapısını açar.
        Politika yalnız agent klasöründeki güvenli
        kindora-parent-policy-request.json dosyasıyla değişir (yalnız yönetici
        yazabilir). Ebeveyn kimlik doğrulaması DEĞİLDİR. Kısıtlama uygulamaz.
      --dev-cloud-config: DEV/CI. Bulut ayarını (kindora-cloud.json biçimi)
        verilen dosyadan okur. Servis modunda ayar yalnız agent klasöründeki,
        yalnız yöneticinin yazabildiği kindora-cloud.json dosyasıdır.
  kindora-agent service [--dev-restriction [--dev-restriction-migrate]] [--dev-parent-policy]
      Yalnız Windows Service Control Manager tarafından çağrılır.
      Kurulum otomatik değildir; bkz. docs/agent/p1a-windows-agent.md
";

fn parse_console(args: &[String]) -> Result<AgentConfig, String> {
    let mut cfg = AgentConfig::default();
    let mut data_dir: Option<std::path::PathBuf> = None;
    let mut no_store = false;
    let mut dev_policy = dev_policy_beside_exe();
    let mut start_gate: Option<std::path::PathBuf> = None;
    let mut restriction = RestrictionFlags::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} için değer eksik"));
        match a.as_str() {
            "--idle-timeout-ms" => {
                let ms: u64 = value()?.parse().map_err(|_| "geçersiz --idle-timeout-ms")?;
                cfg.limits.idle_timeout = Duration::from_millis(ms);
            }
            #[cfg(unix)]
            "--socket" => cfg.socket_path = value()?.into(),
            "--data-dir" => data_dir = Some(value()?.into()),
            "--no-store" => no_store = true,
            "--dev-policy" => dev_policy = Some(value()?.into()),
            "--dev-engine-start-gate" => start_gate = Some(value()?.into()),
            "--dev-restriction" => restriction.enabled = true,
            "--dev-restriction-migrate" => restriction.migrate = true,
            "--dev-parent-policy" => restriction.parent_policy = true,
            "--dev-cloud-config" => {
                cfg.cloud = windows_agent::cloud::CloudSetup::DevFile(value()?.into());
            }
            other => return Err(format!("bilinmeyen argüman: {other}")),
        }
    }
    let default_dir = || {
        #[cfg(unix)]
        {
            cfg.socket_path.parent().map(|d| d.join("data"))
        }
        #[cfg(windows)]
        {
            windows_agent::platform::default_data_dir(true)
        }
    };
    let dir = if no_store {
        None
    } else {
        data_dir.or_else(default_dir)
    };
    let mut screen_time = ScreenTimeConfig::new(dir, dev_policy);
    screen_time.start_gate = start_gate;
    screen_time.restriction = restriction.config()?;
    screen_time.parent_policy = restriction.parent_policy_config()?;
    cfg.screen_time = Some(screen_time);
    Ok(cfg)
}

fn run_console(args: &[String]) -> ExitCode {
    let cfg = match parse_console(args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = shutdown.clone();
    if let Err(e) = ctrlc::set_handler(move || {
        log::event("shutdown_requested", &[("source", "ctrl_c".into())]);
        flag.store(true, Ordering::SeqCst);
    }) {
        eprintln!("Ctrl+C işleyicisi kurulamadı: {e}");
        return ExitCode::FAILURE;
    }
    match run_agent(RunMode::Console, cfg, shutdown) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("console") => run_console(&args[1..]),
        #[cfg(windows)]
        Some("service") => match windows_agent::service::run_dispatcher() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("servis dağıtıcısı başlatılamadı (yalnız SCM çağırabilir): {e}");
                ExitCode::FAILURE
            }
        },
        #[cfg(not(windows))]
        Some("service") => {
            eprintln!("service modu yalnız Windows'ta desteklenir");
            ExitCode::from(2)
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
