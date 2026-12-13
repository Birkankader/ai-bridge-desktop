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
        "includeLogs": false,
        "language": "tr",
        "context": { "route": "/settings/about", "sessionId": "", "workingDir": "D:\\Projects\\x" },
        "attachments": [{ "name": "ekran.png", "type": "image/png", "data": "iVBORw==" }],
    })
}

fn environment() -> Environment {
    Environment {
        version: "0.54.0".into(),
        os: "Windows 11 Pro (10.0.26300)".into(),
        client: Some("WebView2 142".into()),
        sent_at: "2026-11-27T10:00:00.000Z".into(),
    }
}

#[test]
fn a_build_without_an_address_has_no_recipient() {
    assert_eq!(recipient(RECIPIENT), Ok(RECIPIENT));
    for empty in ["", "  "] {
        let failure = recipient(empty).unwrap_err();
        assert_eq!(failure.reason, Reason::NoRecipient);
        assert_eq!(failure.reason.as_str(), "noRecipient");
    }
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
    let text = body(&report, &environment(), &report.attachments);
    for expected in [
        "Kaydet düğmesi çalışmıyor\n\n",
        "Önem: Yüksek\n\n",
        "Ne oldu?\nAyarlar'da Kaydet'e basınca bir şey olmuyor.\n",
        "Nasıl tekrarlanır?\n1. Ayarlar'ı açın\n2. Kaydet'e basın\n",
        "Sürüm: 0.54.0\n",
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
    let logs = vec![Attachment {
        name: "desktop.log".into(),
        bytes: b"x".to_vec(),
    }];
    let text = body(&english, &environment(), &logs);
    assert!(text.contains("Severity: Low\n"));
    assert!(text.contains("Attachments: desktop.log (last 256 KiB)\n"));
    assert!(!text.contains("Logs were not attached"));
}

#[tokio::test]
async fn the_mail_goes_to_the_recipient_with_the_files_and_the_logs_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("desktop.log"), "a line of the log\n").unwrap();
    let mut report = parse_report(&object(report_payload())).unwrap();

    let without = mail(&report, &environment(), dir.path()).await;
    assert_eq!(without.to, RECIPIENT);
    assert_eq!(without.subject, subject(&report));
    let names: Vec<_> = without
        .attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["ekran.png"]);

    report.include_logs = true;
    let with = mail(&report, &environment(), dir.path()).await;
    let names: Vec<_> = with.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        ["ekran.png", "desktop.log"],
        "webview.log is not there"
    );
    assert!(with.body.contains("desktop.log (son 256 KiB)"));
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
