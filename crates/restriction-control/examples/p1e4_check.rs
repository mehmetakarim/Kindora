//! P1.E.4 CI yardımcısı: başka bir hesap (ör. `NT AUTHORITY\LOCAL SERVICE`)
//! altında çalıştırılır ve denetim dosyasını o hesabın gözünden doğrular.
//!
//! Kullanım: `p1e4_check <kurulum-klasörü> <çıktı-dosyası>`
//!
//! Çıktı satırları: `user_sid=…`, `load=…`, `write_file=…`, `create_file=…`.
//! Yalnız okuma ve (başarısız olması beklenen) yazma denemesi yapar; hiçbir
//! kısıtlama başlatmaz.

fn main() {
    #[cfg(windows)]
    {
        use restriction_control::{load, ControlRequest, CONTROL_FILE_NAME};
        use std::path::PathBuf;

        let args: Vec<String> = std::env::args().collect();
        if args.len() != 3 {
            eprintln!("usage: p1e4_check <install-dir> <output-file>");
            std::process::exit(2);
        }
        let dir = PathBuf::from(&args[1]);
        let mut out = Vec::new();

        match restriction_control::windows::process_user_sid() {
            Ok(sid) => out.push(format!("user_sid={sid}")),
            Err(code) => out.push(format!("user_sid=error:{code}")),
        }
        out.push(match load(&dir) {
            Ok(Some(ControlRequest::Apply {
                request_id,
                duration_secs,
            })) => format!("load=ok apply {request_id} {duration_secs}"),
            Ok(Some(ControlRequest::Release { request_id })) => {
                format!("load=ok release {request_id}")
            }
            Ok(None) => "load=none".to_string(),
            Err(e) => format!("load=error {e}"),
        });

        let file = dir.join(CONTROL_FILE_NAME);
        out.push(match std::fs::OpenOptions::new().write(true).open(&file) {
            Ok(_) => "write_file=ALLOWED".to_string(),
            Err(e) => format!("write_file=denied:{}", e.raw_os_error().unwrap_or(0)),
        });
        let probe = dir.join("p1e4-probe.tmp");
        out.push(
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)
            {
                Ok(f) => {
                    drop(f);
                    let _ = std::fs::remove_file(&probe);
                    "create_file=ALLOWED".to_string()
                }
                Err(e) => format!("create_file=denied:{}", e.raw_os_error().unwrap_or(0)),
            },
        );

        let text = out.join("\n") + "\n";
        print!("{text}");
        if let Err(e) = std::fs::write(&args[2], text) {
            eprintln!("output: {e}");
            std::process::exit(3);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("p1e4_check: yalnız Windows");
        std::process::exit(2);
    }
}
