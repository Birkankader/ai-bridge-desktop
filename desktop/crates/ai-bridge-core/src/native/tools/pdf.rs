//! The text of a PDF, for `read_file` and for a PDF attached to a message. A model reads text on any
//! provider, so the text layer is taken out here instead of sending the document to the model. A
//! scanned page is an image with no text layer; it reads as such, there is no OCR.
//!
//! A PDF comes from anywhere, so reading one is bounded: its size, the time the extraction may take
//! and a panic in the parser, which ends only this read.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The largest PDF read.
pub(crate) const MAX_PDF_BYTES: usize = 64 * 1024 * 1024;
/// How long the extraction of one PDF may take.
const MAX_TIME: Duration = Duration::from_secs(60);
/// The texts kept for a model that pages through the same PDF, newest last.
const CACHED: usize = 4;
const MAX_CACHED_TEXT: usize = 32 * 1024 * 1024;

/// The text of one PDF: every page under a `--- Page n of N ---` line.
pub(crate) struct PdfText {
    pub text: String,
    pub pages: usize,
    /// Pages with no text: scanned, or drawn as images.
    pub empty: Vec<usize>,
    /// Pages the parser could not read.
    pub failed: Vec<usize>,
}

impl PdfText {
    /// What the model should know about the pages that gave no text, if any.
    pub(crate) fn notice(&self) -> Option<String> {
        if self.pages > 0 && self.empty.len() == self.pages {
            return Some(
                "This PDF has no text layer: its pages are probably scanned images, which cannot be read as text.".into(),
            );
        }
        let mut notes = Vec::new();
        if !self.empty.is_empty() {
            notes.push(format!(
                "Pages with no text (probably scanned images): {}.",
                list(&self.empty)
            ));
        }
        if !self.failed.is_empty() {
            notes.push(format!(
                "Pages that could not be read: {}.",
                list(&self.failed)
            ));
        }
        (!notes.is_empty()).then(|| notes.join(" "))
    }
}

fn list(pages: &[usize]) -> String {
    let shown: Vec<String> = pages.iter().take(20).map(usize::to_string).collect();
    let more = pages.len().saturating_sub(shown.len());
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// Whether the file is a PDF by its content, not its name: the `%PDF-` header, which the format
/// allows anywhere in the first 1024 bytes.
pub(crate) fn is_pdf(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::with_capacity(1024);
    if file.take(1024).read_to_end(&mut head).is_err() {
        return false;
    }
    head.windows(5).any(|window| window == b"%PDF-")
}

/// The text of the PDF at `path`. `cancelled` is asked while the extraction runs.
pub(crate) fn read(path: &Path, cancelled: impl Fn() -> bool) -> Result<Arc<PdfText>, String> {
    read_for(path, cancelled, MAX_TIME)
}

/// [`read`] that gives up after `max_time` (at most the usual limit), for a caller with a budget of
/// its own. The extraction goes on in its thread and its text is kept for the next read.
pub(crate) fn read_for(
    path: &Path,
    cancelled: impl Fn() -> bool,
    max_time: Duration,
) -> Result<Arc<PdfText>, String> {
    let max_time = max_time.min(MAX_TIME);
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_PDF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PDF_BYTES {
        return Err(format!(
            "This PDF is larger than {} MiB, the most that is read.",
            MAX_PDF_BYTES / 1024 / 1024
        ));
    }
    let digest = super::files::hash(&bytes);
    if let Some(found) = cached(&digest) {
        return Ok(found);
    }
    let (sender, receiver) = mpsc::channel();
    let thread_digest = digest.clone();
    // Its own thread, so a PDF that keeps the parser busy costs this read and not the agent: the
    // read gives up at the deadline and the thread ends when the parser does.
    std::thread::Builder::new()
        .name("pdf-text".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(move || extract(&bytes))
                .unwrap_or_else(|_| Err("The PDF could not be read.".into()))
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
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(result) => break result?,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("The PDF could not be read.".into())
            }
            Err(mpsc::RecvTimeoutError::Timeout) if cancelled() => return Err("Cancelled".into()),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                return Err(format!(
                    "Reading the PDF's text took more than {} seconds and was stopped.",
                    max_time.as_secs()
                ))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    Ok(text)
}

fn extract(bytes: &[u8]) -> Result<PdfText, String> {
    let mut document = pdf_extract::Document::load_mem(bytes)
        .map_err(|e| format!("The PDF could not be read: {e}"))?;
    // A PDF that only restricts printing or copying opens with the empty password.
    if document.is_encrypted() && document.decrypt("").is_err() {
        return Err("This PDF is protected by a password, so its text cannot be read.".into());
    }
    let numbers: Vec<u32> = document.get_pages().keys().copied().collect();
    let pages = numbers.len();
    let mut result = PdfText {
        text: String::new(),
        pages,
        empty: vec![],
        failed: vec![],
    };
    for (index, number) in numbers.into_iter().enumerate() {
        let shown = index + 1;
        let mut raw = String::new();
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut output = pdf_extract::PlainTextOutput::new(&mut raw);
            pdf_extract::output_doc_page(&document, &mut output, number)
        }));
        if !result.text.is_empty() {
            result.text.push('\n');
        }
        result
            .text
            .push_str(&format!("--- Page {shown} of {pages} ---\n"));
        match read {
            Ok(Ok(())) => {
                let text = tidy(&raw);
                if text.is_empty() {
                    result.empty.push(shown);
                    result.text.push_str("[no text on this page]\n");
                } else {
                    result.text.push_str(&text);
                    result.text.push('\n');
                }
            }
            _ => {
                result.failed.push(shown);
                result.text.push_str("[this page could not be read]\n");
            }
        }
    }
    Ok(result)
}

/// The page's text as lines: no control characters but tabs, no trailing spaces, at most one blank
/// line in a row and none at either end.
pub(super) fn tidy(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut blank = false;
    for line in raw.split(['\n', '\r']) {
        let line: String = line
            .chars()
            .filter(|c| *c == '\t' || !c.is_control())
            .collect();
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if blank {
            out.push('\n');
            blank = false;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

type Cache = Mutex<VecDeque<(String, Arc<PdfText>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn cached(digest: &str) -> Option<Arc<PdfText>> {
    let mut entries = cache().lock().unwrap_or_else(|e| e.into_inner());
    let at = entries.iter().position(|(key, _)| key == digest)?;
    let entry = entries.remove(at)?;
    let text = Arc::clone(&entry.1);
    entries.push_back(entry);
    Some(text)
}

fn remember(digest: String, text: Arc<PdfText>) {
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

/// A small valid PDF for tests: one page per entry, a line of Helvetica text each, or an empty page
/// for `None`.
#[cfg(test)]
pub(crate) fn sample(pages: &[Option<&str>]) -> Vec<u8> {
    let count = pages.len();
    let kids: Vec<String> = (0..count).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {count} >>",
            kids.join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
    ];
    for (i, page) in pages.iter().enumerate() {
        let content = page.map_or(String::new(), |text| {
            format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET")
        });
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + i * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len() + 1
        ));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
