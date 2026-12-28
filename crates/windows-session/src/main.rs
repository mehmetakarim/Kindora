use ipc_protocol::{CommandType, ReporterKind, ResponseStatus};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows_session::{
    default_activity_log, instance, log_event, run_activity, run_bridge, set_log_file,
    write_bridge_event, Client, HelperConfig, RunMarker,
};

const USAGE: &str = "\
Kindora Session Helper (P1.D önizleme — kısıtlama arayüzü yok)

Kullanım:
  kindora-helper activity [--launch logon-task|manual] [--interval-ms N]
                          [--log-file PATH] [--socket PATH]
                          [--dev-restriction-surface]
      Bağımsız arka plan raporlayıcısı: bu oturumun son girdiden bu yana
      geçen süresini agent'a bildirir. Oturum başına tek örnek; ikincisi
      hemen çıkar (kod 0). Masaüstü uygulamasından bağımsızdır. Ctrl+C veya
      Windows oturumunun kapanmasıyla temiz çıkar. `run` eski adıdır.
      Windows kaydı: %LOCALAPPDATA%\\Kindora\\helper\\activity.log
      --dev-restriction-surface: DEV/CI, yalnız Windows ve yalnız `activity`.
        Agent RESTRICTED bildirdiğinde AYRI bir süreçte (`surface`) NORMAL
        BOYUTLU bir tanılama penceresi gösterilir (tam ekran değil, en üstte
        değil, odak almaz, girdi engellemez, kapatılabilir). `activity`
        pencere oluşturmaz; ekran sürecini başlatır, izler ve güvenilir durum
        yoksa ya da süreç yanıt vermezse sonlandırır. Agent'ın durumunu
        değiştirmez. Varsayılan kapalıdır.
      --dev-surface-full-size: DEV/CI, yalnız --dev-restriction-surface ile.
        Pencere BİRİNCİL monitörün çalışma alanını kaplar (görev çubuğu açıkta).
      --dev-surface-all-monitors: DEV/CI, yalnız --dev-restriction-surface ile.
        Etkin HER monitörün çalışma alanına ayrı bir pencere; monitör, ölçek,
        çözünürlük veya görev çubuğu değişince pencereler yeniden yerleşir.
        İki kipte de pencereler en üstte değildir, odak almaz, girdi
        engellemez ve kapatılabilir (biri kapatılınca hepsi kapanır).
  kindora-helper surface
      Elle kullanım için değildir. Yalnız `activity --dev-restriction-surface`
      tarafından başlatılır; başka yolla başlatılırsa pencere oluşturmadan
      çıkar. Yalnız agent'ın durumunu OKUR ve tanılama penceresini gösterir.
  kindora-helper bridge [--socket PATH]
      Masaüstü uygulamasının alt süreci: stdin'den JSON istek satırları
      (yalnız op=refresh) okur, stdout'a agent durumunu JSON satırları olarak yazar; stdin
      kapanınca çıkar. Elle kullanım için değildir.
  kindora-helper ping|status|health|screen-time|restriction [--socket PATH]
      Tek istek gönderir, yanıtı JSON olarak yazar. `restriction` agent'ın
      kısıtlama durumunu yalnız OKUR (GET_RESTRICTION); değiştiremez.
  kindora-helper policy [--socket PATH]
      Yürürlükteki süre kurallarını, yazma kapısının durumunu ve değişiklik
      geçmişini yalnız OKUR (GET_POLICY).
  kindora-helper policy-preview [--socket PATH]
      stdin'den bir kural taslağı (JSON) okur; agent'ın doğrulamasını ve
      değerlendirmesini yazar (PREVIEW_POLICY). Hiçbir şeyi DEĞİŞTİRMEZ.
      Politika yazan komut yoktur.
  kindora-helper pairing|pairing-start|pairing-cancel [--socket PATH]
      Cihaz eşleştirme durumu; eşleştirilmemiş cihazda kısa ömürlü kod ister
      ya da bekleyen isteği iptal eder. Yetki vermez: cihazı aileye yalnız
      ebeveynin sunucudaki onayı bağlar. Eşleştirmeyi kaldıran komut yoktur.
  kindora-helper recovery-start [--socket PATH]
      Yalnız eşleştirilmiş cihazda kurtarma kodu ister. Sahipliği DEĞİŞTİRMEZ.
      Cihazdaki sahiplik onayını veren komut yoktur (ADR-0020).
  kindora-helper report-activity [--socket PATH]
      Bu oturumun son girdiden bu yana geçen süresini bir kez bildirir.
  kindora-helper idle
      Yalnız yerel ölçüm: son girdiden bu yana geçen süreyi (ms) yazar.
      Çıkış kodu: 0 OK, 1 agent hata yanıtı, 3 bağlantı/iletişim hatası.
  --socket yalnız Unix geliştirme taşımasında geçerlidir.
";

struct Args {
    cfg: HelperConfig,
    log_file: Option<PathBuf>,
    /// `Some`: kısıtlama tanılama penceresi etkin (P1.E.6A, yalnız DEV/CI).
    surface: Option<windows_session::surface::SurfaceOptions>,
}

/// `surface_role`: `surface` alt komutu (ekran sürecinin kendisi).
fn parse(args: &[String], surface_role: bool) -> Result<Args, String> {
    let mut cfg = HelperConfig::default();
    let mut log_file = None;
    let mut surface_enabled = surface_role;
    let mut surface = windows_session::surface::SurfaceOptions::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} için değer eksik"));
        match a.as_str() {
            "--heartbeat-ms" | "--interval-ms" => {
                let ms: u64 = value()?.parse().map_err(|_| format!("geçersiz {a}"))?;
                cfg.heartbeat_interval = Duration::from_millis(ms.max(50));
            }
            "--launch" => {
                cfg.reporter_kind = match value()?.as_str() {
                    "logon-task" => ReporterKind::BackgroundLogonTask,
                    "manual" => ReporterKind::BackgroundManual,
                    other => return Err(format!("geçersiz --launch: {other}")),
                }
            }
            "--log-file" => log_file = Some(PathBuf::from(value()?)),
            "--dev-restriction-surface" => surface_enabled = true,
            // Yalnız test: dosya varken ilgili iş parçacığı takılır.
            "--dev-surface-stall-ui" => surface.stall_ui = Some(PathBuf::from(value()?)),
            "--dev-surface-stall-query" => surface.stall_query = Some(PathBuf::from(value()?)),
            "--dev-surface-stall-diag" => surface.stall_diag = Some(PathBuf::from(value()?)),
            // Yalnız DEV/CI: tek monitörde, en üstte olmayan tam boyutlu pencere.
            "--dev-surface-full-size" => surface.full_size = true,
            // Yalnız DEV/CI: etkin her monitöre ayrı tam boyutlu pencere
            // (P1.E.6B.2). TOPMOST değil, odak almaz, kapatılabilir.
            "--dev-surface-all-monitors" => surface.all_monitors = true,
            "--dev-surface-display-file" => {
                surface.display_file = Some(PathBuf::from(value()?));
            }
            #[cfg(unix)]
            "--socket" => cfg.socket_path = value()?.into(),
            other => return Err(format!("bilinmeyen argüman: {other}")),
        }
    }
    if !surface_enabled
        && (surface.stall_ui.is_some()
            || surface.stall_query.is_some()
            || surface.stall_diag.is_some()
            || surface.full_size
            || surface.all_monitors
            || surface.display_file.is_some())
    {
        return Err("--dev-surface-* yalnız --dev-restriction-surface ile kullanılır".into());
    }
    Ok(Args {
        cfg,
        log_file,
        surface: surface_enabled.then_some(surface),
    })
}

/// Arka plan raporlayıcısı. Çıkış: 0 (temiz / zaten çalışıyor), 1 (kilit hatası).
fn activity(
    mut cfg: HelperConfig,
    log_file: Option<PathBuf>,
    surface: Option<windows_session::surface::SurfaceOptions>,
) -> ExitCode {
    if !ReporterKind::is_background(Some(cfg.reporter_kind)) {
        cfg.reporter_kind = ReporterKind::BackgroundManual;
    }
    let log_file = log_file.or_else(default_activity_log);
    if let Some(path) = &log_file {
        if let Err(e) = set_log_file(path) {
            eprintln!("kayıt dosyası açılamadı ({}): {e}", path.display());
        }
    }
    let _guard = match instance::acquire(&cfg) {
        Ok(Some(g)) => g,
        Ok(None) => {
            log_event(
                "already_running",
                &[
                    ("pid", std::process::id().to_string()),
                    ("kind", cfg.reporter_kind.as_str().into()),
                ],
            );
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            log_event("instance_lock_failed", &[("error", e.to_string())]);
            return ExitCode::from(1);
        }
    };
    let (marker, previous) = match &log_file {
        Some(p) => RunMarker::create(p),
        None => (None, None),
    };
    if let Some(prev) = previous {
        // Önceki örnek sonlandırıldı veya çöktü (temiz çıkış izini silemedi).
        log_event(
            "previous_exit",
            &[("state", "unclean".into()), ("previous", prev)],
        );
    }

    let shutdown = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    // Windows: konsol kapanış / oturum sonu olaylarında izin silinmesini
    // bekleyen kendi işleyicimiz (OBS-011). Unix: Ctrl+C (SIGINT).
    #[cfg(windows)]
    if let Err(e) = windows_session::console_ctrl::install(shutdown.clone(), stopped.clone()) {
        log_event("console_handler_failed", &[("error", e.to_string())]);
    }
    #[cfg(unix)]
    {
        let flag = shutdown.clone();
        if let Err(e) = ctrlc::set_handler(move || {
            log_event("shutdown_requested", &[("source", "ctrl_c".into())]);
            flag.store(true, Ordering::SeqCst);
        }) {
            log_event("ctrl_c_handler_failed", &[("error", e.to_string())]);
        }
    }
    #[cfg(windows)]
    if let Err(e) = windows_session::session_end::watch(shutdown.clone(), stopped.clone()) {
        log_event("session_end_watch_failed", &[("error", e.to_string())]);
    }
    // Kısıtlama ekranı (yalnız açık DEV/CI bayrağıyla) AYRI bir süreçtir
    // (P1.E.6B.0). Bu süreç pencere oluşturmaz; yalnız gözetir. Gözetmen kendi
    // salt okunur bağlantısını kullanır; etkinlik raporlamasını etkilemez ve
    // ekran süreci başarısız olsa da raporlama sürer.
    #[cfg(windows)]
    let surface_handle = surface.and_then(|opts| {
        use windows_session::surface::{process::HelperLauncher, supervisor, AgentSource};
        let surface_log = log_file.as_ref().map(|p| p.with_extension("surface.log"));
        let started = HelperLauncher::new(&opts, surface_log).and_then(|launcher| {
            // Ekran kararı yalnız kimliği doğrulanmış agent'a dayanır.
            let mut source_cfg = cfg.clone();
            source_cfg.verify_agent_server = true;
            supervisor::start(
                Box::new(AgentSource::new(source_cfg)),
                Box::new(launcher),
                Box::new(supervisor::os_nonce),
            )
        });
        match started {
            Ok(h) => Some(h),
            Err(e) => {
                log_event("surface_start_failed", &[("error", e.to_string())]);
                None
            }
        }
    });
    #[cfg(not(windows))]
    if surface.is_some() {
        log_event(
            "surface_start_failed",
            &[("error", "yalnız Windows'ta desteklenir".into())],
        );
    }
    run_activity(&cfg, &shutdown);
    // Temiz çıkış: ekran süreci bırakılmaz.
    #[cfg(windows)]
    if let Some(h) = surface_handle {
        h.stop();
    }
    if let Some(m) = marker {
        m.clear();
    }
    stopped.store(true, Ordering::SeqCst);
    ExitCode::SUCCESS
}

/// Ekran süreci (P1.E.6B.0). Gözetmen olmadan başlatılırsa pencere
/// oluşturmadan çıkar. Etkinlik raporu göndermez (raporlayıcı türü yoktur).
fn surface_process(
    cfg: HelperConfig,
    log_file: Option<PathBuf>,
    opts: windows_session::surface::SurfaceOptions,
) -> ExitCode {
    if let Some(path) = &log_file {
        if let Err(e) = set_log_file(path) {
            eprintln!("kayıt dosyası açılamadı ({}): {e}", path.display());
        }
    }
    #[cfg(windows)]
    {
        let code = windows_session::surface::process::run_surface_process(cfg, opts);
        ExitCode::from(code.clamp(0, 255) as u8)
    }
    #[cfg(not(windows))]
    {
        let _ = (cfg, opts);
        log_event(
            "surface_refused",
            &[("reason", "yalnız Windows'ta desteklenir".into())],
        );
        ExitCode::from(windows_session::surface::supervisor::exit_code::UNSUPPORTED as u8)
    }
}

fn one_shot(cfg: &HelperConfig, command: CommandType) -> ExitCode {
    let result = Client::connect(cfg).and_then(|mut c| c.request(command));
    match result {
        Ok(resp) => {
            println!("{}", serde_json::to_string(&resp).unwrap_or_default());
            if resp.status == ResponseStatus::Ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("hata: {e}");
            ExitCode::from(3)
        }
    }
}

/// `policy-preview`: stdin'den bir kural taslağı (JSON) okur, agent'ın
/// doğrulama ve değerlendirmesini yazar. Salt okunur; politika değişmez.
fn policy_preview(cfg: &HelperConfig) -> ExitCode {
    use std::io::Read;
    const MAX_DRAFT_BYTES: u64 = 4096;
    let mut text = String::new();
    if std::io::stdin()
        .take(MAX_DRAFT_BYTES + 1)
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_DRAFT_BYTES
    {
        eprintln!("hata: taslak okunamadı veya çok büyük");
        return ExitCode::from(2);
    }
    let draft: ipc_protocol::PolicyRules =
        match serde_json::from_str(text.trim_start_matches('\u{feff}').trim()) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("hata: taslak geçersiz: {e}");
                return ExitCode::from(2);
            }
        };
    match Client::connect(cfg).and_then(|mut c| c.preview_policy(draft)) {
        Ok(resp) => {
            println!("{}", serde_json::to_string(&resp).unwrap_or_default());
            if resp.status == ResponseStatus::Ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("hata: {e}");
            ExitCode::from(3)
        }
    }
}

/// Masaüstü köprüsü: stdin satırları → istek kanalı; olaylar → stdout.
fn bridge(cfg: &HelperConfig) -> ExitCode {
    use ipc_protocol::bridge::{decode_bridge_request, BridgeEvent, MAX_BRIDGE_LINE_BYTES};
    use std::io::{BufRead, Read};
    use std::sync::mpsc;

    let shutdown = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    // Okuyucu iş parçacığı stdin EOF'unda kanalı bırakır → köprü kapanır.
    // Reddedilen satır hemen bildirilir (stdout kilidiyle, olaylar karışmaz).
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut line = String::new();
        loop {
            line.clear();
            // Satır sınırı: sınırsız bellek kullanımı yok.
            let mut limited = (&mut input).take(MAX_BRIDGE_LINE_BYTES as u64 + 1);
            match limited.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let too_long = !line.ends_with('\n') && line.len() > MAX_BRIDGE_LINE_BYTES;
            let result = if too_long {
                Err("line too long".to_string())
            } else {
                decode_bridge_request(&line).map_err(|e| e.to_string())
            };
            match result {
                Ok(req) => {
                    if tx.send(req).is_err() {
                        break;
                    }
                }
                Err(reason) => {
                    let event = BridgeEvent::RequestRejected { reason };
                    if !write_bridge_event(&mut std::io::stdout().lock(), &event) || too_long {
                        break;
                    }
                }
            }
        }
    });

    let mut emit = |e: &BridgeEvent| write_bridge_event(&mut std::io::stdout().lock(), e);
    run_bridge(cfg, &rx, &shutdown, &mut emit);
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let Args {
        mut cfg,
        log_file,
        surface,
    } = match parse(&args[1..], cmd == "surface") {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // BUG-003: LocalService agent'ın bu sürecin exe yolunu okuyabilmesi için.
    // Başarısızlık helper'ı durdurmaz; agent yolu okuyamazsa zaten reddeder.
    #[cfg(windows)]
    if let Err(e) = ipc_protocol::transport::windows_pipe::grant_agent_process_query() {
        log_event("process_query_grant_failed", &[("error", e.to_string())]);
    }
    // Ekranı yalnız arka plan helper'ı yönetir; köprü ve tek seferlik komutlar
    // pencere oluşturamaz.
    if surface.is_some() && !matches!(cmd, "activity" | "run" | "surface") {
        eprintln!("--dev-restriction-surface yalnız `activity` ile kullanılır\n\n{USAGE}");
        return ExitCode::from(2);
    }
    match cmd {
        "activity" | "run" => activity(cfg, log_file, surface),
        "surface" => surface_process(cfg, log_file, surface.unwrap_or_default()),
        "bridge" => {
            // Köprü yalnız yedek raporlayıcıdır; agent arka plan helper'ını önceler.
            cfg.reporter_kind = ReporterKind::DesktopBridge;
            bridge(&cfg)
        }
        "ping" => one_shot(&cfg, CommandType::Ping),
        "status" => one_shot(&cfg, CommandType::GetStatus),
        "health" => one_shot(&cfg, CommandType::HealthCheck),
        "screen-time" => one_shot(&cfg, CommandType::GetScreenTime),
        "restriction" => one_shot(&cfg, CommandType::GetRestriction),
        "pairing" => one_shot(&cfg, CommandType::GetPairing),
        "pairing-start" => one_shot(&cfg, CommandType::StartPairing),
        "pairing-cancel" => one_shot(&cfg, CommandType::CancelPairing),
        "recovery-start" => one_shot(&cfg, CommandType::StartRecovery),
        "policy" => one_shot(&cfg, CommandType::GetPolicy),
        "policy-preview" => policy_preview(&cfg),
        "report-activity" => {
            let idle = windows_session::activity::idle_ms();
            match Client::connect(&cfg).and_then(|mut c| c.report_activity(idle)) {
                Ok(resp) => {
                    println!("{}", serde_json::to_string(&resp).unwrap_or_default());
                    if resp.status == ResponseStatus::Ok {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(e) => {
                    eprintln!("hata: {e}");
                    ExitCode::from(3)
                }
            }
        }
        "idle" => match windows_session::activity::idle_ms() {
            Some(ms) => {
                println!("{{\"idle_ms\":{ms}}}");
                ExitCode::SUCCESS
            }
            None => {
                println!("{{\"idle_ms\":null}}");
                ExitCode::from(1)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
