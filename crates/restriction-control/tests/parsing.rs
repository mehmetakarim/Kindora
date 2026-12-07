//! P1.E.4 — DEV denetim dosyasının saf ayrıştırma testleri (her platformda).

use restriction_control::{
    parse, ControlError, ControlRequest, CONTROL_FILE_NAME, MAX_CONTROL_FILE_BYTES,
};

fn doc(extra: &str) -> String {
    format!(
        r#"{{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":7{extra}}}"#
    )
}

fn err(text: &str) -> ControlError {
    parse(text.as_bytes()).expect_err(text)
}

#[test]
fn file_name_is_fixed() {
    assert_eq!(CONTROL_FILE_NAME, "kindora-dev-restriction.json");
}

#[test]
fn valid_apply_with_explicit_duration() {
    let r = parse(doc(r#","action":"apply","duration_secs":300"#).as_bytes()).unwrap();
    assert_eq!(
        r,
        ControlRequest::Apply {
            request_id: 7,
            duration_secs: 300
        }
    );
    assert_eq!(r.request_id(), 7);
    let apply = r.to_apply_request().unwrap();
    assert_eq!(apply.request_id, 7);
    assert_eq!(apply.duration_secs, Some(300));
    assert_eq!(apply.reason, restriction::RestrictionReason::DevFile);
}

#[test]
fn valid_release() {
    let r = parse(doc(r#","action":"release""#).as_bytes()).unwrap();
    assert_eq!(r, ControlRequest::Release { request_id: 7 });
    assert!(r.to_apply_request().is_none());
}

#[test]
fn apply_without_duration_uses_the_default_600() {
    let r = parse(doc(r#","action":"apply""#).as_bytes()).unwrap();
    assert_eq!(
        r,
        ControlRequest::Apply {
            request_id: 7,
            duration_secs: 600
        }
    );
}

#[test]
fn duration_limits() {
    for ok in [1u32, 600, 1799, 1800] {
        let r = parse(doc(&format!(r#","action":"apply","duration_secs":{ok}"#)).as_bytes());
        assert_eq!(
            r,
            Ok(ControlRequest::Apply {
                request_id: 7,
                duration_secs: ok
            }),
            "{ok}"
        );
    }
    for above in [
        "1801",
        "3600",
        "4294967296",
        "9223372036854775807",
        "18446744073709551615",
    ] {
        assert_eq!(
            err(&doc(&format!(
                r#","action":"apply","duration_secs":{above}"#
            ))),
            ControlError::DurationAboveMaximum,
            "{above}"
        );
    }
    for not_positive in ["0", "-1", "-600", "-9223372036854775808"] {
        assert_eq!(
            err(&doc(&format!(
                r#","action":"apply","duration_secs":{not_positive}"#
            ))),
            ControlError::DurationNotPositive,
            "{not_positive}"
        );
    }
}

#[test]
fn duration_overflow_and_non_integer_forms_are_rejected() {
    // u64'e de sığmayan sayı serde_json'da kayan noktaya düşer: tamsayı değil.
    for bad in [
        "600.0",
        "6e2",
        "1e400",
        "99999999999999999999999999",
        "-99999999999999999999999999",
        "0.5",
        r#""600""#,
        "true",
        "null",
        "[600]",
        r#"{"secs":600}"#,
    ] {
        let e = err(&doc(&format!(r#","action":"apply","duration_secs":{bad}"#)));
        assert!(
            matches!(
                e,
                ControlError::WrongType("duration_secs") | ControlError::InvalidJson
            ),
            "{bad}: {e:?}"
        );
    }
}

#[test]
fn release_must_not_carry_a_duration() {
    assert_eq!(
        err(&doc(r#","action":"release","duration_secs":600"#)),
        ControlError::DurationNotAllowedForRelease
    );
}

#[test]
fn unknown_or_invalid_version_is_rejected_before_other_fields() {
    for (v, expected) in [
        ("0", ControlError::UnsupportedVersion(0)),
        ("2", ControlError::UnsupportedVersion(2)),
        ("999", ControlError::UnsupportedVersion(999)),
        ("-1", ControlError::WrongType("version")),
        ("1.0", ControlError::WrongType("version")),
        (r#""1""#, ControlError::WrongType("version")),
        ("null", ControlError::WrongType("version")),
    ] {
        // İşlem de geçersiz: önce sürüm hatası bildirilmelidir.
        let text = format!(
            r#"{{"kind":"kindora-dev-restriction","dev_only":true,"version":{v},"request_id":7,"action":"explode"}}"#
        );
        assert_eq!(err(&text), expected, "{v}");
    }
}

#[test]
fn invalid_action_is_rejected() {
    for a in ["lock", "APPLY", "Apply", "", "apply ", "release\u{0}"] {
        let text = doc(&format!(
            r#","action":{}"#,
            serde_json::to_string(a).unwrap()
        ));
        assert!(
            matches!(err(&text), ControlError::UnknownAction(_)),
            "{a:?}"
        );
    }
    let long = "x".repeat(200);
    match err(&doc(&format!(r#","action":"{long}""#))) {
        ControlError::UnknownAction(a) => assert_eq!(a.len(), 32),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unknown_fields_are_rejected() {
    for field in [
        r#","note":"x""#,
        r#","password":"x""#,
        r#","secret":"x""#,
        r#","Action":"apply""#,
        r#","duration":600"#,
        r#","until":"2030-01-01""#,
    ] {
        let text = doc(&format!(r#","action":"apply"{field}"#));
        assert!(
            matches!(err(&text), ControlError::UnknownField(_)),
            "{field}"
        );
    }
}

#[test]
fn wrong_types_are_rejected() {
    let cases = [
        (
            r#"{"kind":1,"dev_only":true,"version":1,"request_id":7,"action":"apply"}"#,
            ControlError::WrongType("kind"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":"true","version":1,"request_id":7,"action":"apply"}"#,
            ControlError::WrongType("dev_only"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":1,"version":1,"request_id":7,"action":"apply"}"#,
            ControlError::WrongType("dev_only"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":"7","action":"apply"}"#,
            ControlError::WrongType("request_id"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":-7,"action":"apply"}"#,
            ControlError::WrongType("request_id"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":7.5,"action":"apply"}"#,
            ControlError::WrongType("request_id"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":7,"action":1}"#,
            ControlError::WrongType("action"),
        ),
        (
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":7,"action":null}"#,
            ControlError::WrongType("action"),
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(err(text), expected, "{text}");
    }
}

#[test]
fn marker_fields_must_match() {
    assert_eq!(
        err(
            r#"{"kind":"kindora-dev-policy","dev_only":true,"version":1,"request_id":7,"action":"apply"}"#
        ),
        ControlError::WrongKind
    );
    assert_eq!(
        err(
            r#"{"kind":"kindora-dev-restriction","dev_only":false,"version":1,"request_id":7,"action":"apply"}"#
        ),
        ControlError::NotDevOnly
    );
    assert_eq!(
        err(
            r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"request_id":0,"action":"apply"}"#
        ),
        ControlError::InvalidRequestId
    );
}

#[test]
fn missing_required_fields_are_rejected() {
    let full = [
        ("kind", r#""kind":"kindora-dev-restriction""#),
        ("dev_only", r#""dev_only":true"#),
        ("version", r#""version":1"#),
        ("request_id", r#""request_id":7"#),
        ("action", r#""action":"apply""#),
    ];
    for (missing, _) in full {
        let body: Vec<&str> = full
            .iter()
            .filter(|(name, _)| *name != missing)
            .map(|(_, text)| *text)
            .collect();
        let text = format!("{{{}}}", body.join(","));
        assert_eq!(err(&text), ControlError::MissingField(missing), "{text}");
    }
    assert_eq!(err("{}"), ControlError::MissingField("kind"));
}

#[test]
fn corrupt_json_is_rejected() {
    let good = doc(r#","action":"apply""#);
    let mut cases: Vec<String> = vec![
        "{".into(),
        "}".into(),
        "[]".into(),
        "null".into(),
        "1".into(),
        r#""apply""#.into(),
        format!("[{good}]"),
        format!("{good}{good}"),
        format!("{good} x"),
        format!("{good},"),
        good.replace(':', "="),
        good.replace('"', "'"),
        format!("// yorum\n{good}"),
        good.trim_end_matches('}').to_string(),
        format!("{},}}", good.trim_end_matches('}')),
    ];
    // Her uzunlukta kesilmiş dosya (yarım yazılmış dosya).
    for cut in 1..good.len() {
        cases.push(good[..cut].to_string());
    }
    for text in &cases {
        assert_eq!(
            parse(text.as_bytes()),
            Err(ControlError::InvalidJson),
            "{text}"
        );
    }
}

#[test]
fn empty_and_non_utf8_input_is_rejected() {
    assert_eq!(parse(b""), Err(ControlError::Empty));
    assert_eq!(parse(b"  \r\n\t "), Err(ControlError::Empty));
    assert_eq!(parse(b"\xEF\xBB\xBF"), Err(ControlError::Empty));
    assert_eq!(parse(b"\xFF\xFE{\x00}\x00"), Err(ControlError::InvalidUtf8));
    let mut bytes = doc(r#","action":"apply""#).into_bytes();
    bytes.push(0xC3);
    assert_eq!(parse(&bytes), Err(ControlError::InvalidUtf8));
}

#[test]
fn utf8_bom_and_surrounding_whitespace_are_accepted() {
    let good = doc(r#","action":"release""#);
    let mut with_bom = b"\xEF\xBB\xBF".to_vec();
    with_bom.extend_from_slice(format!("\r\n  {good}\r\n").as_bytes());
    assert_eq!(
        parse(&with_bom),
        Ok(ControlRequest::Release { request_id: 7 })
    );
}

#[test]
fn large_file_is_rejected_without_being_parsed() {
    let good = doc(r#","action":"apply""#);
    // Sınırda: boşlukla doldurulmuş geçerli belge kabul edilir.
    let at_limit = format!("{good}{}", " ".repeat(MAX_CONTROL_FILE_BYTES - good.len()));
    assert_eq!(at_limit.len(), MAX_CONTROL_FILE_BYTES);
    assert!(parse(at_limit.as_bytes()).is_ok());
    // Bir bayt fazlası: içerik geçerli olsa da reddedilir.
    let over = format!("{at_limit} ");
    assert_eq!(
        parse(over.as_bytes()),
        Err(ControlError::TooLarge {
            bytes: MAX_CONTROL_FILE_BYTES + 1
        })
    );
    let huge = vec![b'['; 8 * 1024 * 1024];
    assert_eq!(
        parse(&huge),
        Err(ControlError::TooLarge { bytes: huge.len() })
    );
    // Sınırın altında derin iç içe yapı: yığın taşması olmadan reddedilir.
    let nested = format!("{}{}", "[".repeat(500), "]".repeat(500));
    assert_eq!(parse(nested.as_bytes()), Err(ControlError::InvalidJson));
    let nested_value = doc(&format!(
        r#","action":"apply","duration_secs":{}{}"#,
        "[".repeat(400),
        "]".repeat(400)
    ));
    assert!(parse(nested_value.as_bytes()).is_err());
}

#[test]
fn duplicate_keys_are_rejected_wherever_they_appear() {
    // Son değer kazansaydı 1800, ilk değer kazansaydı 60 olurdu: ikisi de değil.
    let cases = [
        (
            doc(r#","action":"apply","duration_secs":60,"duration_secs":1800"#),
            "duration_secs",
        ),
        (doc(r#","action":"release","action":"apply""#), "action"),
        (doc(r#","action":"apply","request_id":8"#), "request_id"),
        (doc(r#","action":"apply","version":1"#), "version"),
        (doc(r#","action":"apply","dev_only":true"#), "dev_only"),
        (
            doc(r#","action":"apply","kind":"kindora-dev-restriction""#),
            "kind",
        ),
        // Kaçışla yazılmış aynı anahtar da yinelenmedir.
        (doc(r#","action":"release","action":"apply""#), "action"),
    ];
    for (text, key) in cases {
        assert_eq!(
            err(&text),
            ControlError::DuplicateKey(key.to_string()),
            "{text}"
        );
    }
}

#[test]
fn every_error_has_a_stable_machine_readable_code() {
    let all = [
        ControlError::TooLarge { bytes: 2000 },
        ControlError::Empty,
        ControlError::InvalidUtf8,
        ControlError::InvalidJson,
        ControlError::DuplicateKey("a".into()),
        ControlError::UnknownField("a".into()),
        ControlError::MissingField("kind"),
        ControlError::WrongType("kind"),
        ControlError::WrongKind,
        ControlError::NotDevOnly,
        ControlError::UnsupportedVersion(2),
        ControlError::UnknownAction("x".into()),
        ControlError::InvalidRequestId,
        ControlError::DurationNotPositive,
        ControlError::DurationAboveMaximum,
        ControlError::DurationNotAllowedForRelease,
    ];
    let mut codes: Vec<&str> = all.iter().map(|e| e.code()).collect();
    for (e, code) in all.iter().zip(&codes) {
        assert!(code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        assert!(e.to_string().starts_with(code));
    }
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), all.len(), "kodlar benzersiz olmalı");
}
