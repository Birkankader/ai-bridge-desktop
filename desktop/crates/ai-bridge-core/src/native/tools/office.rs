//! The text of a DOCX, XLSX, ODT or ODS, for `read_file` and for such a file attached to a message,
//! the way `pdf` does it for a PDF: a model reads text on any provider, so the text is taken out
//! here instead of sending the document to the model.
//!
//! The four formats are zip files of XML parts. A file counts as one by its content (the parts it
//! holds, and for the OpenDocument formats its `mimetype`), not its name. Nothing is extracted to disk:
//! parts are read by exact name into memory, and the XML is streamed through `quick-xml`.
//!
//! A document comes from anywhere, so reading one is bounded: its size, the number of parts, how far
//! one part and all of them may unpack (a zip bomb), the time the extraction may take and a panic in
//! the parser, which ends only this read.
//!
//! What is read: DOCX and ODT paragraphs in body order and their tables as tab-separated rows;
//! XLSX and ODS sheets as tab-separated rows under a `## Sheet: name` line. Not read: headers,
//! footers, footnotes, comments, deleted text, formulas (the stored result is) and styling; a date
//! stays the number the file stores.

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use quick_xml::events::{BytesRef, Event};
use quick_xml::{Reader, XmlVersion};
use zip::result::ZipError;
use zip::ZipArchive;

/// The largest document read.
pub(crate) const MAX_OFFICE_BYTES: usize = 32 * 1024 * 1024;
/// How long the extraction of one document may take.
const MAX_TIME: Duration = Duration::from_secs(30);
/// The parts a zip may hold.
const MAX_ENTRIES: usize = 10_000;
/// One part, unpacked.
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
/// All the parts read from one document, unpacked.
const MAX_UNPACKED_BYTES: u64 = 128 * 1024 * 1024;
/// The text of one document; past it the text is cut and says so.
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// An OpenDocument sheet is read to this many columns and rows: a file can claim a million.
const MAX_SHEET_COLUMNS: usize = 256;
const MAX_SHEET_ROWS: usize = 10_000;
/// The last column of a workbook.
const MAX_XLSX_COLUMNS: usize = 16_384;
/// The texts kept for a model that pages through the same document, newest last. At least the files
/// one message may attach, which are read three times between the send and the stored copy.
const CACHED: usize = 16;
const MAX_CACHED_TEXT: usize = 32 * 1024 * 1024;

const ODT_MIME: &[u8] = b"application/vnd.oasis.opendocument.text";
const ODS_MIME: &[u8] = b"application/vnd.oasis.opendocument.spreadsheet";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Docx,
    Xlsx,
    Odt,
    Ods,
}

impl Kind {
    /// The name of the format, as `read_file` reports it.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Kind::Docx => "docx",
            Kind::Xlsx => "xlsx",
            Kind::Odt => "odt",
            Kind::Ods => "ods",
        }
    }
}

/// The text of one document.
pub(crate) struct OfficeText {
    pub kind: Kind,
    pub text: String,
    /// The sheets of a workbook, in order.
    pub sheets: Vec<String>,
    /// The text reached its limit and the rest was left out.
    pub truncated: bool,
}

impl OfficeText {
    /// What the model should know about what was left out, if anything.
    pub(crate) fn notice(&self) -> Option<String> {
        self.truncated.then(|| {
            format!(
                "The text of this document was cut at {} MiB; the rest is not shown.",
                MAX_TEXT_BYTES / 1024 / 1024
            )
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    NotDocument,
    Encrypted,
    Damaged,
    TooLarge,
    NoText,
}

impl Failure {
    fn message(&self) -> String {
        match self {
            Failure::NotDocument => "This file is not a DOCX, XLSX, ODT or ODS document.".into(),
            Failure::Encrypted => {
                "This document is protected by a password, so its text cannot be read.".into()
            }
            Failure::Damaged => "The document could not be read; it may be damaged.".into(),
            Failure::TooLarge => format!(
                "This document is too large to read: it unpacks to more than {} MiB or holds more than {MAX_ENTRIES} parts.",
                MAX_UNPACKED_BYTES / 1024 / 1024
            ),
            Failure::NoText => "This document has no text.".into(),
        }
    }
}

#[derive(Clone, Copy)]
struct Limits {
    entries: usize,
    entry: u64,
    unpacked: u64,
    text: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            entries: MAX_ENTRIES,
            entry: MAX_ENTRY_BYTES,
            unpacked: MAX_UNPACKED_BYTES,
            text: MAX_TEXT_BYTES,
        }
    }
}

/// A zip opened for reading parts by exact name, with the limits on what it may unpack to.
struct Package<R: Read + Seek> {
    archive: ZipArchive<R>,
    unpacked: u64,
    limits: Limits,
}

impl<R: Read + Seek> Package<R> {
    fn open(mut reader: R, limits: Limits) -> Result<Self, Failure> {
        check_directory(&mut reader, limits.entries)?;
        let archive = ZipArchive::new(reader).map_err(|_| Failure::Damaged)?;
        if archive.len() > limits.entries {
            return Err(Failure::TooLarge);
        }
        Ok(Package {
            archive,
            unpacked: 0,
            limits,
        })
    }

    fn has(&self, name: &str) -> bool {
        self.archive.index_for_name(name).is_some()
    }

    /// One part, unpacked, or `None` when the zip has no part of that name. The part is read
    /// through a limit, not by its stated size, which a zip bomb can understate.
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failure> {
        let mut part = match self.archive.by_name(name) {
            Ok(part) => part,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(ZipError::UnsupportedArchive(reason)) if reason == ZipError::PASSWORD_REQUIRED => {
                return Err(Failure::Encrypted)
            }
            Err(_) => return Err(Failure::Damaged),
        };
        if part.encrypted() {
            return Err(Failure::Encrypted);
        }
        let cap = self
            .limits
            .entry
            .min(self.limits.unpacked.saturating_sub(self.unpacked));
        let mut bytes = Vec::new();
        (&mut part)
            .take(cap + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::Damaged)?;
        if bytes.len() as u64 > cap {
            return Err(Failure::TooLarge);
        }
        self.unpacked += bytes.len() as u64;
        Ok(Some(bytes))
    }

    /// The first `n` bytes of one part, or `None` when it is missing, encrypted or unreadable. Only
    /// to compare a short marker, so a part that unpacks to gigabytes costs nothing.
    fn read_prefix(&mut self, name: &str, n: usize) -> Option<Vec<u8>> {
        let part = self.archive.by_name(name).ok()?;
        if part.encrypted() {
            return None;
        }
        let mut bytes = Vec::new();
        part.take(n as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Which format this zip is, by the parts it holds.
    fn kind(&mut self) -> Option<Kind> {
        if self.has("mimetype") {
            let mime = self.read_prefix("mimetype", ODT_MIME.len().max(ODS_MIME.len()) + 8)?;
            let mime = mime.trim_ascii();
            if mime == ODT_MIME {
                return Some(Kind::Odt);
            }
            if mime == ODS_MIME {
                return Some(Kind::Ods);
            }
        }
        if self.has("word/document.xml") {
            return Some(Kind::Docx);
        }
        if self.has("xl/workbook.xml") {
            return Some(Kind::Xlsx);
        }
        None
    }
}

const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

/// The most parts whose directory `kind_of` will open: the most a plain zip can state (65 535 marks
/// a zip64 directory). A zip with more parts than [`MAX_ENTRIES`] below it is still a document that
/// the read refuses as too large; one above it is not identified and is refused as binary.
const MAX_KIND_ENTRIES: usize = 65_534;
/// The most bytes of directory that are ever parsed, whoever asks.
const MAX_DIRECTORY_BYTES: u32 = 16 * 1024 * 1024;

/// Refuse a zip whose end-of-directory record states more parts or more directory than may be
/// parsed, before the zip library builds one record for each of them. Every candidate record in the
/// last 64 KiB is checked, so a planted second record cannot hide a large one. A file with none, or
/// one that states zip64 sizes, is refused: `Damaged`, or `TooLarge`.
fn check_directory<R: Read + Seek>(reader: &mut R, max_entries: usize) -> Result<(), Failure> {
    use std::io::SeekFrom;
    const EOCD: &[u8] = b"PK";
    let length = reader
        .seek(SeekFrom::End(0))
        .map_err(|_| Failure::Damaged)?;
    let window = length.min(22 + 65_535);
    reader
        .seek(SeekFrom::Start(length - window))
        .map_err(|_| Failure::Damaged)?;
    let mut tail = Vec::with_capacity(window as usize);
    reader
        .by_ref()
        .take(window)
        .read_to_end(&mut tail)
        .map_err(|_| Failure::Damaged)?;
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|_| Failure::Damaged)?;
    let mut found = false;
    for at in 0..tail.len().saturating_sub(21) {
        if &tail[at..at + 4] != EOCD {
            continue;
        }
        found = true;
        let entries = u16::from_le_bytes([tail[at + 10], tail[at + 11]]);
        let size = u32::from_le_bytes([tail[at + 12], tail[at + 13], tail[at + 14], tail[at + 15]]);
        let offset =
            u32::from_le_bytes([tail[at + 16], tail[at + 17], tail[at + 18], tail[at + 19]]);
        if entries == u16::MAX
            || size == u32::MAX
            || offset == u32::MAX
            || entries as usize > max_entries
            || size > MAX_DIRECTORY_BYTES
        {
            return Err(Failure::TooLarge);
        }
    }
    if found {
        Ok(())
    } else {
        Err(Failure::Damaged)
    }
}

/// Which office format the file at `path` is, by its content; `None` for anything else, a PDF and a
/// text file included. Reads the zip's directory, not the document, and never more of it than
/// [`check_directory`] allows.
pub(crate) fn kind_of(path: &Path) -> Option<Kind> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).ok()?;
    if magic != ZIP_MAGIC {
        return None;
    }
    // A zip over the limits of a read is still a document: the read says it is too large. So the
    // directory is opened with the wider bound of `MAX_KIND_ENTRIES`, and the parts are not read.
    Package::open(
        BufReader::new(std::fs::File::open(path).ok()?),
        Limits {
            entries: MAX_KIND_ENTRIES,
            ..Limits::default()
        },
    )
    .ok()?
    .kind()
}

/// The text of the document at `path`. `cancelled` is asked while the extraction runs.
pub(crate) fn read(path: &Path, cancelled: impl Fn() -> bool) -> Result<Arc<OfficeText>, String> {
    read_for(path, cancelled, MAX_TIME)
}

/// [`read`] that gives up after `max_time` (at most the usual limit), for a caller with a budget of
/// its own. The extraction goes on in its thread and its text is kept for the next read.
pub(crate) fn read_for(
    path: &Path,
    cancelled: impl Fn() -> bool,
    max_time: Duration,
) -> Result<Arc<OfficeText>, String> {
    read_within(path, cancelled, max_time.min(MAX_TIME), |bytes| {
        extract(&bytes, Limits::default())
    })
}

/// [`read`] with its deadline and its extraction given, so a test can make the work slow.
fn read_within(
    path: &Path,
    cancelled: impl Fn() -> bool,
    max_time: Duration,
    work: impl FnOnce(Vec<u8>) -> Result<OfficeText, Failure> + Send + 'static,
) -> Result<Arc<OfficeText>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_OFFICE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_OFFICE_BYTES {
        return Err(format!(
            "This document is larger than {} MiB, the most that is read.",
            MAX_OFFICE_BYTES / 1024 / 1024
        ));
    }
    let digest = super::files::hash(&bytes);
    if let Some(found) = cached(&digest) {
        return Ok(found);
    }
    let (sender, receiver) = mpsc::channel();
    let thread_digest = digest.clone();
    // Its own thread, so a document that keeps the parser busy costs this read and not the agent:
    // the read gives up at the deadline and the thread ends when the parser does.
    std::thread::Builder::new()
        .name("office-text".into())
        .spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || work(bytes)))
                    .unwrap_or(Err(Failure::Damaged))
                    .map(Arc::new);
            // Kept even when the reader has given up: the next read of the same file is then free.
            if let Ok(text) = &result {
                remember(thread_digest, Arc::clone(text));
            }
            let _ = sender.send(result);
        })
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + max_time;
    let text = loop {
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result.map_err(|failure| failure.message())?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Failure::Damaged.message()),
            Err(mpsc::RecvTimeoutError::Timeout) if cancelled() => return Err("Cancelled".into()),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                return Err(format!(
                    "Reading the document's text took more than {} seconds and was stopped.",
                    max_time.as_secs()
                ))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    Ok(text)
}

fn extract(bytes: &[u8], limits: Limits) -> Result<OfficeText, Failure> {
    if !bytes.starts_with(ZIP_MAGIC) {
        return Err(Failure::NotDocument);
    }
    let mut package = Package::open(Cursor::new(bytes), limits)?;
    let kind = package.kind().ok_or(Failure::NotDocument)?;
    let mut out = Out::new(limits.text);
    let mut sheets = Vec::new();
    match kind {
        Kind::Docx => {
            let xml = package.read("word/document.xml")?.ok_or(Failure::Damaged)?;
            words(&xml, Flavor::Docx, &mut out)?;
        }
        Kind::Odt => {
            let xml = package.read("content.xml")?.ok_or(Failure::Damaged)?;
            words(&xml, Flavor::Odt, &mut out)?;
        }
        Kind::Xlsx => sheets = xlsx(&mut package, &mut out)?,
        Kind::Ods => {
            let xml = package.read("content.xml")?.ok_or(Failure::Damaged)?;
            sheets = ods(&xml, &mut out)?;
        }
    }
    if out.content == 0 {
        return Err(Failure::NoText);
    }
    let truncated = out.truncated;
    let text = super::pdf::tidy(&out.text);
    Ok(OfficeText {
        kind,
        text,
        sheets,
        truncated,
    })
}

/// The lines of the text so far, and whether it reached its limit.
struct Out {
    text: String,
    max: usize,
    truncated: bool,
    /// Lines other than headings: a workbook of empty sheets has headings and no text.
    content: usize,
}

impl Out {
    fn new(max: usize) -> Self {
        Out {
            text: String::new(),
            max,
            truncated: false,
            content: 0,
        }
    }

    /// Add a line; `false` when the limit was reached and the reading should stop.
    fn push(&mut self, line: &str, counts: bool) -> bool {
        if self.truncated {
            return false;
        }
        let room = self.max.saturating_sub(self.text.len() + 1);
        if line.len() > room {
            // The last line is cut where it still fits, so one very long paragraph is not "no text".
            self.truncated = true;
            let mut end = room;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            if end > 0 {
                self.text.push_str(&line[..end]);
                self.text.push('\n');
                if counts && !line[..end].trim().is_empty() {
                    self.content += 1;
                }
            }
            return false;
        }
        self.text.push_str(line);
        self.text.push('\n');
        if counts && !line.trim().is_empty() {
            self.content += 1;
        }
        true
    }

    fn line(&mut self, line: &str) -> bool {
        self.push(line, true)
    }

    fn heading(&mut self, line: &str) -> bool {
        self.push(line, false)
    }
}

// ---------------------------------------------------------------------------------------------
// XML

enum Tok {
    /// The local name of an element (`w:p` is `p`) and its attributes by local name.
    Start(String, Vec<(String, String)>),
    End(String),
    Text(String),
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or_default().to_owned()
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// The character a reference stands for: a character reference or one of the five predefined
/// entities. Any other entity is left out (a document type definition is never followed).
fn reference(reference: &BytesRef) -> Option<char> {
    if let Ok(Some(c)) = reference.resolve_char_ref() {
        return Some(c);
    }
    match &*reference.xml10_content() {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

/// Stream the elements and text of `xml` to `visit`, which returns `false` to stop. A malformed
/// document is `Damaged`.
fn walk(xml: &[u8], mut visit: impl FnMut(Tok) -> bool) -> Result<(), Failure> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|_| Failure::Damaged)?;
        let token = match event {
            Event::Start(start) => {
                let attrs = start
                    .attributes()
                    .flatten()
                    .map(|a| {
                        (
                            local(a.key.as_ref()),
                            a.normalized_value(XmlVersion::Implicit1_0)
                                .map(|v| v.into_owned())
                                .unwrap_or_default(),
                        )
                    })
                    .collect();
                Tok::Start(local(start.name().as_ref()), attrs)
            }
            Event::End(end) => Tok::End(local(end.name().as_ref())),
            Event::Text(text) => Tok::Text(text.xml10_content().into_owned()),
            Event::CData(data) => Tok::Text(data.xml10_content().into_owned()),
            Event::GeneralRef(found) => match reference(&found) {
                Some(c) => Tok::Text(c.to_string()),
                None => continue,
            },
            Event::Eof => return Ok(()),
            _ => continue,
        };
        if !visit(token) {
            return Ok(());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DOCX and ODT

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Docx,
    Odt,
}

#[derive(Default)]
struct Table {
    rows: Vec<String>,
    row: Vec<String>,
    cell: String,
    in_cell: bool,
}

fn flat(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Paragraphs and tables in body order.
fn words(xml: &[u8], flavor: Flavor, out: &mut Out) -> Result<(), Failure> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();
    // Inside an element whose text is not the body's: how deep.
    let mut skipped = 0usize;
    let mut in_text = false;
    let mut alive = true;
    walk(xml, |token| {
        if skipped > 0 {
            match token {
                Tok::Start(..) => skipped += 1,
                Tok::End(_) => skipped -= 1,
                Tok::Text(_) => {}
            }
            return true;
        }
        match token {
            Tok::Start(name, attrs) => {
                let skip = match flavor {
                    // The fallback of an alternate content block repeats the choice before it;
                    // paragraph properties hold tab stops, not tabs.
                    Flavor::Docx => matches!(name.as_str(), "Fallback" | "pPr"),
                    Flavor::Odt => {
                        matches!(name.as_str(), "note" | "annotation" | "tracked-changes")
                    }
                };
                if skip {
                    skipped = 1;
                    return true;
                }
                match (flavor, name.as_str()) {
                    (Flavor::Docx, "p") | (Flavor::Odt, "p" | "h") => {
                        paragraphs.push(String::new())
                    }
                    (Flavor::Docx, "t") => in_text = true,
                    (_, "tab") => {
                        if let Some(p) = paragraphs.last_mut() {
                            p.push('\t');
                        }
                    }
                    (Flavor::Docx, "br" | "cr") | (Flavor::Odt, "line-break") => {
                        if let Some(p) = paragraphs.last_mut() {
                            p.push('\n');
                        }
                    }
                    (Flavor::Docx, "noBreakHyphen") => {
                        if let Some(p) = paragraphs.last_mut() {
                            p.push('-');
                        }
                    }
                    (Flavor::Odt, "s") => {
                        let count = attr(&attrs, "c")
                            .and_then(|c| c.parse::<usize>().ok())
                            .unwrap_or(1)
                            .min(256);
                        if let Some(p) = paragraphs.last_mut() {
                            p.extend(std::iter::repeat_n(' ', count));
                        }
                    }
                    (Flavor::Docx, "tbl") | (Flavor::Odt, "table") => tables.push(Table::default()),
                    (Flavor::Docx, "tr") | (Flavor::Odt, "table-row") => {
                        if let Some(t) = tables.last_mut() {
                            t.row.clear();
                        }
                    }
                    (Flavor::Docx, "tc") | (Flavor::Odt, "table-cell" | "covered-table-cell") => {
                        if let Some(t) = tables.last_mut() {
                            t.cell.clear();
                            t.in_cell = true;
                        }
                    }
                    _ => {}
                }
            }
            Tok::Text(text) => {
                let wanted = match flavor {
                    Flavor::Docx => in_text,
                    Flavor::Odt => true,
                };
                if let (true, Some(p)) = (wanted, paragraphs.last_mut()) {
                    if flavor == Flavor::Odt {
                        // The source's line breaks and indentation are not text in this format.
                        p.push_str(&text.replace(['\n', '\r', '\t'], " "));
                    } else {
                        p.push_str(&text);
                    }
                }
            }
            Tok::End(name) => match (flavor, name.as_str()) {
                (Flavor::Docx, "t") => in_text = false,
                (Flavor::Docx, "p") | (Flavor::Odt, "p" | "h") => {
                    if let Some(text) = paragraphs.pop() {
                        alive = match tables.last_mut().filter(|t| t.in_cell) {
                            Some(table) => {
                                let text = flat(&text);
                                let text = text.trim();
                                if !text.is_empty() {
                                    if !table.cell.is_empty() {
                                        table.cell.push(' ');
                                    }
                                    table.cell.push_str(text);
                                }
                                true
                            }
                            None => out.line(text.trim_end()),
                        };
                    }
                }
                (Flavor::Docx, "tc") | (Flavor::Odt, "table-cell" | "covered-table-cell") => {
                    if let Some(table) = tables.last_mut() {
                        table.row.push(std::mem::take(&mut table.cell));
                        table.in_cell = false;
                    }
                }
                (Flavor::Docx, "tr") | (Flavor::Odt, "table-row") => {
                    if let Some(table) = tables.last_mut() {
                        let row = std::mem::take(&mut table.row);
                        if row.iter().any(|cell| !cell.is_empty()) {
                            table.rows.push(row.join("\t"));
                        }
                    }
                }
                (Flavor::Docx, "tbl") | (Flavor::Odt, "table") => {
                    if let Some(table) = tables.pop() {
                        alive = match tables.last_mut().filter(|t| t.in_cell) {
                            // A table inside a cell is part of that cell's text.
                            Some(outer) => {
                                for row in &table.rows {
                                    if !outer.cell.is_empty() {
                                        outer.cell.push_str("; ");
                                    }
                                    outer.cell.push_str(&row.replace('\t', " | "));
                                }
                                true
                            }
                            None => table.rows.iter().all(|row| out.line(row)),
                        };
                    }
                }
                _ => {}
            },
        }
        alive
    })
}

// ---------------------------------------------------------------------------------------------
// XLSX

/// The column of a cell reference such as `B3`, from 0.
fn column_of(reference: &str) -> Option<usize> {
    let letters: Vec<u8> = reference
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .collect();
    if letters.is_empty() {
        return None;
    }
    let mut column = 0usize;
    for letter in letters {
        column = column
            .checked_mul(26)?
            .checked_add((letter.to_ascii_uppercase() - b'A') as usize + 1)?;
    }
    column.checked_sub(1).filter(|c| *c < MAX_XLSX_COLUMNS)
}

/// A part name relative to `xl/`, or `None` when it points outside that folder.
fn workbook_part(target: &str) -> Option<String> {
    let joined = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None => format!("xl/{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    let name = parts.join("/");
    name.starts_with("xl/").then_some(name)
}

fn xlsx<R: Read + Seek>(package: &mut Package<R>, out: &mut Out) -> Result<Vec<String>, Failure> {
    let workbook = package.read("xl/workbook.xml")?.ok_or(Failure::Damaged)?;
    let mut sheets: Vec<(String, Option<String>)> = Vec::new();
    walk(&workbook, |token| {
        if let Tok::Start(name, attrs) = token {
            if name == "sheet" {
                let title = attr(&attrs, "name").unwrap_or_default().to_owned();
                sheets.push((title, attr(&attrs, "id").map(str::to_owned)));
            }
        }
        true
    })?;
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels) = package.read("xl/_rels/workbook.xml.rels")? {
        walk(&rels, |token| {
            if let Tok::Start(name, attrs) = token {
                if name == "Relationship" && attr(&attrs, "TargetMode") != Some("External") {
                    if let (Some(id), Some(target)) = (attr(&attrs, "Id"), attr(&attrs, "Target")) {
                        targets.insert(id.to_owned(), target.to_owned());
                    }
                }
            }
            true
        })?;
    }
    let shared = match package.read("xl/sharedStrings.xml")? {
        Some(xml) => shared_strings(&xml)?,
        None => Vec::new(),
    };
    let mut names = Vec::new();
    for (index, (title, id)) in sheets.iter().enumerate() {
        names.push(title.clone());
        if !out.heading(&format!("## Sheet: {title}")) {
            break;
        }
        let part = match id {
            Some(id) => targets.get(id).and_then(|target| workbook_part(target)),
            None => None,
        }
        .or_else(|| {
            targets
                .is_empty()
                .then(|| format!("xl/worksheets/sheet{}.xml", index + 1))
        });
        let Some(part) = part else { continue };
        let Some(xml) = package.read(&part)? else {
            continue;
        };
        if !sheet_rows(&xml, &shared, out)? {
            break;
        }
    }
    Ok(names)
}

/// The strings of `sharedStrings.xml`, a phonetic guide left out.
fn shared_strings(xml: &[u8]) -> Result<Vec<String>, Failure> {
    let mut strings = Vec::new();
    let mut current: Option<String> = None;
    let mut in_text = false;
    let mut in_phonetic = false;
    walk(xml, |token| {
        match token {
            Tok::Start(name, _) => match name.as_str() {
                "si" => current = Some(String::new()),
                "rPh" => in_phonetic = true,
                "t" => in_text = true,
                _ => {}
            },
            Tok::Text(text) => {
                if let (true, false, Some(current)) = (in_text, in_phonetic, current.as_mut()) {
                    current.push_str(&text);
                }
            }
            Tok::End(name) => match name.as_str() {
                "t" => in_text = false,
                "rPh" => in_phonetic = false,
                "si" => strings.push(current.take().unwrap_or_default()),
                _ => {}
            },
        }
        true
    })?;
    Ok(strings)
}

/// One worksheet's rows; `false` when the text reached its limit.
fn sheet_rows(xml: &[u8], shared: &[String], out: &mut Out) -> Result<bool, Failure> {
    let mut cells: Vec<String> = Vec::new();
    let mut next = 0usize;
    let mut column = 0usize;
    let mut kind = String::new();
    let mut value = String::new();
    let mut inline = String::new();
    let (mut in_value, mut in_inline, mut in_text, mut in_phonetic) = (false, false, false, false);
    let mut alive = true;
    walk(xml, |token| {
        match token {
            Tok::Start(name, attrs) => match name.as_str() {
                "row" => {
                    cells.clear();
                    next = 0;
                }
                "c" => {
                    column = attr(&attrs, "r").and_then(column_of).unwrap_or(next);
                    kind = attr(&attrs, "t").unwrap_or_default().to_owned();
                    value.clear();
                    inline.clear();
                }
                "v" => in_value = true,
                "is" => in_inline = true,
                "rPh" => in_phonetic = true,
                "t" if in_inline => in_text = true,
                _ => {}
            },
            Tok::Text(text) => {
                if in_value {
                    value.push_str(&text);
                } else if in_text && !in_phonetic {
                    inline.push_str(&text);
                }
            }
            Tok::End(name) => match name.as_str() {
                "v" => in_value = false,
                "is" => in_inline = false,
                "rPh" => in_phonetic = false,
                "t" => in_text = false,
                "c" => {
                    let shown = match kind.as_str() {
                        "s" => value
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i))
                            .cloned()
                            .unwrap_or_default(),
                        "b" if value.trim().is_empty() => String::new(),
                        "b" if value.trim() == "1" => "TRUE".to_owned(),
                        "b" => "FALSE".to_owned(),
                        _ if value.is_empty() => inline.clone(),
                        _ => value.clone(),
                    };
                    let shown = flat(&shown);
                    if !shown.is_empty() && column < MAX_XLSX_COLUMNS {
                        if cells.len() <= column {
                            cells.resize(column + 1, String::new());
                        }
                        cells[column] = shown;
                    }
                    next = column + 1;
                }
                "row" => {
                    while cells.last().is_some_and(String::is_empty) {
                        cells.pop();
                    }
                    if !cells.is_empty() {
                        alive = out.line(&cells.join("\t"));
                    }
                }
                _ => {}
            },
        }
        alive
    })?;
    Ok(alive)
}

// ---------------------------------------------------------------------------------------------
// ODS

fn repeated(attrs: &[(String, String)], key: &str) -> usize {
    attr(attrs, key)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1)
}

/// The sheets of an OpenDocument spreadsheet's `content.xml`.
fn ods(xml: &[u8], out: &mut Out) -> Result<Vec<String>, Failure> {
    let mut sheets: Vec<String> = Vec::new();
    let mut skipped = 0usize;
    let mut rows = 0usize;
    let mut row: Vec<String> = Vec::new();
    let mut row_repeat = 1usize;
    let mut column = 0usize;
    let mut column_repeat = 1usize;
    let mut value: Option<String> = None;
    let mut cell = String::new();
    let mut paragraph: Option<String> = None;
    let mut in_cell = false;
    let mut alive = true;
    walk(xml, |token| {
        if skipped > 0 {
            match token {
                Tok::Start(..) => skipped += 1,
                Tok::End(_) => skipped -= 1,
                Tok::Text(_) => {}
            }
            return true;
        }
        match token {
            Tok::Start(name, attrs) => match name.as_str() {
                // A cell's comment and a table inside a cell are not the cell's value.
                "annotation" | "sub-table" | "tracked-changes" => skipped = 1,
                "table" => {
                    let title = attr(&attrs, "name").unwrap_or_default().to_owned();
                    alive = out.heading(&format!("## Sheet: {title}"));
                    sheets.push(title);
                    rows = 0;
                }
                "table-row" => {
                    row.clear();
                    column = 0;
                    row_repeat = repeated(&attrs, "number-rows-repeated");
                }
                "table-cell" | "covered-table-cell" => {
                    in_cell = true;
                    cell.clear();
                    column_repeat = repeated(&attrs, "number-columns-repeated");
                    value = match attr(&attrs, "value-type") {
                        Some("float" | "percentage" | "currency") => {
                            attr(&attrs, "value").map(str::to_owned)
                        }
                        Some("boolean") => attr(&attrs, "boolean-value").map(|b| b.to_uppercase()),
                        Some("date") => attr(&attrs, "date-value").map(str::to_owned),
                        Some("time") => attr(&attrs, "time-value").map(str::to_owned),
                        _ => attr(&attrs, "string-value").map(str::to_owned),
                    };
                }
                "p" | "h" if in_cell => paragraph = Some(String::new()),
                "s" | "tab" | "line-break" => {
                    if let Some(p) = paragraph.as_mut() {
                        let count = if name == "s" {
                            attr(&attrs, "c")
                                .and_then(|c| c.parse::<usize>().ok())
                                .unwrap_or(1)
                                .min(256)
                        } else {
                            1
                        };
                        p.extend(std::iter::repeat_n(' ', count));
                    }
                }
                _ => {}
            },
            Tok::Text(text) => {
                if let Some(p) = paragraph.as_mut() {
                    p.push_str(&flat(&text));
                }
            }
            Tok::End(name) => match name.as_str() {
                "p" | "h" => {
                    if let Some(p) = paragraph.take() {
                        let p = p.trim();
                        if !p.is_empty() {
                            if !cell.is_empty() {
                                cell.push(' ');
                            }
                            cell.push_str(p);
                        }
                    }
                }
                "table-cell" | "covered-table-cell" => {
                    in_cell = false;
                    let shown = flat(&value.take().unwrap_or_else(|| std::mem::take(&mut cell)));
                    if !shown.is_empty() {
                        for at in
                            column..column.saturating_add(column_repeat).min(MAX_SHEET_COLUMNS)
                        {
                            if row.len() <= at {
                                row.resize(at + 1, String::new());
                            }
                            row[at] = shown.clone();
                        }
                    }
                    column = column.saturating_add(column_repeat);
                }
                "table-row" => {
                    while row.last().is_some_and(String::is_empty) {
                        row.pop();
                    }
                    if !row.is_empty() && rows < MAX_SHEET_ROWS {
                        let line = row.join("\t");
                        for _ in 0..row_repeat.min(MAX_SHEET_ROWS - rows) {
                            rows += 1;
                            if !out.line(&line) {
                                alive = false;
                                break;
                            }
                        }
                    }
                }
                _ => {}
            },
        }
        alive
    })?;
    Ok(sheets)
}

// ---------------------------------------------------------------------------------------------
// The texts kept for paging

type Cache = Mutex<VecDeque<(String, Arc<OfficeText>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn cached(digest: &str) -> Option<Arc<OfficeText>> {
    let mut entries = cache().lock().unwrap_or_else(|e| e.into_inner());
    let at = entries.iter().position(|(key, _)| key == digest)?;
    let entry = entries.remove(at)?;
    let text = Arc::clone(&entry.1);
    entries.push_back(entry);
    Some(text)
}

fn remember(digest: String, text: Arc<OfficeText>) {
    if text.text.len() > MAX_CACHED_TEXT {
        return;
    }
    let mut entries = cache().lock().unwrap_or_else(|e| e.into_inner());
    entries.push_back((digest, text));
    while entries.len() > CACHED
        || entries
            .iter()
            .map(|(_, text)| text.text.len())
            .sum::<usize>()
            > MAX_CACHED_TEXT
    {
        entries.pop_front();
    }
}

/// A zip of the given parts for tests, each stored.
#[cfg(test)]
pub(crate) fn sample_zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in parts {
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// A small valid DOCX for tests: one paragraph per entry.
#[cfg(test)]
pub(crate) fn sample_docx(paragraphs: &[&str]) -> Vec<u8> {
    let body: String = paragraphs
        .iter()
        .map(|text| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
        .collect();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}</w:body></w:document>"
    );
    sample_zip(&[("word/document.xml", xml.as_bytes())])
}

#[cfg(test)]
#[path = "office_tests.rs"]
mod tests;
