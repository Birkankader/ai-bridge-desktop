use super::*;

const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

fn docx(body: &str) -> Vec<u8> {
    let xml =
        format!("<?xml version=\"1.0\"?><w:document {W}><w:body>{body}</w:body></w:document>");
    sample_zip(&[("word/document.xml", xml.as_bytes())])
}

fn odf(mime: &str, body: &str) -> Vec<u8> {
    let xml = format!(
        "<?xml version=\"1.0\"?><office:document-content xmlns:office=\"o\" xmlns:text=\"t\" xmlns:table=\"b\"><office:body>{body}</office:body></office:document-content>"
    );
    sample_zip(&[
        ("mimetype", mime.as_bytes()),
        ("content.xml", xml.as_bytes()),
    ])
}

fn text_of(bytes: &[u8]) -> String {
    extract(bytes, Limits::default()).unwrap().text
}

#[test]
fn a_docx_reads_paragraphs_tabs_breaks_and_tables_in_body_order() {
    let bytes = docx(concat!(
        "<w:p><w:pPr><w:tabs><w:tab w:val=\"left\" w:pos=\"720\"/></w:tabs></w:pPr>",
        "<w:r><w:t>First</w:t><w:tab/><w:t xml:space=\"preserve\"> second &amp; third</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Line</w:t><w:br/><w:t>break</w:t><w:delText>gone</w:delText></w:r></w:p>",
        "<w:tbl>",
        "<w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p><w:p><w:r><w:t>more</w:t></w:r></w:p></w:tc></w:tr>",
        "<w:tr><w:tc><w:p><w:r><w:t>A2</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr>",
        "</w:tbl>",
        "<w:p><w:r><w:t>After</w:t></w:r></w:p>",
    ));
    let document = extract(&bytes, Limits::default()).unwrap();
    assert_eq!(document.kind, Kind::Docx);
    assert_eq!(
        document.text,
        "First\t second & third\nLine\nbreak\nA1\tB1 more\nA2\tB2\nAfter"
    );
    assert!(!document.truncated);
}

#[test]
fn a_docx_leaves_out_the_fallback_of_an_alternate_content_block() {
    let bytes = docx(concat!(
        "<w:p><w:r><mc:AlternateContent xmlns:mc=\"m\">",
        "<mc:Choice><w:t>shown</w:t></mc:Choice>",
        "<mc:Fallback><w:t>repeated</w:t></mc:Fallback>",
        "</mc:AlternateContent></w:r></w:p>",
    ));
    assert_eq!(text_of(&bytes), "shown");
}

#[test]
fn a_docx_with_a_character_reference_and_cdata_reads_them() {
    let bytes = docx("<w:p><w:r><w:t>caf&#233; &#x41;<![CDATA[ <raw>]]></w:t></w:r></w:p>");
    assert_eq!(text_of(&bytes), "caf\u{e9} A <raw>");
}

#[test]
fn a_zip_without_the_parts_of_a_format_is_not_a_document() {
    let bytes = sample_zip(&[("[Content_Types].xml", b"<Types/>"), ("a.txt", b"hello")]);
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::NotDocument)
    );
    let missing = sample_zip(&[("word/styles.xml", b"<w:styles/>")]);
    assert_eq!(
        extract(&missing, Limits::default()).err(),
        Some(Failure::NotDocument)
    );
}

#[test]
fn a_docx_with_no_text_says_so() {
    let bytes = docx("<w:p/><w:p><w:r><w:t></w:t></w:r></w:p>");
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::NoText)
    );
}

#[test]
fn an_odt_reads_headings_spaces_tabs_and_breaks_and_leaves_out_footnotes() {
    let bytes = odf(
        "application/vnd.oasis.opendocument.text",
        concat!(
            "<office:text>",
            "<text:h>Title</text:h>",
            "<text:p>a<text:s text:c=\"3\"/>b<text:tab/>c<text:line-break/>d</text:p>",
            "<text:p>Foot<text:note><text:note-body><text:p>the note</text:p></text:note-body></text:note>end</text:p>",
            "<table:table><table:table-row>",
            "<table:table-cell><text:p>x</text:p></table:table-cell>",
            "<table:table-cell><text:p>y</text:p></table:table-cell>",
            "</table:table-row></table:table>",
            "</office:text>",
        ),
    );
    let document = extract(&bytes, Limits::default()).unwrap();
    assert_eq!(document.kind, Kind::Odt);
    assert_eq!(document.text, "Title\na   b\tc\nd\nFootend\nx\ty");
}

#[test]
fn an_odf_file_with_the_wrong_mimetype_is_not_a_document() {
    let bytes = odf(
        "application/x-something-else",
        "<office:text><text:p>hi</text:p></office:text>",
    );
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::NotDocument)
    );
}

fn xlsx_parts(sheets: &[(&str, &str)], rels: &str, shared: &str) -> Vec<u8> {
    let list: String = sheets
        .iter()
        .map(|(name, id)| {
            format!("<sheet name=\"{name}\" sheetId=\"1\" r:id=\"{id}\" xmlns:r=\"r\"/>")
        })
        .collect();
    let workbook = format!("<workbook><sheets>{list}</sheets></workbook>");
    let sheet1 = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"str\"><f>1+1</f><v>fx</v></c></row></sheetData></worksheet>";
    let sheet2 = concat!(
        "<worksheet><sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c>",
        "<c r=\"B1\" t=\"inlineStr\"><is><t>inline</t></is></c>",
        "<c r=\"C1\" t=\"b\"><v>1</v></c>",
        "<c r=\"D1\"><v>42.5</v></c><c r=\"E1\" t=\"b\"/></row>",
        "<row r=\"2\"><c r=\"B2\" t=\"s\"><v>1</v></c><c r=\"C2\" t=\"b\"><v>0</v></c></row>",
        "<row r=\"3\"><c r=\"A3\"/></row>",
        "</sheetData></worksheet>",
    );
    sample_zip(&[
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/sharedStrings.xml", shared.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
        ("xl/worksheets/sheet2.xml", sheet2.as_bytes()),
        (
            "x.xml",
            b"<worksheet><sheetData><row><c><v>outside</v></c></row></sheetData></worksheet>",
        ),
    ])
}

#[test]
fn an_xlsx_reads_its_sheets_in_workbook_order_through_the_relationships() {
    let rels = concat!(
        "<Relationships>",
        "<Relationship Id=\"rId1\" Target=\"worksheets/sheet1.xml\"/>",
        "<Relationship Id=\"rId2\" Target=\"/xl/worksheets/sheet2.xml\"/>",
        "<Relationship Id=\"rId3\" Target=\"../../x.xml\"/>",
        "<Relationship Id=\"rId4\" Target=\"../x.xml\"/>",
        "</Relationships>",
    );
    let shared = "<sst><si><t>Hello</t></si><si><r><t>Wor</t></r><r><t>ld</t></r><rPh><t>phonetic</t></rPh></si></sst>";
    let bytes = xlsx_parts(
        &[
            ("Beta", "rId2"),
            ("Alpha", "rId1"),
            ("Evil", "rId3"),
            ("Up", "rId4"),
        ],
        rels,
        shared,
    );
    let document = extract(&bytes, Limits::default()).unwrap();
    assert_eq!(document.kind, Kind::Xlsx);
    assert_eq!(document.sheets, vec!["Beta", "Alpha", "Evil", "Up"]);
    // Booleans, shared and inline strings and numbers as written; empty trailing cells and empty
    // rows are dropped; a relationship that points outside xl/ is ignored.
    assert_eq!(
        document.text,
        "## Sheet: Beta\nHello\tinline\tTRUE\t42.5\n\tWorld\tFALSE\n## Sheet: Alpha\nfx\n## Sheet: Evil\n## Sheet: Up"
    );
}

#[test]
fn an_xlsx_without_relationships_reads_the_sheets_by_number() {
    let bytes = sample_zip(&[
        (
            "xl/workbook.xml",
            b"<workbook><sheets><sheet name=\"Only\"/></sheets></workbook>",
        ),
        (
            "xl/worksheets/sheet1.xml",
            b"<worksheet><sheetData><row><c><v>7</v></c><c><v>8</v></c></row></sheetData></worksheet>",
        ),
    ]);
    assert_eq!(text_of(&bytes), "## Sheet: Only\n7\t8");
}

#[test]
fn a_workbook_of_empty_sheets_has_no_text() {
    let bytes = sample_zip(&[(
        "xl/workbook.xml",
        b"<workbook><sheets><sheet name=\"Empty\"/></sheets></workbook>",
    )]);
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::NoText)
    );
}

#[test]
fn a_cell_reference_is_a_column_from_zero_and_nothing_past_the_last_column() {
    assert_eq!(column_of("A1"), Some(0));
    assert_eq!(column_of("Z9"), Some(25));
    assert_eq!(column_of("AA1"), Some(26));
    assert_eq!(column_of("XFD1"), Some(16_383));
    assert_eq!(column_of("XFE1"), None);
    assert_eq!(column_of("12"), None);
}

#[test]
fn an_ods_does_not_expand_empty_repeats_and_caps_repeated_content() {
    let bytes = odf(
        "application/vnd.oasis.opendocument.spreadsheet",
        concat!(
            "<office:spreadsheet>",
            "<table:table table:name=\"S1\">",
            "<table:table-row>",
            "<table:table-cell office:value-type=\"float\" office:value=\"3\"><text:p>3,00</text:p></table:table-cell>",
            "<table:table-cell office:value-type=\"string\"><text:p>hi</text:p></table:table-cell>",
            "<table:table-cell table:number-columns-repeated=\"16384\"/>",
            "</table:table-row>",
            "<table:table-row table:number-rows-repeated=\"2\">",
            "<table:table-cell office:value-type=\"string\" table:number-columns-repeated=\"3\"><text:p>x</text:p></table:table-cell>",
            "<table:table-cell table:number-columns-repeated=\"16384\"/>",
            "</table:table-row>",
            "<table:table-row table:number-rows-repeated=\"1048576\"><table:table-cell table:number-columns-repeated=\"16384\"/></table:table-row>",
            "<table:table-row><table:table-cell office:value-type=\"string\"><text:p>a</text:p><text:p>b</text:p><office:annotation><text:p>comment</text:p></office:annotation></table:table-cell></table:table-row>",
            "</table:table>",
            "<table:table table:name=\"S2\"><table:table-row>",
            "<table:table-cell office:value-type=\"boolean\" office:boolean-value=\"true\"/>",
            "</table:table-row></table:table>",
            "</office:spreadsheet>",
        ),
    );
    let document = extract(&bytes, Limits::default()).unwrap();
    assert_eq!(document.kind, Kind::Ods);
    assert_eq!(document.sheets, vec!["S1", "S2"]);
    assert_eq!(
        document.text,
        "## Sheet: S1\n3\thi\nx\tx\tx\nx\tx\tx\na b\n## Sheet: S2\nTRUE"
    );

    // Content repeated across a million columns stops at the column cap.
    let wide = odf(
        "application/vnd.oasis.opendocument.spreadsheet",
        "<office:spreadsheet><table:table table:name=\"W\"><table:table-row><table:table-cell office:value-type=\"string\" table:number-columns-repeated=\"1000000\"><text:p>z</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet>",
    );
    let text = text_of(&wide);
    assert_eq!(
        text.lines().nth(1).unwrap().split('\t').count(),
        MAX_SHEET_COLUMNS
    );

    // And rows repeated across a million rows stop at the row cap.
    let tall = odf(
        "application/vnd.oasis.opendocument.spreadsheet",
        "<office:spreadsheet><table:table table:name=\"T\"><table:table-row table:number-rows-repeated=\"1000000\"><table:table-cell office:value-type=\"float\" office:value=\"1\"/></table:table-row></table:table></office:spreadsheet>",
    );
    assert_eq!(text_of(&tall).lines().count(), 1 + MAX_SHEET_ROWS);
}

#[test]
fn a_part_over_the_limit_is_too_large_however_the_zip_states_its_size() {
    let big = docx(&format!(
        "<w:p><w:r><w:t>{}</w:t></w:r></w:p>",
        "a".repeat(4096)
    ));
    let limits = Limits {
        entry: 1024,
        ..Limits::default()
    };
    assert_eq!(extract(&big, limits).err(), Some(Failure::TooLarge));

    // A deflated bomb: a few hundred bytes that unpack to megabytes, stopped at the limit.
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    {
        use std::io::Write;
        writer.start_file("word/document.xml", options).unwrap();
        writer
            .write_all(b"<w:document><w:body><w:p><w:r><w:t>")
            .unwrap();
        for _ in 0..64 {
            writer.write_all(&vec![b'a'; 128 * 1024]).unwrap();
        }
        writer
            .write_all(b"</w:t></w:r></w:p></w:body></w:document>")
            .unwrap();
    }
    let bomb = writer.finish().unwrap().into_inner();
    assert!(bomb.len() < 100 * 1024, "{}", bomb.len());
    let limits = Limits {
        entry: 1024 * 1024,
        ..Limits::default()
    };
    assert_eq!(extract(&bomb, limits).err(), Some(Failure::TooLarge));
    // Under the real limits the same document is only one very long paragraph, cut at the text limit.
    let document = extract(&bomb, Limits::default()).unwrap();
    assert!(document.truncated);
    assert!(document.text.len() <= MAX_TEXT_BYTES);
}

#[test]
fn all_the_parts_together_are_bounded_too() {
    let xml = format!(
        "<w:document {W}><w:body><w:p><w:r><w:t>hi</w:t></w:r></w:p></w:body></w:document>"
    );
    let bytes = sample_zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        ("word/document.xml", xml.as_bytes()),
    ]);
    let limits = Limits {
        unpacked: 50,
        ..Limits::default()
    };
    // The mimetype is 39 bytes; the document part no longer fits in what is left.
    let mut package = Package::open(Cursor::new(&bytes[..]), limits).unwrap();
    assert!(package.read("mimetype").unwrap().is_some());
    assert_eq!(
        package.read("word/document.xml").err(),
        Some(Failure::TooLarge)
    );
}

#[test]
fn a_zip_of_too_many_parts_is_too_large() {
    let names: Vec<String> = (0..MAX_ENTRIES + 1).map(|i| format!("p/{i}.txt")).collect();
    let mut parts: Vec<(&str, &[u8])> = vec![("word/document.xml", &b"<w:document/>"[..])];
    parts.extend(names.iter().map(|name| (name.as_str(), &b""[..])));
    let bytes = sample_zip(&parts);
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::TooLarge)
    );
}

#[test]
fn what_is_not_a_zip_or_is_a_damaged_one_is_refused_without_a_panic() {
    assert_eq!(
        extract(b"plain text", Limits::default()).err(),
        Some(Failure::NotDocument)
    );
    assert_eq!(
        extract(b"PK\x03\x04 and then garbage", Limits::default()).err(),
        Some(Failure::Damaged)
    );
    let mut bytes = docx("<w:p><w:r><w:t>hello</w:t></w:r></w:p>");
    bytes.truncate(bytes.len() - 30);
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::Damaged)
    );
    // A document whose XML is cut off.
    let cut = sample_zip(&[(
        "word/document.xml",
        b"<w:document><w:body><w:p><w:r><w:t>x</w:r>",
    )]);
    assert_eq!(
        extract(&cut, Limits::default()).err(),
        Some(Failure::Damaged)
    );
}

#[test]
fn an_encrypted_part_is_a_password_and_not_damage() {
    let mut bytes = docx("<w:p><w:r><w:t>secret</w:t></w:r></w:p>");
    // Set the "encrypted" bit of the general purpose flag in the local and central headers.
    for signature in [&b"PK\x03\x04"[..], &b"PK\x01\x02"[..]] {
        let offset = if signature[2] == 3 { 6 } else { 8 };
        let at = bytes
            .windows(4)
            .position(|window| window == signature)
            .unwrap();
        bytes[at + offset] |= 1;
    }
    assert_eq!(
        extract(&bytes, Limits::default()).err(),
        Some(Failure::Encrypted)
    );
}

#[test]
fn text_past_the_limit_is_cut_and_says_so() {
    let paragraphs: Vec<String> = (0..50).map(|i| format!("paragraph number {i}")).collect();
    let refs: Vec<&str> = paragraphs.iter().map(String::as_str).collect();
    let bytes = sample_docx(&refs);
    let limits = Limits {
        text: 100,
        ..Limits::default()
    };
    let document = extract(&bytes, limits).unwrap();
    assert!(document.truncated);
    assert!(document.text.len() <= 100, "{}", document.text.len());
    assert!(document.text.starts_with("paragraph number 0\n"));
    assert!(document
        .notice()
        .unwrap()
        .contains("The text of this document was cut"));
}

#[test]
fn a_file_is_known_by_its_content_and_not_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let word = dir.path().join("report.bin");
    std::fs::write(&word, sample_docx(&["hello"])).unwrap();
    let sheet = dir.path().join("table.txt");
    std::fs::write(
        &sheet,
        sample_zip(&[("xl/workbook.xml", b"<workbook><sheets/></workbook>")]),
    )
    .unwrap();
    let named = dir.path().join("notes.docx");
    std::fs::write(&named, "plain text").unwrap();
    let archive = dir.path().join("a.docx");
    std::fs::write(&archive, sample_zip(&[("a.txt", b"hello")])).unwrap();
    let pdf = dir.path().join("b.docx");
    std::fs::write(&pdf, super::super::pdf::sample(&[Some("x")])).unwrap();
    assert_eq!(kind_of(&word), Some(Kind::Docx));
    assert_eq!(kind_of(&sheet), Some(Kind::Xlsx));
    assert_eq!(kind_of(&named), None);
    assert_eq!(kind_of(&archive), None);
    assert_eq!(kind_of(&pdf), None);
    assert_eq!(kind_of(&dir.path().join("missing.docx")), None);
}

#[test]
fn a_document_is_read_from_a_file_and_the_text_is_kept_for_paging() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.docx");
    std::fs::write(&path, sample_docx(&["one", "two"])).unwrap();
    let first = read(&path, || false).unwrap();
    assert_eq!(first.text, "one\ntwo");
    let second = read(&path, || false).unwrap();
    assert!(Arc::ptr_eq(&first, &second));

    let text = dir.path().join("b.docx");
    std::fs::write(&text, "not a document").unwrap();
    assert_eq!(
        read(&text, || false).err(),
        Some(Failure::NotDocument.message())
    );
    assert!(read(&dir.path().join("missing.docx"), || false).is_err());
}

fn slow_document(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, sample_docx(&[name])).unwrap();
    (dir, path)
}

#[test]
fn a_cancelled_read_stops_while_the_extraction_is_still_running() {
    let (_dir, path) = slow_document("cancel-slow.docx");
    let started = Instant::now();
    let error = read_within(
        &path,
        || true,
        Duration::from_secs(30),
        |_| {
            std::thread::sleep(Duration::from_secs(2));
            Err(Failure::Damaged)
        },
    )
    .err();
    assert_eq!(error.as_deref(), Some("Cancelled"));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_read_that_runs_past_its_deadline_is_stopped() {
    let (_dir, path) = slow_document("deadline-slow.docx");
    let started = Instant::now();
    let error = read_within(
        &path,
        || false,
        Duration::from_millis(150),
        |_| {
            std::thread::sleep(Duration::from_secs(2));
            Err(Failure::Damaged)
        },
    )
    .err()
    .unwrap();
    assert!(error.contains("was stopped"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn an_extraction_that_panics_is_damage_and_not_a_crash() {
    let (_dir, path) = slow_document("panic.docx");
    let error = read_within(
        &path,
        || false,
        Duration::from_secs(30),
        |_| panic!("a parser bug"),
    )
    .err();
    assert_eq!(error, Some(Failure::Damaged.message()));
}

#[test]
fn a_doctype_is_never_followed_and_its_entities_are_dropped() {
    let xml = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE w:document [<!ENTITY secret SYSTEM \"file:///etc/passwd\"><!ENTITY lol \"lollollol\">]><w:document {W}><w:body><w:p><w:r><w:t>before &secret; &lol; after &amp; &#65;</w:t></w:r></w:p></w:body></w:document>"
    );
    let bytes = sample_zip(&[("word/document.xml", xml.as_bytes())]);
    let text = text_of(&bytes);
    assert!(
        !text.contains("passwd") && !text.contains("lollol"),
        "{text}"
    );
    assert!(text.contains("before"), "{text}");
    assert!(text.contains("after & A"), "{text}");
}

#[test]
fn a_table_inside_a_cell_is_part_of_that_cell() {
    let cell = |inner: &str| format!("<w:tc>{inner}</w:tc>");
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let inner = format!(
        "<w:tbl><w:tr>{}{}</w:tr></w:tbl>",
        cell(&paragraph("x1")),
        cell(&paragraph("x2"))
    );
    let outer = format!(
        "<w:tbl><w:tr>{}{}</w:tr></w:tbl>",
        cell(&format!("{}{}", paragraph("A"), inner)),
        cell(&paragraph("B"))
    );
    let text = text_of(&docx(&format!(
        "{}{outer}{}",
        paragraph("top"),
        paragraph("end")
    )));
    assert_eq!(
        text,
        "top
A; x1 | x2	B
end"
    );
}

#[test]
fn tracked_changes_read_what_was_inserted_and_not_what_was_deleted() {
    let text = text_of(&docx(
        "<w:p><w:r><w:t>keep </w:t></w:r><w:ins><w:r><w:t>new</w:t></w:r></w:ins><w:del><w:r><w:delText>old</w:delText></w:r></w:del></w:p>",
    ));
    assert_eq!(text, "keep new");
}

#[test]
fn a_zip_of_too_many_parts_is_a_document_and_the_attachment_says_it_is_too_large() {
    let names: Vec<String> = (0..MAX_ENTRIES + 1).map(|i| format!("p/{i}.txt")).collect();
    let mut parts: Vec<(&str, &[u8])> = vec![("word/document.xml", &b"<w:document/>"[..])];
    parts.extend(names.iter().map(|name| (name.as_str(), &b""[..])));
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("many.docx");
    std::fs::write(&path, sample_zip(&parts)).unwrap();
    assert_eq!(kind_of(&path), Some(Kind::Docx));
    let error = crate::native::validate_attachments(&[
        serde_json::json!({"type":"file","fileName":"many.docx","absolutePath":path.to_str().unwrap()}),
    ])
    .unwrap_err();
    assert!(error.contains("too large to read"), "{error}");
}

#[test]
fn an_attached_document_is_stored_and_sent_as_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("offer.docx");
    std::fs::write(
        &path,
        sample_docx(&["Total price 1200", "Valid for 30 days"]),
    )
    .unwrap();
    let attachment = serde_json::json!({"type":"file","fileName":"offer.docx","absolutePath":path.to_str().unwrap()});
    crate::native::validate_attachments(std::slice::from_ref(&attachment)).unwrap();
    let saved = crate::native::save_attachments(dir.path(), &[attachment]).unwrap();
    assert_eq!(saved[0]["fileName"], "offer.docx");
    assert_eq!(saved[0]["encoding"], "utf-8");
    let stored =
        std::fs::read_to_string(dir.path().join(saved[0]["path"].as_str().unwrap())).unwrap();
    assert_eq!(stored, "Total price 1200\nValid for 30 days");
    assert_eq!(
        saved[0]["sha256"],
        super::super::files::hash(stored.as_bytes())
    );
}

#[test]
fn an_attached_document_that_cannot_be_sent_is_refused_with_the_reason() {
    let source = tempfile::tempdir().unwrap();
    let refuse = |name: &str, bytes: &[u8]| {
        let path = source.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        crate::native::validate_attachments(&[
            serde_json::json!({"type":"file","fileName":name,"absolutePath":path.to_str().unwrap()}),
        ])
        .unwrap_err()
    };
    // No text at all.
    assert!(refuse("empty.docx", &docx("<w:p/>")).contains("has no text"));
    // More text than an attachment carries.
    let long = "word ".repeat(1000);
    let paragraphs = vec![long.as_str(); 100];
    let error = refuse("long.docx", &sample_docx(&paragraphs));
    assert!(error.contains("read_file"), "{error}");
    // A zip that is no document, and one cut short, are binary files.
    assert!(refuse("archive.docx", &sample_zip(&[("a.txt", b"hi")])).contains("not a text file"));
    assert!(refuse("cut.docx", b"PK\x03\x04 cut short").contains("not a text file"));
    // A password-protected part.
    let mut locked = docx("<w:p><w:r><w:t>secret</w:t></w:r></w:p>");
    for signature in [&b"PK\x03\x04"[..], &b"PK\x01\x02"[..]] {
        let offset = if signature[2] == 3 { 6 } else { 8 };
        let at = locked.windows(4).position(|w| w == signature).unwrap();
        locked[at + offset] |= 1;
    }
    assert!(refuse("locked.docx", &locked).contains("password"));
}

#[test]
fn a_text_file_with_a_document_name_is_still_a_text_file() {
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("notes.docx");
    std::fs::write(&path, "just words\n").unwrap();
    crate::native::validate_attachments(&[
        serde_json::json!({"type":"file","fileName":"notes.docx","absolutePath":path.to_str().unwrap()}),
    ])
    .unwrap();
}

/// A zip's end record claiming `entries` parts and `size` bytes of directory, with no directory
/// behind it: what a crafted file states to make a reader allocate for them.
fn zip_claiming(entries: u16, size: u32) -> Vec<u8> {
    let mut bytes = b"PK".to_vec();
    bytes.extend_from_slice(b"PK    ");
    bytes.extend_from_slice(&entries.to_le_bytes());
    bytes.extend_from_slice(&entries.to_le_bytes());
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

#[test]
fn a_directory_that_states_more_than_may_be_parsed_is_refused_before_it_is_parsed() {
    let open = |bytes: Vec<u8>| Package::open(Cursor::new(bytes), Limits::default()).err();
    // More parts than a read allows, a zip64 marker, and a directory of hundreds of megabytes.
    assert_eq!(open(zip_claiming(60_000, 100)), Some(Failure::TooLarge));
    assert_eq!(open(zip_claiming(u16::MAX, 100)), Some(Failure::TooLarge));
    assert_eq!(open(zip_claiming(10, u32::MAX)), Some(Failure::TooLarge));
    assert_eq!(
        open(zip_claiming(10, 512 * 1024 * 1024)),
        Some(Failure::TooLarge)
    );
    // A planted second record cannot hide a large one behind a small one.
    let mut two = zip_claiming(60_000, 100);
    two.extend_from_slice(&zip_claiming(1, 10)[4..]);
    assert_eq!(open(two), Some(Failure::TooLarge));
    // No record at all is damage.
    assert_eq!(open(b"PK nothing".to_vec()), Some(Failure::Damaged));
    // The same file is not identified, and costs nothing.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claim.docx");
    std::fs::write(&path, zip_claiming(u16::MAX, u32::MAX)).unwrap();
    assert_eq!(kind_of(&path), None);
    // A real document is still opened.
    assert!(Package::open(Cursor::new(docx("<w:p/>")), Limits::default()).is_ok());
}

#[test]
fn a_zip_of_more_parts_than_a_read_allows_is_still_identified_up_to_the_wider_bound() {
    let names: Vec<String> = (0..MAX_ENTRIES * 2).map(|i| format!("p/{i}.txt")).collect();
    let mut parts: Vec<(&str, &[u8])> = vec![("word/document.xml", &b"<w:document/>"[..])];
    parts.extend(names.iter().map(|name| (name.as_str(), &b""[..])));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("many.docx");
    std::fs::write(&path, sample_zip(&parts)).unwrap();
    assert_eq!(kind_of(&path), Some(Kind::Docx));
    assert!(read(&path, || false).err().unwrap().contains("too large"));
}

#[test]
fn a_huge_mimetype_part_is_compared_by_its_first_bytes_only() {
    let marker = [ODT_MIME, &vec![b' '; 40 * 1024 * 1024]].concat();
    let bytes = sample_zip(&[("mimetype", &marker), ("content.xml", b"<x/>")]);
    let mut package = Package::open(Cursor::new(bytes), Limits::default()).unwrap();
    // Only the first bytes are unpacked: the marker is found, and the 40 MiB behind it cost nothing.
    assert_eq!(package.kind(), Some(Kind::Odt));
    assert_eq!(package.unpacked, 0);
}

#[test]
fn an_empty_boolean_cell_is_blank_and_not_false() {
    let rels = "<Relationships><Relationship Id=\"rId2\" Target=\"worksheets/sheet2.xml\"/></Relationships>";
    let sheet = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"b\"/><c r=\"B1\" t=\"b\"><v/></c><c r=\"C1\" t=\"b\"><v>0</v></c></row></sheetData></worksheet>";
    let workbook =
        "<workbook><sheets><sheet name=\"S\" sheetId=\"1\" r:id=\"rId2\" xmlns:r=\"r\"/></sheets></workbook>";
    let bytes = sample_zip(&[
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/worksheets/sheet2.xml", sheet.as_bytes()),
    ]);
    assert_eq!(
        text_of(&bytes),
        "## Sheet: S
		FALSE"
    );
}

#[tokio::test]
async fn a_send_with_documents_is_judged_within_its_budget_and_the_rest_is_left_to_the_turn() {
    let source = tempfile::tempdir().unwrap();
    let doc = source.path().join("late.docx");
    std::fs::write(&doc, sample_docx(&["Some text"])).unwrap();
    let text = source.path().join("notes.txt");
    std::fs::write(
        &text, "words
",
    )
    .unwrap();
    let binary = source.path().join("blob.bin");
    std::fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
    let file = |path: &std::path::Path| serde_json::json!({"type":"file","fileName":"f","absolutePath":path.to_str().unwrap()});
    let zero = std::time::Duration::ZERO;
    // A document that cannot be judged in time is accepted here; the store judges it later.
    crate::native::validate_attachments_within(&[file(&doc)], zero)
        .await
        .unwrap();
    // Everything that costs nothing is still checked at once.
    let error = crate::native::validate_attachments_within(&[file(&doc), file(&binary)], zero)
        .await
        .unwrap_err();
    assert!(error.contains("not a text file"), "{error}");
    crate::native::validate_attachments_within(&[file(&text)], zero)
        .await
        .unwrap();
    // With time it is judged: a document with no text is refused.
    let empty = source.path().join("empty.docx");
    std::fs::write(&empty, docx("<w:p/>")).unwrap();
    let error = crate::native::validate_attachments_within(
        &[file(&empty)],
        crate::native::ADMISSION_BUDGET,
    )
    .await
    .unwrap_err();
    assert!(error.contains("has no text"), "{error}");
}

#[test]
fn a_read_that_gives_up_still_keeps_its_text_for_the_next_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slow.docx");
    std::fs::write(&path, sample_docx(&["Kept text"])).unwrap();
    let first = read_within(
        &path,
        || false,
        Duration::ZERO,
        |bytes| {
            std::thread::sleep(Duration::from_millis(400));
            extract(&bytes, Limits::default())
        },
    );
    assert!(first.err().unwrap().contains("took more than"));
    std::thread::sleep(Duration::from_millis(1200));
    // The extraction finished in its thread; this read does not extract again.
    let again = read_within(
        &path,
        || false,
        Duration::ZERO,
        |_| panic!("extracted again"),
    )
    .unwrap();
    assert_eq!(again.text, "Kept text");
}
