use super::*;
use serde_json::json;

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn report_payload() -> Value {
    json!({
        "title": "Kaydet düğmesi çalışmıyor",
        "description": "Ayarlar'da Kaydet'e basınca bir şey olmuyor.",
        "steps": "1. Ayarlar'ı açın\n2. Kaydet'e basın",
        "severity": "high",
        "reporter": "ada@example.com",
        "includeLogs": false,
        "language": "tr",
        "context": { "route": "/settings/about", "sessionId": "", "workingDir": "D:\\Projects\\x" },
        "attachments": [{ "name": "ekran.png", "type": "image/png", "data": "iVBORw==" }],
    })
}

#[test]
fn addresses_are_one_address_each() {
    assert!(is_address("ada.lovelace@example.com"));
    assert!(is_address("a+b@x.y"));
    assert!(!is_address("ada@localhost"));
    assert!(!is_address("ada"));
    assert!(!is_address("ada@@x.y"));
    assert!(!is_address("Ada <ada@x.y>"));
    assert!(!is_address("ada@x.y\r\nRCPT TO:<evil@x.y>"));
    assert!(!is_address("ada@x..y"));
    assert!(!is_address(""));
}

#[test]
fn recipients_are_split_deduplicated_and_limited() {
    assert_eq!(
        parse_recipients(" a@x.y; b@x.y,A@x.y  c@x.y ").unwrap(),
        vec!["a@x.y", "b@x.y", "c@x.y"]
    );
    assert_eq!(parse_recipients("").unwrap(), Vec::<String>::new());
    assert!(parse_recipients("a@x.y, nope")
        .unwrap_err()
        .contains("nope"));
    assert!(parse_recipients("a@x.y b@x.y c@x.y d@x.y e@x.y f@x.y").is_err());
}

#[test]
fn no_recipient_means_not_configured_and_the_server_has_a_default() {
    let error = config(&object(json!({}))).unwrap_err();
    assert_eq!(error.reason, Reason::NotConfigured);
    let error = config(&object(json!({ "bugReportTo": "  " }))).unwrap_err();
    assert_eq!(error.reason, Reason::NotConfigured);

    let config = config(&object(json!({ "bugReportTo": "dev@example.com" }))).unwrap();
    assert_eq!(config.to, vec!["dev@example.com"]);
    assert_eq!(config.server.host, DEFAULT_HOST);
    assert_eq!(config.server.port, DEFAULT_PORT);
}

#[test]
fn a_server_and_port_of_the_settings_are_used_and_checked() {
    let settings = object(json!({
        "bugReportTo": "dev@example.com",
        "bugReportSmtpHost": "relay.example.com",
        "bugReportSmtpPort": 587,
    }));
    let found = config(&settings).unwrap();
    assert_eq!(found.server.host, "relay.example.com");
    assert_eq!(found.server.port, 587);

    let bad_port =
        object(json!({ "bugReportTo": "dev@example.com", "bugReportSmtpPort": 70000 }));
    assert_eq!(
        config(&bad_port).unwrap_err().reason,
        Reason::InvalidSetting
    );
    let bad_host =
        object(json!({ "bugReportTo": "dev@example.com", "bugReportSmtpHost": "a b" }));
    assert_eq!(
        config(&bad_host).unwrap_err().reason,
        Reason::InvalidSetting
    );
    let bad_to = object(json!({ "bugReportTo": "not an address" }));
    assert_eq!(config(&bad_to).unwrap_err().reason, Reason::InvalidSetting);
}

#[test]
fn the_form_is_read_and_checked() {
    let report = parse_report(&object(report_payload())).unwrap();
    assert_eq!(report.title, "Kaydet düğmesi çalışmıyor");
    assert_eq!(report.severity, Severity::High);
    assert_eq!(report.language, Language::Turkish);
    assert!(!report.include_logs);
    assert_eq!(report.route.as_deref(), Some("/settings/about"));
    // An empty context field is no field.
    assert_eq!(report.session_id, None);
    assert_eq!(report.attachments[0].bytes, b"\x89PNG");

    for (key, value) in [
        ("title", json!("")),
        ("title", json!("x".repeat(201))),
        ("description", json!("  ")),
        ("reporter", json!("ada")),
        (
            "attachments",
            json!([{ "name": "x", "data": "not base64!" }]),
        ),
    ] {
        let mut payload = report_payload();
        payload[key] = value;
        let error = parse_report(&object(payload)).unwrap_err();
        assert_eq!(error.reason, Reason::Invalid, "{key}");
    }

    let mut too_many = report_payload();
    too_many["attachments"] = json!(vec![json!({ "name": "x", "data": "" }); 6]);
    assert_eq!(
        parse_report(&object(too_many)).unwrap_err().reason,
        Reason::Invalid
    );

    use base64::Engine as _;
    let big = base64::engine::general_purpose::STANDARD.encode(vec![0u8; MAX_ATTACHMENT_BYTES + 1]);
    let mut too_large = report_payload();
    too_large["attachments"] = json!([{ "name": "big.bin", "data": big }]);
    assert_eq!(
        parse_report(&object(too_large)).unwrap_err().reason,
        Reason::TooLarge
    );
}

#[test]
fn the_text_names_everything_in_the_language_of_the_window() {
    let report = parse_report(&object(report_payload())).unwrap();
    let environment = Environment {
        version: "0.52.0".into(),
        os: "Windows 11 Pro (10.0.26300)".into(),
        client: Some("WebView2 142".into()),
        sent_at: "2026-11-26T10:00:00.000Z".into(),
    };
    let text = body(&report, &environment, &report.attachments);
    for expected in [
        "Kaydet düğmesi çalışmıyor\n\n",
        "Önem: Yüksek\n",
        "Bildiren: ada@example.com\n",
        "Ne oldu?\nAyarlar'da Kaydet'e basınca bir şey olmuyor.\n",
        "Nasıl tekrarlanır?\n1. Ayarlar'ı açın\n2. Kaydet'e basın\n",
        "Sürüm: 0.52.0\n",
        "İşletim sistemi: Windows 11 Pro (10.0.26300)\n",
        "Web görünümü: WebView2 142\n",
        "Sayfa: /settings/about\n",
        "Klasör: D:\\Projects\\x\n",
        "Ekler: ekran.png\n",
        "Loglar eklenmedi.\n",
    ] {
        assert!(text.contains(expected), "{expected:?} not in {text}");
    }
    assert!(!text.contains("Sohbet:"));
    assert_eq!(
        subject(&report),
        "[AI Bridge] Hata bildirimi (Yüksek): Kaydet düğmesi çalışmıyor"
    );

    let mut english = report.clone();
    english.language = Language::English;
    english.severity = Severity::Low;
    english.include_logs = true;
    let logs = vec![mime::Attachment {
        name: "desktop.log".into(),
        content_type: "text/plain".into(),
        bytes: b"x".to_vec(),
    }];
    let text = body(&english, &environment, &logs);
    assert!(text.contains("Severity: Low\n"));
    assert!(text.contains("Attachments: desktop.log (last 256 KiB)\n"));
    assert!(!text.contains("Logs were not attached"));
}

#[test]
fn mail_dates_are_rfc_5322() {
    assert_eq!(mail_date(0), "Thu, 1 Jan 1970 00:00:00 +0000");
    // 2026-11-26T10:00:00Z, a Thursday.
    assert_eq!(
        mail_date(1_795_687_200_000),
        "Thu, 26 Nov 2026 10:00:00 +0000"
    );
}

#[tokio::test]
async fn a_log_tail_starts_at_a_line_and_a_missing_log_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut long = String::new();
    while long.len() < (LOG_TAIL_BYTES as usize) + 100 {
        long.push_str("2026-11-26T10:00:00Z INFO a line of the log\n");
    }
    long.push_str("the last line\n");
    std::fs::write(dir.path().join("desktop.log"), &long).unwrap();
    let attachments = log_attachments(dir.path()).await;
    assert_eq!(attachments.len(), 1, "webview.log is not there");
    let tail = String::from_utf8(attachments[0].bytes.clone()).unwrap();
    assert!(tail.len() as u64 <= LOG_TAIL_BYTES);
    assert!(tail.starts_with("2026-11-26T10:00:00Z INFO"));
    assert!(tail.ends_with("the last line\n"));
}
