//! A plain document as a PDF: a title, a few labelled facts under it, and sections of entries
//! (an author line, a line of details, a text). Written for exporting a pull request's comments;
//! nothing in it knows about Bitbucket.
//!
//! The words come from the caller already in the user's language, and the PDF is laid out here:
//! A4 pages, lines broken at spaces to fit, a page number at the foot. The fonts are the system's
//! (see [`font`]), so the text is selectable and every Turkish letter shows.
//!
//! No crate writes the file: PDF objects are a few dictionaries and streams, and the only parsing
//! needed, of the TrueType font, is `ttf-parser`'s, already built into the app for `pdf-extract`.

pub mod font;

use font::{Face, Fonts, Subset, TURKISH_DIFFERENCES};
use serde::Deserialize;
use std::fmt::Write as _;

/// The most text one export may carry, all fields together.
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub title: String,
    #[serde(default)]
    pub facts: Vec<Fact>,
    #[serde(default)]
    pub sections: Vec<Section>,
    /// The page number at each page's foot, with `{page}` and `{pages}` in it.
    #[serde(default)]
    pub page_label: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Section {
    pub heading: String,
    #[serde(default)]
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    /// Who wrote it, on the first line in bold.
    pub author: String,
    /// What else is known (a date, a file and line, a severity), joined by " · " under it.
    #[serde(default)]
    pub details: Vec<String>,
    pub text: String,
    /// How deep a reply sits under the comment it answers; 0 for a comment.
    #[serde(default)]
    pub depth: u8,
}

impl Document {
    /// The bytes of every field, to refuse an export too large to lay out.
    pub fn text_bytes(&self) -> usize {
        self.title.len()
            + self.page_label.as_ref().map_or(0, String::len)
            + self
                .facts
                .iter()
                .map(|f| f.label.len() + f.value.len())
                .sum::<usize>()
            + self
                .sections
                .iter()
                .map(|s| {
                    s.heading.len()
                        + s.items
                            .iter()
                            .map(|i| {
                                i.author.len()
                                    + i.text.len()
                                    + i.details.iter().map(String::len).sum::<usize>()
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
    }
}

const PAGE_WIDTH: f32 = 595.28;
const PAGE_HEIGHT: f32 = 841.89;
const MARGIN: f32 = 54.0;
const TOP: f32 = PAGE_HEIGHT - MARGIN;
const BOTTOM: f32 = MARGIN + 14.0;
const WIDTH: f32 = PAGE_WIDTH - 2.0 * MARGIN;
const INDENT: f32 = 16.0;

const INK: Color = Color(0.11, 0.12, 0.14);
const MUTED: Color = Color(0.42, 0.44, 0.48);
const RULE: Color = Color(0.85, 0.86, 0.88);
const ACCENT: Color = Color(0.16, 0.36, 0.78);

#[derive(Clone, Copy, PartialEq)]
struct Color(f32, f32, f32);

#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Regular,
    Bold,
}

/// One line of text where it is drawn.
struct Run {
    weight: Weight,
    size: f32,
    color: Color,
    x: f32,
    y: f32,
    text: String,
}

/// A thin line across, or down at a reply's side.
struct Line {
    color: Color,
    from: (f32, f32),
    to: (f32, f32),
}

#[derive(Default)]
struct Page {
    runs: Vec<Run>,
    lines: Vec<Line>,
}

struct Layout<'a> {
    fonts: &'a mut Fonts,
    pages: Vec<Page>,
    y: f32,
}

impl<'a> Layout<'a> {
    fn new(fonts: &'a mut Fonts) -> Self {
        Layout {
            fonts,
            pages: vec![Page::default()],
            y: TOP,
        }
    }

    fn face(&mut self, weight: Weight) -> &mut Face {
        match weight {
            Weight::Regular => &mut self.fonts.regular,
            Weight::Bold => &mut self.fonts.bold,
        }
    }

    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().expect("there is always a page")
    }

    fn new_page(&mut self) {
        self.pages.push(Page::default());
        self.y = TOP;
    }

    /// A new page unless `height` still fits on this one.
    fn room(&mut self, height: f32) {
        if self.y - height < BOTTOM && self.y < TOP {
            self.new_page();
        }
    }

    /// `text` broken into lines of at most `width` points, each paragraph on its own lines.
    fn wrap(&mut self, text: &str, weight: Weight, size: f32, width: f32) -> Vec<String> {
        let face = self.face(weight);
        let mut lines = Vec::new();
        for paragraph in clean(text).split('\n') {
            let mut line = String::new();
            for word in split_keeping_spaces(paragraph) {
                let candidate = format!("{line}{word}");
                if face.width(candidate.trim_end(), size) <= width {
                    line = candidate;
                    continue;
                }
                if !line.trim().is_empty() {
                    lines.push(line.trim_end().to_owned());
                    line = String::new();
                }
                let word = if line.is_empty() {
                    word.trim_start()
                } else {
                    word
                };
                // A word wider than the line is cut where it no longer fits.
                for c in word.chars() {
                    let candidate = format!("{line}{c}");
                    if face.width(&candidate, size) > width && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                    }
                    line.push(c);
                }
            }
            lines.push(line.trim_end().to_owned());
        }
        lines
    }

    fn text(&mut self, text: String, weight: Weight, size: f32, color: Color, x: f32) {
        let y = self.y - size;
        self.page().runs.push(Run {
            weight,
            size,
            color,
            x,
            y,
            text,
        });
    }

    /// Lines of text, one under another, onto new pages as they fill.
    fn paragraph(&mut self, lines: Vec<String>, weight: Weight, size: f32, color: Color, x: f32) {
        let leading = size * 1.38;
        for line in lines {
            self.room(leading);
            self.text(line, weight, size, color, x);
            self.y -= leading;
        }
    }

    fn rule(&mut self, color: Color, x: f32) {
        let y = self.y;
        self.page().lines.push(Line {
            color,
            from: (x, y),
            to: (MARGIN + WIDTH, y),
        });
    }

    fn document(&mut self, document: &Document) {
        let title = self.wrap(&document.title, Weight::Bold, 17.0, WIDTH);
        self.paragraph(title, Weight::Bold, 17.0, INK, MARGIN);
        self.y -= 6.0;

        let label_width = document
            .facts
            .iter()
            .map(|fact| self.face(Weight::Bold).width(&clean(&fact.label), 9.5))
            .fold(0.0f32, f32::max)
            .min(170.0)
            + 12.0;
        for fact in &document.facts {
            let label = self.wrap(&fact.label, Weight::Bold, 9.5, label_width - 12.0);
            let value = self.wrap(&fact.value, Weight::Regular, 9.5, WIDTH - label_width);
            let rows = label.len().max(value.len());
            self.room(rows as f32 * 13.0);
            let top = self.y;
            self.paragraph(label, Weight::Bold, 9.5, MUTED, MARGIN);
            let after_label = self.y;
            self.y = top;
            self.paragraph(value, Weight::Regular, 9.5, INK, MARGIN + label_width);
            self.y = self.y.min(after_label);
        }
        self.y -= 8.0;
        self.rule(RULE, MARGIN);
        self.y -= 16.0;

        for section in &document.sections {
            self.room(15.0 * 1.38 + 60.0);
            let heading = self.wrap(&section.heading, Weight::Bold, 13.0, WIDTH);
            self.paragraph(heading, Weight::Bold, 13.0, ACCENT, MARGIN);
            self.y -= 6.0;
            for item in &section.items {
                self.item(item);
            }
            self.y -= 10.0;
        }
    }

    fn item(&mut self, item: &Item) {
        let depth = f32::from(item.depth.min(4));
        let x = MARGIN + depth * INDENT;
        let width = WIDTH - depth * INDENT;
        let author = self.wrap(&item.author, Weight::Bold, 10.0, width);
        let details = item
            .details
            .iter()
            .map(|detail| clean(detail))
            .filter(|detail| !detail.trim().is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let details = if details.is_empty() {
            Vec::new()
        } else {
            self.wrap(&details, Weight::Regular, 8.5, width)
        };
        let body = self.wrap(&item.text, Weight::Regular, 10.5, width);
        // The author, the details and the first lines of the text stay together.
        let head = author.len() as f32 * 13.8
            + details.len() as f32 * 11.7
            + body.len().min(2) as f32 * 14.5
            + 4.0;
        self.room(head);
        let page = self.pages.len();
        let top = self.y + 2.0;
        self.paragraph(author, Weight::Bold, 10.0, INK, x);
        self.paragraph(details, Weight::Regular, 8.5, MUTED, x);
        self.y -= 3.0;
        self.paragraph(body, Weight::Regular, 10.5, INK, x);
        if depth > 0.0 && self.pages.len() == page {
            let bottom = self.y + 4.0;
            self.page().lines.push(Line {
                color: RULE,
                from: (x - 8.0, top),
                to: (x - 8.0, bottom),
            });
        }
        self.y -= 5.0;
        self.rule(RULE, x);
        self.y -= 9.0;
    }

    fn footers(&mut self, label: Option<&str>) {
        let Some(label) = label.filter(|label| !label.trim().is_empty()) else {
            return;
        };
        let pages = self.pages.len();
        for index in 0..pages {
            let text = clean(label)
                .replace("{page}", &(index + 1).to_string())
                .replace("{pages}", &pages.to_string());
            let width = self.face(Weight::Regular).width(&text, 8.5);
            self.pages[index].runs.push(Run {
                weight: Weight::Regular,
                size: 8.5,
                color: MUTED,
                x: (PAGE_WIDTH - width) / 2.0,
                y: MARGIN - 18.0,
                text,
            });
        }
    }
}

/// Text as one line of a PDF can show it: no control characters, tabs as spaces, `\r\n` as `\n`.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter_map(|c| match c {
            '\t' => Some(' '),
            '\n' => Some('\n'),
            '\r' => Some('\n'),
            c if c.is_control() => None,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{FEFF}' => None,
            c => Some(c),
        })
        .collect::<String>()
        .replace('\t', "    ")
}

/// A paragraph cut after each run of spaces, so a line can break there and keep its spacing.
fn split_keeping_spaces(paragraph: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (at, c) in paragraph.char_indices() {
        if c == ' ' {
            in_space = true;
        } else if in_space {
            words.push(&paragraph[start..at]);
            start = at;
            in_space = false;
        }
    }
    words.push(&paragraph[start..]);
    words
}

/// The document as a PDF file.
pub fn render(document: &Document, fonts: &mut Fonts) -> Vec<u8> {
    let mut layout = Layout::new(fonts);
    layout.document(document);
    layout.footers(document.page_label.as_deref());
    let pages = std::mem::take(&mut layout.pages);
    for page in &pages {
        for run in &page.runs {
            layout.face(run.weight).note(&run.text);
        }
    }
    write(&pages, fonts, &document.title)
}

struct Writer {
    bytes: Vec<u8>,
    offsets: Vec<usize>,
}

impl Writer {
    /// Reserves an object number, written later with [`Writer::object`].
    fn reserve(&mut self) -> usize {
        self.offsets.push(0);
        self.offsets.len()
    }

    fn object(&mut self, number: usize, body: &[u8]) {
        self.offsets[number - 1] = self.bytes.len();
        self.bytes
            .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(body);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    fn stream(&mut self, number: usize, dictionary: &str, data: &[u8]) {
        let mut body = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.object(number, &body);
    }
}

/// A PDF text string: UTF-16 with its byte order mark, in hex.
fn text_string(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

fn number(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".into()
    } else {
        text.to_owned()
    }
}

/// Writes one face's font objects and answers its font dictionary's number and, for an embedded
/// face, its subset.
fn write_face(writer: &mut Writer, face: &Face, tag: &str) -> (usize, Option<Subset>) {
    match face {
        Face::Standard { bold } => {
            let number = writer.reserve();
            let differences = TURKISH_DIFFERENCES
                .iter()
                .map(|(code, name)| format!("{code} /{name}"))
                .collect::<Vec<_>>()
                .join(" ");
            let base = if *bold { "Helvetica-Bold" } else { "Helvetica" };
            writer.object(
                number,
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [{differences}] >> >>"
                )
                .as_bytes(),
            );
            (number, None)
        }
        Face::TrueType(font) => {
            let subset = font.subset();
            let name = format!("{tag}+{}", font.postscript_name());
            let file = writer.reserve();
            writer.stream(
                file,
                &format!("/Length1 {}", subset.file.len()),
                &subset.file,
            );
            let scale = |value: i16| number(f32::from(value) * 1000.0 / subset.units_per_em);
            let descriptor = writer.reserve();
            writer.object(
                descriptor,
                format!(
                    "<< /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file} 0 R >>",
                    scale(subset.bbox[0]),
                    scale(subset.bbox[1]),
                    scale(subset.bbox[2]),
                    scale(subset.bbox[3]),
                    scale(subset.ascent),
                    scale(subset.descent),
                    scale(subset.cap_height),
                )
                .as_bytes(),
            );
            let widths = subset
                .widths
                .iter()
                .map(|w| number(*w))
                .collect::<Vec<_>>()
                .join(" ");
            let cid = writer.reserve();
            writer.object(
                cid,
                format!(
                    "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /CIDToGIDMap /Identity /DW 1000 /W [0 [{widths}]] >>"
                )
                .as_bytes(),
            );
            let unicode = writer.reserve();
            writer.stream(unicode, "", to_unicode(&subset).as_bytes());
            let font_number = writer.reserve();
            writer.object(
                font_number,
                format!(
                    "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {unicode} 0 R >>"
                )
                .as_bytes(),
            );
            (font_number, Some(subset))
        }
    }
}

/// The map from the subset's glyphs back to their characters, so the text can be copied and found.
fn to_unicode(subset: &Subset) -> String {
    let mut map = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let pairs: Vec<(usize, char)> = subset
        .chars
        .iter()
        .enumerate()
        .filter_map(|(id, c)| c.map(|c| (id, c)))
        .collect();
    for chunk in pairs.chunks(100) {
        let _ = writeln!(map, "{} beginbfchar", chunk.len());
        for (id, c) in chunk {
            let mut units = [0u16; 2];
            let hex: String = c
                .encode_utf16(&mut units)
                .iter()
                .map(|unit| format!("{unit:04X}"))
                .collect();
            let _ = writeln!(map, "<{id:04X}> <{hex}>");
        }
        map.push_str("endbfchar\n");
    }
    map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    map
}

fn write(pages: &[Page], fonts: &mut Fonts, title: &str) -> Vec<u8> {
    let mut writer = Writer {
        bytes: b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec(),
        offsets: Vec::new(),
    };
    let catalog = writer.reserve();
    let page_tree = writer.reserve();
    let (regular, regular_subset) = write_face(&mut writer, &fonts.regular, "AIBRGR");
    let (bold, bold_subset) = write_face(&mut writer, &fonts.bold, "AIBRGB");

    let mut kids = Vec::new();
    for page in pages {
        let mut content = String::new();
        for line in &page.lines {
            let Color(r, g, b) = line.color;
            let _ = writeln!(
                content,
                "{} {} {} RG 0.6 w {} {} m {} {} l S",
                number(r),
                number(g),
                number(b),
                number(line.from.0),
                number(line.from.1),
                number(line.to.0),
                number(line.to.1)
            );
        }
        for run in &page.runs {
            if run.text.is_empty() {
                continue;
            }
            let (font, subset) = match run.weight {
                Weight::Regular => ("F1", regular_subset.as_ref()),
                Weight::Bold => ("F2", bold_subset.as_ref()),
            };
            let face = match run.weight {
                Weight::Regular => &mut fonts.regular,
                Weight::Bold => &mut fonts.bold,
            };
            let Color(r, g, b) = run.color;
            let _ = writeln!(
                content,
                "BT\n/{font} {} Tf\n{} {} {} rg\n1 0 0 1 {} {} Tm\n{} Tj\nET",
                number(run.size),
                number(r),
                number(g),
                number(b),
                number(run.x),
                number(run.y),
                face.encode(&run.text, subset)
            );
        }
        let stream = writer.reserve();
        writer.stream(stream, "", content.as_bytes());
        let page_number = writer.reserve();
        writer.object(
            page_number,
            format!(
                "<< /Type /Page /Parent {page_tree} 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 {regular} 0 R /F2 {bold} 0 R >> >> /Contents {stream} 0 R >>",
                number(PAGE_WIDTH),
                number(PAGE_HEIGHT)
            )
            .as_bytes(),
        );
        kids.push(format!("{page_number} 0 R"));
    }
    writer.object(
        page_tree,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            kids.len()
        )
        .as_bytes(),
    );
    writer.object(
        catalog,
        format!("<< /Type /Catalog /Pages {page_tree} 0 R >>").as_bytes(),
    );
    let info = writer.reserve();
    writer.object(
        info,
        format!(
            "<< /Title {} /Producer {} >>",
            text_string(title),
            text_string("AI Bridge")
        )
        .as_bytes(),
    );

    let xref = writer.bytes.len();
    let mut table = format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        writer.offsets.len() + 1
    );
    for offset in &writer.offsets {
        let _ = writeln!(table, "{offset:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        writer.offsets.len() + 1
    );
    writer.bytes.extend_from_slice(table.as_bytes());
    writer.bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURKISH: &str = "Çalışma ağacı değişti: İşlem şimdi ĞÜŞÖÇ ğüşöçı";

    fn document(items: usize, text: &str) -> Document {
        Document {
            title: "Ödeme akışında İş Kuralı düzeltmesi".into(),
            facts: vec![
                Fact {
                    label: "Proje / depo".into(),
                    value: "PAY/ödeme-servisi #42".into(),
                },
                Fact {
                    label: "Dallar".into(),
                    value: "feature/şube-ğ → main".into(),
                },
            ],
            sections: vec![Section {
                heading: "Bitbucket yorumları".into(),
                items: (0..items)
                    .map(|index| Item {
                        author: "Ayşe Yılmaz".into(),
                        details: vec![
                            "23.11.2026 14:05".into(),
                            "src/ödeme.rs:12".into(),
                            "Ciddiyet: Önemli".into(),
                        ],
                        text: format!("{index}. {text}"),
                        depth: (index % 2) as u8,
                    })
                    .collect(),
            }],
            page_label: Some("Sayfa {page} / {pages}".into()),
        }
    }

    fn extracted(bytes: &[u8]) -> String {
        pdf_extract::extract_text_from_mem(bytes).expect("the PDF reads back")
    }

    /// Text extraction may break lines and add spaces, so compare without white space.
    fn squeezed(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn helvetica_writes_every_turkish_letter() {
        let bytes = render(&document(2, TURKISH), &mut Fonts::standard());
        assert!(bytes.starts_with(b"%PDF-1.7"));
        let text = squeezed(&extracted(&bytes));
        assert!(text.contains(&squeezed(TURKISH)), "{text}");
        assert!(
            text.contains(&squeezed("Ödeme akışında İş Kuralı")),
            "{text}"
        );
        assert!(text.contains(&squeezed("Ayşe Yılmaz")), "{text}");
    }

    #[test]
    fn a_system_font_is_embedded_and_reads_back_as_the_same_text() {
        let mut fonts = Fonts::system();
        if matches!(fonts.regular, Face::Standard { .. }) {
            eprintln!("no system TrueType font here; only Helvetica was checked");
            return;
        }
        let text = format!("{TURKISH} → ≥ “tırnak”");
        let bytes = render(&document(3, &text), &mut fonts);
        let raw = String::from_utf8_lossy(&bytes);
        assert!(raw.contains("/FontFile2"));
        assert!(raw.contains("/Identity-H"));
        let read = squeezed(&extracted(&bytes));
        assert!(read.contains(&squeezed(TURKISH)), "{read}");
        assert!(read.contains(&squeezed("feature/şube-ğ")), "{read}");
        assert!(bytes.len() < 200 * 1024, "{} bytes", bytes.len());
    }

    #[test]
    fn a_long_export_runs_onto_numbered_pages() {
        let long = "Uzun bir yorum satırı, sözcükleri kırılmadan sığmalı. ".repeat(12);
        let bytes = render(&document(30, &long), &mut Fonts::standard());
        let raw = String::from_utf8_lossy(&bytes);
        let pages = raw.matches("/Type /Page ").count();
        assert!(pages > 2, "{pages} pages");
        let text = squeezed(&extracted(&bytes));
        assert!(
            text.contains(&squeezed(&format!("Sayfa {pages} / {pages}"))),
            "{text}"
        );
        assert!(text.contains("29."), "the last comment is there");
    }

    #[test]
    fn lines_break_at_spaces_and_a_word_wider_than_the_line_is_cut() {
        let mut fonts = Fonts::standard();
        let mut layout = Layout::new(&mut fonts);
        let lines = layout.wrap("bir iki üç dört beş", Weight::Regular, 10.0, 40.0);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), "bir iki üç dört beş");
        let word = "a".repeat(200);
        let lines = layout.wrap(&word, Weight::Regular, 10.0, 100.0);
        assert!(lines.len() > 1);
        assert_eq!(lines.concat(), word);
        assert_eq!(
            layout.wrap("satır bir\r\nsatır\tiki", Weight::Regular, 10.0, 400.0),
            vec!["satır bir", "satır iki"]
        );
    }

    #[test]
    fn the_xref_points_at_each_object() {
        let bytes = render(&document(1, TURKISH), &mut Fonts::standard());
        let find = |needle: &[u8], from: usize| {
            bytes[from..]
                .windows(needle.len())
                .position(|w| w == needle)
                .map(|at| at + from)
        };
        let marker = find(
            b"startxref
",
            0,
        )
        .unwrap()
            + b"startxref
"
            .len();
        let tail = String::from_utf8_lossy(&bytes[marker..]);
        let at: usize = tail.lines().next().unwrap().parse().unwrap();
        assert!(bytes[at..].starts_with(b"xref"));
        let table = String::from_utf8_lossy(&bytes[at..]).into_owned();
        let entries: Vec<&str> = table
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .collect();
        assert!(entries.len() > 4);
        for (index, entry) in entries.iter().enumerate() {
            let offset: usize = entry[..10].parse().unwrap();
            let head = format!("{} 0 obj", index + 1);
            assert!(
                bytes[offset..].starts_with(head.as_bytes()),
                "object {}",
                index + 1
            );
        }
    }
}
