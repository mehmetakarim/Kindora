//! OBS-014 — okuma zaman aşımı ile veri gelişi arasındaki yarış (gerçek
//! Windows adlandırılmış borusu, süreç içi, benzersiz boru adı).
//!
//! `PipeStream` zaman aşımında bekleyen okumayı `CancelIoEx` ile iptal eder.
//! Veri, bekleme süresinin dolması ile iptal çağrısı arasındaki pencerede
//! gelirse okuma **başarıyla tamamlanmıştır**; baytlar borudan çıkmıştır. Bu
//! test, o baytların çağırana ulaşıp ulaşmadığını ölçer.
//!
//! Üretimde pencere çok dardır (agent yoklama aralığı 500 ms, helper yanıt
//! zaman aşımı 3 sn). Burada zaman aşımı sıfıra indirilerek pencere her okuma
//! döngüsünde açılır; mekanizma aynıdır, yalnız sıklık artırılır.
//!
//! DOĞRULAMAZ: OBS-014'teki tek CI olayının bu yarıştan kaynaklandığını (o
//! çalıştırmada kopma nedeni kaydedilmemişti).
#![cfg(windows)]

use ipc_protocol::transport::windows_pipe::{connect_named, PipeServer};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn unique_name() -> String {
    format!(
        r"\\.\pipe\kindora-race-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    )
}

struct Outcome {
    sent: usize,
    received: Vec<u8>,
    timeouts: u64,
}

/// İstemci `writes` adet 4 baytlık sıra numarası yazar; sunucu `read_timeout`
/// ile okur. Yazmalar arasındaki bekleme değişkendir: geliş anı okuma
/// döngüsünün her evresine düşer.
fn transfer(read_timeout: Duration, writes: u32) -> Outcome {
    let name = unique_name();
    let done = Arc::new(AtomicBool::new(false));
    let shutdown = Arc::new(AtomicBool::new(false));
    let (server_done, server_name, flag) = (done.clone(), name.clone(), shutdown.clone());
    let server = thread::spawn(move || {
        let mut srv = PipeServer::with_name(&server_name).expect("server");
        let (mut stream, _peer) = srv
            .accept(read_timeout, &flag)
            .expect("accept")
            .expect("client");
        let mut received = Vec::new();
        let mut timeouts = 0u64;
        let mut quiet_since: Option<Instant> = None;
        let mut buf = [0u8; 64];
        loop {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    received.extend_from_slice(&buf[..n]);
                    quiet_since = None;
                }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    timeouts += 1;
                    // Yazar bittikten sonra 300 ms boyunca veri gelmezse dur.
                    if server_done.load(Ordering::SeqCst) {
                        let since = *quiet_since.get_or_insert_with(Instant::now);
                        if since.elapsed() > Duration::from_millis(300) {
                            break;
                        }
                    }
                }
                Err(e) => panic!("read: {e}"),
            }
        }
        (received, timeouts)
    });

    let started = Instant::now();
    let mut client = loop {
        match connect_named(&name, Duration::from_secs(2), Duration::from_secs(5)) {
            Ok(c) => break c,
            Err(e)
                if e.kind() == ErrorKind::NotFound
                    && started.elapsed() < Duration::from_secs(5) =>
            {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => panic!("connect: {e}"),
        }
    };
    for i in 0..writes {
        client.write_all(&i.to_le_bytes()).expect("write");
        // 0–120 µs arası değişen meşgul bekleme (uyku çözünürlüğü yetmez).
        let pause = Duration::from_micros(u64::from(i % 7) * 20);
        let t = Instant::now();
        while t.elapsed() < pause {
            std::hint::spin_loop();
        }
    }
    done.store(true, Ordering::SeqCst);
    let (received, timeouts) = server.join().expect("server thread");
    drop(client);
    Outcome {
        sent: writes as usize * 4,
        received,
        timeouts,
    }
}

fn expected(writes: u32) -> Vec<u8> {
    (0..writes).flat_map(|i| i.to_le_bytes()).collect()
}

/// Zaman aşımı penceresi hiç açılmazsa (uzun zaman aşımı) veri eksiksizdir:
/// testin kendisi veri kaybettirmiyor.
#[test]
fn no_bytes_are_lost_when_reads_never_time_out() {
    let writes = 5_000;
    let out = transfer(Duration::from_secs(5), writes);
    assert_eq!(out.received.len(), out.sent);
    assert_eq!(out.received, expected(writes));
}

/// OBS-014: zaman aşımı iptali ile tamamlanan okuma yarışınca baytlar
/// kaybolmamalıdır. Düzeltilmemiş taşımada bu test BAŞARISIZ olur (yeniden
/// üretim); düzeltme onaylanıp uygulanana kadar varsayılan çalıştırmada atlanır.
#[test]
#[ignore = "OBS-014: bilinen taşıma kusurunu yeniden üretir; düzeltme ayrı onay bekliyor"]
fn bytes_arriving_during_a_read_timeout_are_not_lost() {
    let writes = 20_000;
    let mut lost_total = 0usize;
    for round in 1..=3 {
        let out = transfer(Duration::ZERO, writes);
        let lost = out.sent.saturating_sub(out.received.len());
        let want = expected(writes);
        let first_gap = out
            .received
            .iter()
            .zip(want.iter())
            .position(|(a, b)| a != b);
        println!(
            "MEASURE: round={round} sent_bytes={} received_bytes={} lost_bytes={lost} read_timeouts={} first_mismatch_at={:?}",
            out.sent,
            out.received.len(),
            out.timeouts,
            first_gap
        );
        lost_total += lost;
    }
    assert_eq!(
        lost_total, 0,
        "zaman aşımı anında gelen baytlar kayboldu (OBS-014 yarışı)"
    );
}
