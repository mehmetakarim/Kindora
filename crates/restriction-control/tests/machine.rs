//! P1.E.4 — doğrulanmış denetim isteğinin durum makinesiyle birlikte davranışı.
//!
//! Yalnız **testte** bütünleştirilir: agent bu crate'i kullanmaz, dosya
//! izlenmez, gerçek kısıtlama başlatılmaz (P1.E.5).

use restriction::*;
use restriction_control::{parse, ControlRequest};

const T0: u64 = 1_800_000_000_000;

fn at(secs: u64) -> TimeSample {
    TimeSample {
        wall_ms: Some(T0 + secs * 1000),
        mono_ms: Some(10_000 + secs * 1000),
        epoch: Some(ClockEpoch(1)),
        resumed_from_suspend: false,
    }
}

fn file(action: &str, id: u64, extra: &str) -> Vec<u8> {
    format!(
        r#"{{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"{action}","request_id":{id}{extra}}}"#
    )
    .into_bytes()
}

/// Agent'ın ileride yapacağı adımın test içi karşılığı.
fn submit(
    m: &mut RestrictionMachine,
    bytes: &[u8],
    now: &TimeSample,
) -> Option<RestrictionTransition> {
    match parse(bytes) {
        Ok(req @ ControlRequest::Apply { .. }) => {
            Some(m.apply(&req.to_apply_request().unwrap(), now))
        }
        Ok(ControlRequest::Release { .. }) => Some(m.release(ExternalRelease::Admin)),
        // Geçersiz dosya: makineye hiçbir şey verilmez, durum değişmez.
        Err(_) => None,
    }
}

fn remaining_ms(m: &RestrictionMachine, now: &TimeSample) -> u64 {
    match m.snapshot(now).state {
        SnapshotState::Restricted { remaining_ms, .. } => remaining_ms,
        SnapshotState::Free => panic!("kısıtlama bekleniyordu"),
    }
}

fn deadline(m: &RestrictionMachine) -> u64 {
    match m.state() {
        RestrictionState::Restricted(r) => r.hard_deadline_wall_ms(),
        RestrictionState::Free => panic!("kısıtlama bekleniyordu"),
    }
}

#[test]
fn apply_file_restricts_for_the_validated_duration_and_expires() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let t = submit(&mut m, &file("apply", 1, r#","duration_secs":120"#), &at(0)).unwrap();
    assert_eq!(t.outcome, TransitionOutcome::Applied);
    assert_eq!(remaining_ms(&m, &at(0)), 120_000);
    assert_eq!(deadline(&m), T0 + 120_000);

    assert_eq!(m.tick(&at(119)).outcome, TransitionOutcome::Continued);
    assert_eq!(
        m.tick(&at(120)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    assert!(!m.is_restricted());
}

#[test]
fn default_duration_is_ten_minutes() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    submit(&mut m, &file("apply", 1, ""), &at(0)).unwrap();
    assert_eq!(remaining_ms(&m, &at(0)), 600_000);
}

#[test]
fn repeating_the_same_file_never_extends_the_restriction() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let bytes = file("apply", 5, r#","duration_secs":600"#);
    submit(&mut m, &bytes, &at(0)).unwrap();
    let first_deadline = deadline(&m);

    // Dosya yerinde kalır ve her döngüde yeniden okunur.
    for secs in (10..600).step_by(10) {
        assert_eq!(m.tick(&at(secs)).outcome, TransitionOutcome::Continued);
        let t = submit(&mut m, &bytes, &at(secs)).unwrap();
        assert_eq!(t.outcome, TransitionOutcome::AlreadyApplied, "{secs}");
        assert!(!t.persist && !t.state_changed);
        assert_eq!(deadline(&m), first_deadline);
        assert_eq!(remaining_ms(&m, &at(secs)), 600_000 - secs * 1000);
    }
    assert_eq!(
        m.tick(&at(600)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
}

#[test]
fn a_different_request_cannot_extend_or_replace_a_running_restriction() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    submit(&mut m, &file("apply", 1, r#","duration_secs":300"#), &at(0)).unwrap();
    let first_deadline = deadline(&m);

    // Yeni kimlik + en uzun süre: reddedilir, süren kısıtlama aynen kalır.
    let t = submit(
        &mut m,
        &file("apply", 2, r#","duration_secs":1800"#),
        &at(200),
    )
    .unwrap();
    assert_eq!(
        t.outcome,
        TransitionOutcome::ApplyRejected(RejectReason::AlreadyRestricted)
    );
    assert_eq!(deadline(&m), first_deadline);
    assert_eq!(remaining_ms(&m, &at(200)), 100_000);
    assert_eq!(
        m.tick(&at(300)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
}

#[test]
fn invalid_files_never_reach_the_machine() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let invalid: [Vec<u8>; 6] = [
        file("apply", 1, r#","duration_secs":1801"#),
        file("apply", 1, r#","duration_secs":0"#),
        file("apply", 1, r#","duration_secs":-5"#),
        file("apply", 1, r#","duration_secs":600,"duration_secs":1800"#),
        file("lock", 1, ""),
        b"{".to_vec(),
    ];
    for bytes in &invalid {
        assert!(submit(&mut m, bytes, &at(0)).is_none());
        assert!(!m.is_restricted());
    }

    // Ayrıştırıcı düzeyinde: geçersiz dosya istek üretmez, süre uzamaz. (Agent
    // ayrıca ADR-0016 §4 gereği geçersiz dosyada etkin kısıtlamayı kaldırır;
    // bkz. windows-agent/tests/restriction_runtime.rs.)
    submit(&mut m, &file("apply", 9, r#","duration_secs":300"#), &at(0)).unwrap();
    let d = deadline(&m);
    for bytes in &invalid {
        assert!(submit(&mut m, bytes, &at(100)).is_none());
        assert_eq!(deadline(&m), d);
        assert_eq!(remaining_ms(&m, &at(100)), 200_000);
    }
}

#[test]
fn release_file_ends_the_restriction_and_is_idempotent() {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    assert_eq!(
        submit(&mut m, &file("release", 1, ""), &at(0))
            .unwrap()
            .outcome,
        TransitionOutcome::NotRestricted
    );
    submit(&mut m, &file("apply", 2, ""), &at(0)).unwrap();
    let t = submit(&mut m, &file("release", 3, ""), &at(50)).unwrap();
    assert_eq!(
        t.outcome,
        TransitionOutcome::Released(ReleaseReason::AdminRelease)
    );
    assert!(!m.is_restricted());
    assert_eq!(
        submit(&mut m, &file("release", 3, ""), &at(60))
            .unwrap()
            .outcome,
        TransitionOutcome::NotRestricted
    );
}

#[test]
fn stale_apply_file_after_expiry_is_a_documented_e5_concern() {
    // Çekirdek, süresi dolmuş bir isteğin kimliğini hatırlamaz: aynı dosya
    // yerinde kalırsa aynı kimlikle yeniden uygulanır. Bu yüzden agent kalıcı
    // bir yüksek su işareti tutar (P1.E.5A, ADR-0016 §16.1); tekrar oynatma
    // koruması çekirdekte değil `restriction-store::PersistedMachine::submit`
    // içindedir. Test çekirdeğin bu sınırını sabitler.
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let bytes = file("apply", 4, r#","duration_secs":60"#);
    submit(&mut m, &bytes, &at(0)).unwrap();
    assert_eq!(
        m.tick(&at(60)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    let t = submit(&mut m, &bytes, &at(61)).unwrap();
    assert_eq!(t.outcome, TransitionOutcome::Applied);
}
