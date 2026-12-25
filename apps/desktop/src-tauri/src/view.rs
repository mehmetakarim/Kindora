//! Ön yüze gönderilen agent durumu ve köprü olaylarından türetilmesi.
//!
//! Tek doğruluk kaynağı helper köprüsünden gelen gerçek olaylardır; bağlantı
//! yokken agent bilgisi ve kullanım süresi **gösterilmez** (`agent: None`,
//! `screen_time: None`), yalnız son başarılı iletişim zamanı korunur. Masaüstü
//! kullanım süresini kendisi hesaplamaz; agent'ın hesapladığını gösterir.

use ipc_protocol::bridge::{AgentSnapshot, BridgeEvent, LinkState};
use ipc_protocol::{
    is_restriction_code, HealthCheckResult, RestrictionState, RestrictionStatus, RunMode,
    ScreenTimeStatus, RESTRICTION_SNAPSHOT_VERSION,
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperState {
    /// Helper başlatılıyor / ilk olay bekleniyor.
    Starting,
    Running,
    /// `kindora-helper.exe` masaüstü uygulamasının yanında yok.
    Missing,
    /// Helper beklenmedik biçimde kapandı; yeniden başlatılacak.
    Exited,
    /// Uygulama kapanıyor.
    Stopping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentInfo {
    pub version: String,
    pub run_mode: RunMode,
    pub uptime_secs: u64,
    pub connected_clients: u32,
    pub healthy: bool,
    pub checks: Vec<HealthCheckResult>,
    pub round_trip_ms: u64,
}

impl From<AgentSnapshot> for AgentInfo {
    fn from(s: AgentSnapshot) -> Self {
        AgentInfo {
            version: s.agent_version,
            run_mode: s.run_mode,
            uptime_secs: s.uptime_secs,
            connected_clients: s.connected_clients,
            healthy: s.healthy,
            checks: s.checks,
            round_trip_ms: s.round_trip_ms,
        }
    }
}

/// Ön yüze verilen kısıtlama durumu (P1.E.7). Agent'ın `GET_RESTRICTION`
/// yanıtının **doğrulanmış** ve küçültülmüş hâlidir: istek numarası, dönem
/// etiketi ve son tarih ön yüze taşınmaz. Masaüstü bu durumu yalnız gösterir;
/// değiştiren bir komut yoktur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestrictionView {
    pub state: RestrictionState,
    /// Tanılama kodu (ör. `not_enabled`, `engine_not_ready`, `invalid_code`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Yalnız `RESTRICTED`: `computed_at_ms` anında agent'ın bildirdiği kalan süre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<u64>,
    /// Durumun hesaplandığı an (Unix ms).
    pub computed_at_ms: u64,
}

impl RestrictionView {
    fn unavailable(detail: &str, at_ms: u64) -> Self {
        RestrictionView {
            state: RestrictionState::Unavailable,
            detail: Some(detail.into()),
            remaining_ms: None,
            computed_at_ms: at_ms,
        }
    }

    /// Köprüden gelen durumu doğrular. Tutarsız yanıt **gösterilmez**:
    /// `UNAVAILABLE` olur ("kısıtlama yok" anlamına gelmez). Alanı hiç
    /// göndermeyen eski helper `UNSUPPORTED` sayılır.
    pub fn from_bridge(status: Option<RestrictionStatus>, received_at_ms: u64) -> Self {
        let Some(s) = status else {
            return RestrictionView {
                state: RestrictionState::Unsupported,
                detail: Some("helper_without_restriction".into()),
                remaining_ms: None,
                computed_at_ms: received_at_ms,
            };
        };
        let problem = if s.state == RestrictionState::Unsupported {
            // Yalnız helper üretir; `validate` agent yanıtı içindir.
            if s.snapshot_version != RESTRICTION_SNAPSHOT_VERSION {
                Some("unsupported_snapshot_version")
            } else if s.active.is_some() {
                Some("inconsistent_active")
            } else if s.detail.as_deref().is_some_and(|d| !is_restriction_code(d)) {
                Some("invalid_code")
            } else {
                None
            }
        } else {
            s.validate().err()
        };
        if let Some(code) = problem {
            return RestrictionView::unavailable(code, received_at_ms);
        }
        RestrictionView {
            state: s.state,
            detail: s.detail,
            remaining_ms: s.active.map(|a| a.remaining_ms),
            computed_at_ms: s.computed_at_ms,
        }
    }
}

/// Politika değerlendirmesini (P1.F) doğrular. Tutarsızsa değerlendirme
/// durumdan **çıkarılır** ve hata kodu döner; kullanım süresi gösterilmeye
/// devam eder, doğrulanamayan sonuç gösterilmez. Değerlendirme göndermeyen
/// eski agent hata değildir.
fn check_evaluation(st: &mut ScreenTimeStatus) -> Option<String> {
    let e = st.evaluation.as_ref()?;
    let problem = e.validate().err().or({
        if e.limit_secs != st.daily_limit_secs
            || e.remaining_secs != st.remaining_secs
            || e.used_secs != st.today.active_secs
        {
            Some("evaluation_mismatch")
        } else {
            None
        }
    })?;
    st.evaluation = None;
    Some(problem.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentView {
    pub helper: HelperState,
    pub helper_restarts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub helper_detail: Option<String>,
    pub link: LinkState,
    pub attempt: u32,
    pub retry_in_ms: Option<u64>,
    pub link_reason: Option<String>,
    pub agent: Option<AgentInfo>,
    /// Agent'ın hesapladığı kullanım süresi (P1.C). Bağlantı yokken `None`.
    pub screen_time: Option<ScreenTimeStatus>,
    /// Agent'ın kısıtlama durumu (P1.E.7). Bağlantı yokken `None`: son bilinen
    /// durum gösterilmeye devam etmez.
    pub restriction: Option<RestrictionView>,
    /// Agent'ın politika değerlendirmesi tutarsızsa hata kodu (P1.F). Bu durumda
    /// `screen_time.evaluation` taşınmaz: doğrulanamayan sonuç gösterilmez.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_problem: Option<String>,
    pub last_success_ms: Option<u64>,
    pub closing: bool,
    pub updated_ms: u64,
}

impl AgentView {
    pub fn new(now_ms: u64) -> Self {
        AgentView {
            helper: HelperState::Starting,
            helper_restarts: 0,
            helper_detail: None,
            link: LinkState::Connecting,
            attempt: 0,
            retry_in_ms: None,
            link_reason: None,
            agent: None,
            screen_time: None,
            restriction: None,
            policy_problem: None,
            last_success_ms: None,
            closing: false,
            updated_ms: now_ms,
        }
    }

    fn lose_link(&mut self, state: LinkState, reason: Option<String>) {
        self.link = state;
        self.agent = None;
        self.screen_time = None;
        self.restriction = None;
        self.policy_problem = None;
        self.retry_in_ms = None;
        self.link_reason = reason;
    }

    /// Bir köprü olayını uygular. Ön yüze bildirim gerekiyorsa `true`.
    pub fn apply(&mut self, event: BridgeEvent, now_ms: u64) -> bool {
        match event {
            BridgeEvent::Hello { .. } => {
                self.helper = HelperState::Running;
                self.helper_detail = None;
            }
            BridgeEvent::Link {
                state,
                attempt,
                retry_in_ms,
                reason,
            } => {
                // Bağlantı yokken her yeniden deneme "connecting" yayınlar; ekranın
                // her denemede gidip gelmemesi için kopuk durum korunur.
                if state == LinkState::Connecting
                    && matches!(self.link, LinkState::Disconnected | LinkState::Unauthorized)
                {
                    return false;
                }
                if state != LinkState::Connected {
                    self.agent = None;
                    self.screen_time = None;
                    self.restriction = None;
                    self.policy_problem = None;
                }
                self.link = state;
                self.attempt = attempt;
                self.retry_in_ms = retry_in_ms;
                self.link_reason = reason;
            }
            BridgeEvent::Snapshot(mut s) => {
                self.link = LinkState::Connected;
                self.attempt = 0;
                self.retry_in_ms = None;
                self.link_reason = None;
                self.last_success_ms = Some(s.received_at_ms);
                self.screen_time = s.screen_time.take().map(|b| *b);
                self.policy_problem = self.screen_time.as_mut().and_then(check_evaluation);
                self.restriction = Some(RestrictionView::from_bridge(
                    s.restriction.take(),
                    s.received_at_ms,
                ));
                self.agent = Some(s.into());
            }
            // Masaüstü yalnız izinli istek gönderir; ret yalnız kayda geçer.
            BridgeEvent::RequestRejected { .. } => return false,
        }
        self.updated_ms = now_ms;
        true
    }

    pub fn helper_spawned(&mut self, now_ms: u64) {
        self.helper = HelperState::Starting;
        self.helper_detail = None;
        self.updated_ms = now_ms;
    }

    pub fn helper_exited(&mut self, detail: String, now_ms: u64) {
        self.helper = HelperState::Exited;
        self.helper_restarts = self.helper_restarts.saturating_add(1);
        self.helper_detail = Some(detail);
        self.lose_link(
            LinkState::Disconnected,
            Some("helper process exited".into()),
        );
        self.updated_ms = now_ms;
    }

    pub fn helper_missing(&mut self, detail: String, now_ms: u64) {
        self.helper = HelperState::Missing;
        self.helper_detail = Some(detail);
        self.lose_link(LinkState::Disconnected, Some("helper not found".into()));
        self.updated_ms = now_ms;
    }

    pub fn set_closing(&mut self, now_ms: u64) {
        self.closing = true;
        self.helper = HelperState::Stopping;
        self.updated_ms = now_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(at: u64) -> BridgeEvent {
        BridgeEvent::Snapshot(AgentSnapshot {
            agent_version: "0.1.0".into(),
            run_mode: RunMode::Service,
            uptime_secs: 5,
            connected_clients: 1,
            healthy: true,
            checks: vec![],
            received_at_ms: at,
            round_trip_ms: 3,
            screen_time: None,
            restriction: None,
        })
    }

    fn link(state: LinkState, attempt: u32, retry: Option<u64>) -> BridgeEvent {
        BridgeEvent::Link {
            state,
            attempt,
            retry_in_ms: retry,
            reason: Some("x".into()),
        }
    }

    #[test]
    fn starts_without_agent_data() {
        let v = AgentView::new(1);
        assert_eq!(v.link, LinkState::Connecting);
        assert!(v.agent.is_none());
        assert!(v.last_success_ms.is_none());
    }

    #[test]
    fn snapshot_connects_and_disconnect_clears_agent_but_keeps_last_success() {
        let mut v = AgentView::new(0);
        v.apply(
            BridgeEvent::Hello {
                bridge_version: 1,
                helper_version: "0.1.0".into(),
                pid: 7,
            },
            1,
        );
        assert_eq!(v.helper, HelperState::Running);
        v.apply(snapshot(100), 2);
        assert_eq!(v.link, LinkState::Connected);
        assert_eq!(v.agent.as_ref().unwrap().run_mode, RunMode::Service);
        assert_eq!(v.last_success_ms, Some(100));

        v.apply(link(LinkState::Disconnected, 1, Some(250)), 3);
        assert_eq!(v.link, LinkState::Disconnected);
        assert!(
            v.agent.is_none(),
            "bağlantı yokken agent verisi gösterilmez"
        );
        assert_eq!(v.last_success_ms, Some(100));
        assert_eq!(v.retry_in_ms, Some(250));

        assert!(
            !v.apply(link(LinkState::Connecting, 1, None), 4),
            "kopukken yeniden deneme ekranı değiştirmez"
        );
        assert_eq!(v.link, LinkState::Disconnected);
        assert_eq!(v.retry_in_ms, Some(250));
        v.apply(snapshot(200), 5);
        assert_eq!(v.attempt, 0);
        assert_eq!(v.last_success_ms, Some(200));
    }

    #[test]
    fn unauthorized_is_reported_without_agent_data() {
        let mut v = AgentView::new(0);
        v.apply(snapshot(1), 1);
        v.apply(link(LinkState::Unauthorized, 1, Some(30_000)), 2);
        assert_eq!(v.link, LinkState::Unauthorized);
        assert!(v.agent.is_none());
    }

    #[test]
    fn helper_exit_and_missing_drop_the_link() {
        let mut v = AgentView::new(0);
        v.apply(snapshot(1), 1);
        v.helper_exited("exit code 1".into(), 2);
        assert_eq!(v.helper, HelperState::Exited);
        assert_eq!(v.helper_restarts, 1);
        assert_eq!(v.link, LinkState::Disconnected);
        assert!(v.agent.is_none());
        v.helper_spawned(3);
        assert_eq!(v.helper, HelperState::Starting);
        v.helper_missing("C:\\x\\kindora-helper.exe".into(), 4);
        assert_eq!(v.helper, HelperState::Missing);
        assert_eq!(v.link, LinkState::Disconnected);
    }

    #[test]
    fn rejected_request_does_not_change_view() {
        let mut v = AgentView::new(0);
        let before = v.clone();
        assert!(!v.apply(BridgeEvent::RequestRejected { reason: "x".into() }, 9));
        assert_eq!(v, before);
    }

    fn sample_status() -> ScreenTimeStatus {
        use ipc_protocol::*;
        ScreenTimeStatus {
            day: "2026-10-29".into(),
            state: UsageState::Active,
            today: DayUsage {
                active_secs: 600,
                ..Default::default()
            },
            daily_limit_secs: 7200,
            remaining_secs: 6600,
            limit_reached: false,
            break_phase: BreakPhase::Normal,
            next_break_in_secs: Some(1200),
            break_remaining_secs: None,
            notices: vec![],
            policy: PolicyInfo {
                version: 0,
                source: PolicySource::BuiltinDefault,
                status: PolicyStatus::Ok,
                daily_limit_secs: 7200,
                break_interval_secs: 1800,
                break_duration_secs: 300,
                first_warning_secs: 300,
                final_warning_secs: 60,
                idle_threshold_secs: 300,
            },
            measurement: MeasurementInfo {
                source: MeasurementSource::SessionHelper,
                last_report_age_ms: Some(100),
                unknown_reason: None,
                reporter: None,
                competing_reports: 0,
            },
            storage: StorageInfo {
                persistent: true,
                schema_version: 1,
                recovered: false,
            },
            clock_adjusted_today: false,
            computed_at_ms: 5,
            evaluation: None,
        }
    }

    fn sample_evaluation() -> ipc_protocol::PolicyEvaluation {
        use ipc_protocol::*;
        PolicyEvaluation {
            version: POLICY_EVALUATION_VERSION,
            verdict: PolicyVerdict::Allowed,
            usage_allowed: true,
            enforcement: PolicyEnforcement::DisplayOnly,
            day_kind: DayKind::Weekday,
            weekday: 5,
            local_minute: 17 * 60,
            limit_secs: 7200,
            used_secs: 600,
            remaining_secs: 6600,
            allowed_windows: Some(vec![[960, 1200]]),
            window_ends_in_secs: Some(10_800),
            next_window_in_secs: None,
            next_window_start_min: None,
            usable_now_secs: 1200,
            degraded: vec![],
        }
    }

    fn with_screen_time(at: u64, st: ScreenTimeStatus) -> BridgeEvent {
        let BridgeEvent::Snapshot(mut snap) = snapshot(at) else {
            unreachable!()
        };
        snap.screen_time = Some(Box::new(st));
        BridgeEvent::Snapshot(snap)
    }

    #[test]
    fn a_valid_policy_evaluation_is_passed_through_unchanged() {
        let mut st = sample_status();
        st.evaluation = Some(sample_evaluation());
        let mut v = AgentView::new(0);
        v.apply(with_screen_time(10, st.clone()), 1);
        assert_eq!(v.policy_problem, None);
        assert_eq!(v.screen_time, Some(st));
        // Değerlendirme göndermeyen eski agent hata değildir.
        v.apply(with_screen_time(11, sample_status()), 2);
        assert_eq!(v.policy_problem, None);
        assert_eq!(v.screen_time.unwrap().evaluation, None);
    }

    #[test]
    fn an_inconsistent_policy_evaluation_is_withheld_and_reported() {
        use ipc_protocol::PolicyVerdict;
        type Break = fn(&mut ScreenTimeStatus);
        let cases: [(&str, Break); 8] = [
            ("evaluation_version", |s| {
                s.evaluation.as_mut().unwrap().version = 2
            }),
            ("evaluation_allowed_mismatch", |s| {
                s.evaluation.as_mut().unwrap().verdict = PolicyVerdict::DailyLimitReached
            }),
            ("evaluation_weekday", |s| {
                s.evaluation.as_mut().unwrap().weekday = 0
            }),
            ("evaluation_minute", |s| {
                s.evaluation.as_mut().unwrap().local_minute = 1440
            }),
            ("evaluation_windows", |s| {
                s.evaluation.as_mut().unwrap().allowed_windows = Some(vec![[600, 500]])
            }),
            ("evaluation_usable", |s| {
                s.evaluation.as_mut().unwrap().usable_now_secs = 0
            }),
            ("evaluation_degraded", |s| {
                s.evaluation.as_mut().unwrap().degraded = vec!["<script>".into()]
            }),
            // Değerlendirme kendi içinde tutarlı ama durumun geri kalanıyla çelişiyor.
            ("evaluation_mismatch", |s| s.remaining_secs = 6000),
        ];
        for (code, break_it) in cases {
            let mut st = sample_status();
            st.evaluation = Some(sample_evaluation());
            break_it(&mut st);
            let mut v = AgentView::new(0);
            v.apply(with_screen_time(10, st), 1);
            assert_eq!(v.policy_problem.as_deref(), Some(code));
            let shown = v.screen_time.clone().expect("usage is still shown");
            assert_eq!(shown.evaluation, None, "{code}");
            assert_eq!(shown.today.active_secs, 600);
            let json = serde_json::to_value(&v).unwrap();
            assert_eq!(json["policy_problem"], code);
            assert!(json["screen_time"].get("evaluation").is_none());
            // Bağlantı kopunca hata da kalkar; yeni geçerli yanıtla düzelir.
            v.apply(link(LinkState::Disconnected, 1, Some(1000)), 2);
            assert_eq!(v.policy_problem, None);
            let mut ok = sample_status();
            ok.evaluation = Some(sample_evaluation());
            v.apply(with_screen_time(20, ok), 3);
            assert_eq!(v.policy_problem, None);
            assert!(v.screen_time.unwrap().evaluation.is_some());
        }
    }

    #[test]
    fn screen_time_is_shown_only_while_connected() {
        let st = sample_status();
        let mut v = AgentView::new(0);
        let BridgeEvent::Snapshot(mut snap) = snapshot(10) else {
            unreachable!()
        };
        snap.screen_time = Some(Box::new(st.clone()));
        v.apply(BridgeEvent::Snapshot(snap), 1);
        assert_eq!(v.screen_time.as_ref(), Some(&st));
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["screen_time"]["state"], "ACTIVE");
        assert_eq!(json["screen_time"]["today"]["active_secs"], 600);

        v.apply(link(LinkState::Disconnected, 1, Some(250)), 2);
        assert!(
            v.screen_time.is_none(),
            "agent yokken ölçüm varmış gibi gösterilmez"
        );
        v.helper_exited("x".into(), 3);
        assert!(v.screen_time.is_none());
    }

    fn restriction(state: RestrictionState, remaining_ms: Option<u64>) -> RestrictionStatus {
        use ipc_protocol::ActiveRestriction;
        RestrictionStatus {
            snapshot_version: RESTRICTION_SNAPSHOT_VERSION,
            state,
            detail: None,
            active: remaining_ms.map(|remaining_ms| ActiveRestriction {
                reason: "dev_file".into(),
                request_id: 41,
                remaining_ms,
                hard_deadline_ms: 9_000_000,
            }),
            last_release_reason: None,
            agent_epoch: Some("0a1b2c3d".into()),
            computed_at_ms: 90,
        }
    }

    fn with_restriction(at: u64, r: Option<RestrictionStatus>) -> BridgeEvent {
        let BridgeEvent::Snapshot(mut snap) = snapshot(at) else {
            unreachable!()
        };
        snap.restriction = r;
        BridgeEvent::Snapshot(snap)
    }

    #[test]
    fn restriction_follows_the_agent_through_every_state() {
        let mut v = AgentView::new(0);
        assert!(v.restriction.is_none(), "bağlantıdan önce durum yok");
        for state in [
            RestrictionState::Disabled,
            RestrictionState::Free,
            RestrictionState::Unavailable,
            RestrictionState::Unsupported,
        ] {
            v.apply(with_restriction(100, Some(restriction(state, None))), 1);
            let r = v.restriction.as_ref().unwrap();
            assert_eq!(r.state, state);
            assert_eq!(r.remaining_ms, None);
            assert_eq!(r.computed_at_ms, 90);
        }
        v.apply(
            with_restriction(
                100,
                Some(restriction(RestrictionState::Restricted, Some(155_000))),
            ),
            2,
        );
        let r = v.restriction.clone().unwrap();
        assert_eq!(r.state, RestrictionState::Restricted);
        assert_eq!(r.remaining_ms, Some(155_000));
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["restriction"]["state"], "RESTRICTED");
        assert_eq!(json["restriction"]["remaining_ms"], 155_000);
        let text = json["restriction"].to_string();
        for hidden in ["request_id", "agent_epoch", "hard_deadline", "0a1b2c3d"] {
            assert!(!text.contains(hidden), "{hidden} ön yüze taşınmaz: {text}");
        }
        v.apply(
            with_restriction(200, Some(restriction(RestrictionState::Free, None))),
            3,
        );
        assert_eq!(v.restriction.unwrap().state, RestrictionState::Free);
    }

    #[test]
    fn inconsistent_restriction_is_shown_as_unavailable_never_as_free() {
        let mut bad_version = restriction(RestrictionState::Free, None);
        bad_version.snapshot_version = 99;
        let mut bad_code = restriction(RestrictionState::Disabled, None);
        bad_code.detail = Some("C:\\secret path".into());
        let mut too_long = restriction(RestrictionState::Restricted, Some(1));
        too_long.active.as_mut().unwrap().remaining_ms =
            ipc_protocol::MAX_RESTRICTION_REMAINING_MS + 1;
        let mut unsupported_active = restriction(RestrictionState::Unsupported, Some(5_000));
        unsupported_active.detail = None;
        let cases = [
            (bad_version, "unsupported_snapshot_version"),
            (bad_code, "invalid_code"),
            (
                restriction(RestrictionState::Restricted, None),
                "inconsistent_active",
            ),
            (
                restriction(RestrictionState::Free, Some(5_000)),
                "inconsistent_active",
            ),
            (
                restriction(RestrictionState::Restricted, Some(0)),
                "remaining_out_of_range",
            ),
            (too_long, "remaining_out_of_range"),
            (unsupported_active, "inconsistent_active"),
        ];
        for (status, code) in cases {
            let mut v = AgentView::new(0);
            v.apply(with_restriction(700, Some(status)), 1);
            let r = v.restriction.unwrap();
            assert_eq!(r.state, RestrictionState::Unavailable, "{code}");
            assert_eq!(r.detail.as_deref(), Some(code));
            assert_eq!(r.remaining_ms, None);
            assert_eq!(r.computed_at_ms, 700, "masaüstünün aldığı an");
        }
    }

    #[test]
    fn old_helper_without_the_field_is_unsupported() {
        let mut v = AgentView::new(0);
        v.apply(with_restriction(300, None), 1);
        let r = v.restriction.unwrap();
        assert_eq!(r.state, RestrictionState::Unsupported);
        assert_eq!(r.detail.as_deref(), Some("helper_without_restriction"));
    }

    #[test]
    fn restriction_is_dropped_with_the_link_and_returns_after_reconnect() {
        let restricted = || {
            with_restriction(
                100,
                Some(restriction(RestrictionState::Restricted, Some(60_000))),
            )
        };
        let mut v = AgentView::new(0);
        v.apply(restricted(), 1);
        v.apply(link(LinkState::Disconnected, 1, Some(250)), 2);
        assert!(
            v.restriction.is_none(),
            "bağlantı yokken son bilinen kısıtlama gösterilmez"
        );
        assert!(serde_json::to_value(&v).unwrap()["restriction"].is_null());
        v.apply(restricted(), 3);
        assert!(v.restriction.is_some());
        v.apply(link(LinkState::Unauthorized, 1, Some(30_000)), 4);
        assert!(v.restriction.is_none());
        v.apply(restricted(), 5);
        v.helper_exited("exit code 1".into(), 6);
        assert!(v.restriction.is_none());
        v.apply(restricted(), 7);
        v.helper_missing("x".into(), 8);
        assert!(v.restriction.is_none());
    }

    #[test]
    fn serializes_for_the_frontend() {
        let mut v = AgentView::new(0);
        v.apply(snapshot(10), 1);
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["link"], "connected");
        assert_eq!(json["helper"], "starting");
        assert_eq!(json["agent"]["run_mode"], "SERVICE");
        assert_eq!(json["last_success_ms"], 10);
    }
}
