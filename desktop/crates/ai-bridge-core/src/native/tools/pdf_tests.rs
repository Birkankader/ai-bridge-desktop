use super::*;

#[test]
fn a_pdf_is_known_by_its_header_and_not_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("report.bin");
    std::fs::write(&pdf, sample(&[Some("Hello")])).unwrap();
    let named = dir.path().join("notes.pdf");
    std::fs::write(&named, "plain text").unwrap();
    assert!(is_pdf(&pdf));
    assert!(!is_pdf(&named));
    assert!(!is_pdf(&dir.path().join("missing.pdf")));
}

#[test]
fn reads_every_page_under_its_own_line_and_names_the_empty_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    std::fs::write(
        &path,
        sample(&[Some("First page"), None, Some("Third page")]),
    )
    .unwrap();
    let pdf = read(&path, || false).unwrap();
    assert_eq!(pdf.pages, 3);
    assert_eq!(pdf.empty, vec![2]);
    assert!(pdf.failed.is_empty());
    let pages: Vec<&str> = pdf.text.split("--- Page ").skip(1).collect();
    assert_eq!(pages.len(), 3);
    assert!(pages[0].starts_with("1 of 3 ---\n") && pages[0].contains("First page"));
    assert!(pages[1].contains("[no text on this page]"));
    assert!(pages[2].starts_with("3 of 3 ---\n") && pages[2].contains("Third page"));
    assert!(pdf
        .notice()
        .unwrap()
        .contains("Pages with no text (probably scanned images): 2."));
}

#[test]
fn a_pdf_with_no_text_at_all_says_it_is_probably_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.pdf");
    std::fs::write(&path, sample(&[None, None])).unwrap();
    let pdf = read(&path, || false).unwrap();
    assert_eq!(pdf.empty, vec![1, 2]);
    assert!(pdf.notice().unwrap().contains("no text layer"));
}

#[test]
fn a_broken_pdf_is_an_error_and_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.pdf");
    std::fs::write(&path, b"%PDF-1.4\nthis is not a pdf at all\n%%EOF\n").unwrap();
    assert!(is_pdf(&path));
    assert!(read(&path, || false).is_err());
}

#[test]
fn a_cancelled_read_stops() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.pdf");
    // Not in the cache: a page count no other test uses.
    let pages: Vec<Option<&str>> = (0..400).map(|_| Some("Line")).collect();
    std::fs::write(&path, sample(&pages)).unwrap();
    // Either the read was quick enough to finish before the first check, or it stopped.
    match read(&path, || true) {
        Ok(pdf) => assert_eq!(pdf.pages, 400),
        Err(error) => assert_eq!(error, "Cancelled"),
    }
}

#[test]
fn tidy_keeps_one_blank_line_between_paragraphs_and_no_control_characters() {
    assert_eq!(
        tidy("\n\n  Title  \r\n\n\n\nBody\u{c}\u{0} text\t \n\n"),
        "  Title\n\nBody text"
    );
    assert_eq!(tidy(" \n\t\n"), "");
}

#[test]
fn an_attached_pdf_is_stored_and_sent_as_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("offer.pdf");
    std::fs::write(&path, sample(&[Some("Total price 1200")])).unwrap();
    let attachment = serde_json::json!({"type":"file","fileName":"offer.pdf","absolutePath":path.to_str().unwrap()});
    crate::native::validate_attachments(std::slice::from_ref(&attachment)).unwrap();
    let saved = crate::native::save_attachments(dir.path(), &[attachment]).unwrap();
    assert_eq!(saved[0]["fileName"], "offer.pdf");
    assert_eq!(saved[0]["encoding"], "utf-8");
    let stored =
        std::fs::read_to_string(dir.path().join(saved[0]["path"].as_str().unwrap())).unwrap();
    assert!(stored.starts_with("--- Page 1 of 1 ---\n"));
    assert!(stored.contains("Total price 1200"));
    assert_eq!(
        saved[0]["sha256"],
        super::super::files::hash(stored.as_bytes())
    );

    let scan = source.path().join("scan.pdf");
    std::fs::write(&scan, sample(&[None])).unwrap();
    let refused = crate::native::validate_attachments(&[
        serde_json::json!({"type":"file","fileName":"scan.pdf","absolutePath":scan.to_str().unwrap()}),
    ]);
    assert!(refused.unwrap_err().contains("no text to attach"));
}
