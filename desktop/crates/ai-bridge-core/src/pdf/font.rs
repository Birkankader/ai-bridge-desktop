//! The two faces a PDF can be written with.
//!
//! [`Face::TrueType`] is a font of the operating system (Segoe UI or Arial on Windows, DejaVu or
//! Liberation on Linux, Arial on macOS), read from its file and embedded as a subset: only the
//! glyphs the document draws, renumbered from 1, so a page of comments carries a few kilobytes of
//! font and shows every letter that font has, Turkish ones included, on any viewer.
//!
//! [`Face::Standard`] is the fallback when no such file is found or its licence forbids embedding:
//! Helvetica, which every PDF viewer has without embedding, with the Windows-1254 (Turkish) layout
//! of its 256 codes. It writes every Turkish letter too; a character outside that layout becomes
//! `?`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use ttf_parser::{name_id, GlyphId, Permissions, Tag};

/// A regular and a bold face, the two weights a document is written in.
pub struct Fonts {
    pub regular: Face,
    pub bold: Face,
}

impl Fonts {
    /// The first regular/bold pair of system fonts that can be embedded, else Helvetica.
    pub fn system() -> Self {
        for (regular, bold) in candidates() {
            let Some(regular) = TrueType::load(&regular) else {
                continue;
            };
            let bold = TrueType::load(&bold).unwrap_or_else(|| regular.clone());
            return Fonts {
                regular: Face::TrueType(regular),
                bold: Face::TrueType(bold),
            };
        }
        Fonts::standard()
    }

    /// Helvetica and Helvetica-Bold, embedded nowhere.
    pub fn standard() -> Self {
        Fonts {
            regular: Face::Standard { bold: false },
            bold: Face::Standard { bold: true },
        }
    }
}

/// Where each system keeps a font with Latin Extended-A (Turkish), in order of preference.
fn candidates() -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    let windows = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts");
    for (regular, bold) in [
        ("segoeui.ttf", "segoeuib.ttf"),
        ("arial.ttf", "arialbd.ttf"),
        ("tahoma.ttf", "tahomabd.ttf"),
    ] {
        pairs.push((windows.join(regular), windows.join(bold)));
    }
    for (regular, bold) in [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ),
        (
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ),
        ("/Library/Fonts/Arial.ttf", "/Library/Fonts/Arial Bold.ttf"),
    ] {
        pairs.push((PathBuf::from(regular), PathBuf::from(bold)));
    }
    pairs
}

pub enum Face {
    TrueType(TrueType),
    Standard { bold: bool },
}

impl Face {
    /// The width of `text` at `size` points.
    pub fn width(&mut self, text: &str, size: f32) -> f32 {
        let units: f32 = match self {
            Face::TrueType(face) => text.chars().map(|c| face.glyph(c).1).sum(),
            Face::Standard { bold } => text.chars().map(|c| standard_width(c, *bold)).sum(),
        };
        units * size / 1000.0
    }

    /// Notes that `text` is drawn with this face, so its subset holds those glyphs.
    pub fn note(&mut self, text: &str) {
        if let Face::TrueType(face) = self {
            for c in text.chars() {
                face.use_glyph(c);
            }
        }
    }

    /// `text` as the hex string a `Tj` shows: subset glyph numbers for an embedded face, codes of
    /// Windows-1254 for Helvetica.
    pub fn encode(&mut self, text: &str, subset: Option<&Subset>) -> String {
        let mut hex = String::with_capacity(text.len() * 4 + 2);
        hex.push('<');
        for c in text.chars() {
            match self {
                Face::TrueType(face) => {
                    let (id, _) = face.glyph(c);
                    let new = subset.and_then(|s| s.map.get(&id).copied()).unwrap_or(0);
                    hex.push_str(&format!("{new:04X}"));
                }
                Face::Standard { .. } => {
                    hex.push_str(&format!("{:02X}", windows_1254(c).unwrap_or(b'?')));
                }
            }
        }
        hex.push('>');
        hex
    }
}

/// A system font read from its file, and the glyphs a document has drawn with it so far.
#[derive(Clone)]
pub struct TrueType {
    data: Vec<u8>,
    units_per_em: f32,
    postscript_name: String,
    ascent: i16,
    descent: i16,
    cap_height: i16,
    bbox: [i16; 4],
    /// Each character's glyph in the file and its width in thousandths of an em.
    glyphs: HashMap<char, (u16, f32)>,
    /// Glyphs drawn, by their number in the file, with the character each stands for.
    used: BTreeMap<u16, char>,
}

impl TrueType {
    /// A TrueType-outline font whose licence lets a document embed a subset of it.
    pub fn load(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        Self::from_bytes(data)
    }

    pub fn from_bytes(data: Vec<u8>) -> Option<Self> {
        let face = ttf_parser::Face::parse(&data, 0).ok()?;
        if matches!(face.permissions(), Some(Permissions::Restricted))
            || !face.is_subsetting_allowed()
        {
            return None;
        }
        let raw = face.raw_face();
        for tag in [b"glyf", b"loca", b"head", b"hhea", b"hmtx", b"maxp"] {
            raw.table(Tag::from_bytes(tag))?;
        }
        face.glyph_index('ğ')?;
        let postscript_name = face
            .names()
            .into_iter()
            .find(|name| name.name_id == name_id::POST_SCRIPT_NAME)
            .and_then(|name| name.to_string())
            .map(|name| {
                name.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect::<String>()
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Embedded".into());
        let bbox = face.global_bounding_box();
        let (ascent, descent) = (face.ascender(), face.descender());
        let cap_height = face.capital_height().unwrap_or(ascent);
        let units_per_em = f32::from(face.units_per_em().max(1));
        Some(TrueType {
            units_per_em,
            postscript_name,
            ascent,
            descent,
            cap_height,
            bbox: [bbox.x_min, bbox.y_min, bbox.x_max, bbox.y_max],
            glyphs: HashMap::new(),
            used: BTreeMap::new(),
            data,
        })
    }

    pub fn postscript_name(&self) -> &str {
        &self.postscript_name
    }

    /// The glyph of `c` in the file (0, the font's own "missing" box, when it has none) and its
    /// width in thousandths of an em.
    fn glyph(&mut self, c: char) -> (u16, f32) {
        if let Some(found) = self.glyphs.get(&c) {
            return *found;
        }
        let found = match ttf_parser::Face::parse(&self.data, 0) {
            Ok(face) => {
                let id = face.glyph_index(c).map_or(0, |GlyphId(id)| id);
                let advance = advance_of(&face, id);
                (id, f32::from(advance) * 1000.0 / self.units_per_em)
            }
            Err(_) => (0, 500.0),
        };
        self.glyphs.insert(c, found);
        found
    }

    /// Records that `c`'s glyph is drawn.
    fn use_glyph(&mut self, c: char) {
        let (id, _) = self.glyph(c);
        if id != 0 {
            self.used.entry(id).or_insert(c);
        }
    }

    /// The subset of the font for the glyphs drawn, and the map from each glyph's number in the
    /// file to its number in the subset.
    pub fn subset(&self) -> Subset {
        build_subset(self)
    }
}

/// What a document embeds of one [`TrueType`].
pub struct Subset {
    /// The TrueType file of the subset.
    pub file: Vec<u8>,
    /// File glyph number → subset glyph number.
    pub map: HashMap<u16, u16>,
    /// Each subset glyph's width in thousandths of an em, by subset number from 0.
    pub widths: Vec<f32>,
    /// The character each subset glyph stands for (none for the box), for the ToUnicode map.
    pub chars: Vec<Option<char>>,
    pub units_per_em: f32,
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub bbox: [i16; 4],
}

/// The glyph's advance from `hmtx`: glyphs past the last full metric share its advance.
fn advance_of(face: &ttf_parser::Face<'_>, id: u16) -> u16 {
    let raw = face.raw_face();
    let (Some(hhea), Some(hmtx)) = (
        raw.table(Tag::from_bytes(b"hhea")),
        raw.table(Tag::from_bytes(b"hmtx")),
    ) else {
        return 0;
    };
    let metrics = read_u16(hhea, 34).unwrap_or(0).max(1);
    let at = usize::from(id.min(metrics - 1)) * 4;
    read_u16(hmtx, at).unwrap_or(0)
}

fn left_bearing_of(hhea: &[u8], hmtx: &[u8], id: u16) -> u16 {
    let metrics = read_u16(hhea, 34).unwrap_or(0).max(1);
    if id < metrics {
        read_u16(hmtx, usize::from(id) * 4 + 2).unwrap_or(0)
    } else {
        read_u16(
            hmtx,
            usize::from(metrics) * 4 + usize::from(id - metrics) * 2,
        )
        .unwrap_or(0)
    }
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *data.get(at)?,
        *data.get(at + 1)?,
        *data.get(at + 2)?,
        *data.get(at + 3)?,
    ]))
}

/// One glyph's bytes in `glyf`, by its `loca` entry.
fn glyph_bytes<'a>(glyf: &'a [u8], loca: &[u8], long: bool, id: u16) -> &'a [u8] {
    let id = usize::from(id);
    let (start, end) = if long {
        (read_u32(loca, id * 4), read_u32(loca, id * 4 + 4))
    } else {
        (
            read_u16(loca, id * 2).map(|v| u32::from(v) * 2),
            read_u16(loca, id * 2 + 2).map(|v| u32::from(v) * 2),
        )
    };
    match (start, end) {
        (Some(start), Some(end)) if start <= end => {
            glyf.get(start as usize..end as usize).unwrap_or(&[])
        }
        _ => &[],
    }
}

/// Where a composite glyph names its parts: the byte offset of each part's glyph number.
fn component_offsets(glyph: &[u8]) -> Vec<usize> {
    const WORDS: u16 = 0x0001;
    const SCALE: u16 = 0x0008;
    const MORE: u16 = 0x0020;
    const XY_SCALE: u16 = 0x0040;
    const TWO_BY_TWO: u16 = 0x0080;
    let mut offsets = Vec::new();
    if glyph.len() < 10 || (read_u16(glyph, 0).unwrap_or(0) as i16) >= 0 {
        return offsets;
    }
    let mut at = 10;
    loop {
        let Some(flags) = read_u16(glyph, at) else {
            break;
        };
        if at + 4 > glyph.len() {
            break;
        }
        offsets.push(at + 2);
        at += 4 + if flags & WORDS != 0 { 4 } else { 2 };
        at += if flags & SCALE != 0 {
            2
        } else if flags & XY_SCALE != 0 {
            4
        } else if flags & TWO_BY_TWO != 0 {
            8
        } else {
            0
        };
        if flags & MORE == 0 {
            break;
        }
    }
    offsets
}

fn build_subset(font: &TrueType) -> Subset {
    let face = ttf_parser::Face::parse(&font.data, 0).expect("the font parsed when it was loaded");
    let raw = face.raw_face();
    let table = |tag: &[u8; 4]| raw.table(Tag::from_bytes(tag)).unwrap_or(&[]);
    let (head, hhea, hmtx, maxp, loca, glyf) = (
        table(b"head"),
        table(b"hhea"),
        table(b"hmtx"),
        table(b"maxp"),
        table(b"loca"),
        table(b"glyf"),
    );
    let long = read_u16(head, 50).unwrap_or(0) == 1;
    let total = face.number_of_glyphs();

    // The glyphs drawn and every part a composite one is built from, the box first.
    let mut order: Vec<u16> = vec![0];
    let mut pending: Vec<u16> = font.used.keys().copied().collect();
    let mut map: HashMap<u16, u16> = HashMap::from([(0, 0)]);
    while let Some(id) = pending.pop() {
        if id >= total || map.contains_key(&id) {
            continue;
        }
        map.insert(id, order.len() as u16);
        order.push(id);
        let bytes = glyph_bytes(glyf, loca, long, id);
        for at in component_offsets(bytes) {
            if let Some(part) = read_u16(bytes, at) {
                pending.push(part);
            }
        }
    }

    // `glyf` and a long `loca` in the subset's order, each part renamed to its new number.
    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity((order.len() + 1) * 4);
    for &id in &order {
        new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        let mut bytes = glyph_bytes(glyf, loca, long, id).to_vec();
        for at in component_offsets(&bytes) {
            let part = read_u16(&bytes, at).unwrap_or(0);
            let renamed = map.get(&part).copied().unwrap_or(0);
            bytes[at..at + 2].copy_from_slice(&renamed.to_be_bytes());
        }
        new_glyf.extend_from_slice(&bytes);
        while new_glyf.len() % 4 != 0 {
            new_glyf.push(0);
        }
    }
    new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());

    let mut new_hmtx = Vec::with_capacity(order.len() * 4);
    let mut widths = Vec::with_capacity(order.len());
    for &id in &order {
        let advance = advance_of(&face, id);
        new_hmtx.extend_from_slice(&advance.to_be_bytes());
        new_hmtx.extend_from_slice(&left_bearing_of(hhea, hmtx, id).to_be_bytes());
        widths.push(f32::from(advance) * 1000.0 / font.units_per_em);
    }
    let count = (order.len() as u16).to_be_bytes();

    let mut new_head = head.to_vec();
    if new_head.len() >= 54 {
        new_head[8..12].copy_from_slice(&[0; 4]);
        new_head[50..52].copy_from_slice(&1u16.to_be_bytes());
    }
    let mut new_hhea = hhea.to_vec();
    if new_hhea.len() >= 36 {
        new_hhea[34..36].copy_from_slice(&count);
    }
    let mut new_maxp = maxp.to_vec();
    if new_maxp.len() >= 6 {
        new_maxp[4..6].copy_from_slice(&count);
    }
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"glyf", new_glyf),
        (*b"head", new_head),
        (*b"hhea", new_hhea),
        (*b"hmtx", new_hmtx),
        (*b"loca", new_loca),
        (*b"maxp", new_maxp),
    ];
    // The hinting programs and the metrics tables travel as they are; `post` loses its glyph
    // names, which name the file's numbers.
    for tag in [b"cvt ", b"fpgm", b"prep", b"OS/2"] {
        if let Some(bytes) = raw.table(Tag::from_bytes(tag)) {
            tables.push((*tag, bytes.to_vec()));
        }
    }
    if let Some(post) = raw
        .table(Tag::from_bytes(b"post"))
        .filter(|p| p.len() >= 32)
    {
        let mut post = post[..32].to_vec();
        post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        tables.push((*b"post", post));
    }
    tables.sort_by(|a, b| a.0.cmp(&b.0));

    let mut chars: Vec<Option<char>> = vec![None; order.len()];
    for (id, c) in &font.used {
        if let Some(&new) = map.get(id) {
            chars[usize::from(new)] = Some(*c);
        }
    }
    Subset {
        file: write_sfnt(tables),
        map,
        widths,
        chars,
        units_per_em: font.units_per_em,
        ascent: font.ascent,
        descent: font.descent,
        cap_height: font.cap_height,
        bbox: font.bbox,
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// A TrueType file of `tables`, sorted by tag, with `head`'s checksum adjustment set.
fn write_sfnt(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let count = tables.len() as u16;
    let mut power = 1u16;
    let mut selector = 0u16;
    while power * 2 <= count {
        power *= 2;
        selector += 1;
    }
    let mut file = Vec::new();
    file.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    file.extend_from_slice(&count.to_be_bytes());
    file.extend_from_slice(&(power * 16).to_be_bytes());
    file.extend_from_slice(&selector.to_be_bytes());
    file.extend_from_slice(&(count * 16 - power * 16).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    let mut head_at = None;
    for (tag, bytes) in &tables {
        file.extend_from_slice(tag);
        file.extend_from_slice(&checksum(bytes).to_be_bytes());
        file.extend_from_slice(&(offset as u32).to_be_bytes());
        file.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        if tag == b"head" {
            head_at = Some(offset);
        }
        offset += bytes.len().div_ceil(4) * 4;
    }
    for (_, bytes) in &tables {
        file.extend_from_slice(bytes);
        while file.len() % 4 != 0 {
            file.push(0);
        }
    }
    if let Some(at) = head_at.filter(|at| at + 12 <= file.len()) {
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&file));
        file[at + 8..at + 12].copy_from_slice(&adjustment.to_be_bytes());
    }
    file
}

/// The six Windows-1254 codes where Windows-1252 has Icelandic letters, and the glyph names the
/// font's `/Differences` gives them.
pub const TURKISH_DIFFERENCES: [(u8, &str); 6] = [
    (0xD0, "Gbreve"),
    (0xDD, "Idotaccent"),
    (0xDE, "Scedilla"),
    (0xF0, "gbreve"),
    (0xFD, "dotlessi"),
    (0xFE, "scedilla"),
];

/// `c`'s code in Windows-1254 (WinAnsi with the Turkish letters), when it has one.
pub fn windows_1254(c: char) -> Option<u8> {
    let code = c as u32;
    match c {
        'Ğ' => Some(0xD0),
        'İ' => Some(0xDD),
        'Ş' => Some(0xDE),
        'ğ' => Some(0xF0),
        'ı' => Some(0xFD),
        'ş' => Some(0xFE),
        '\u{20}'..='\u{7E}' => Some(code as u8),
        '\u{A0}'..='\u{FF}' if ![0xD0, 0xDD, 0xDE, 0xF0, 0xFD, 0xFE].contains(&code) => {
            Some(code as u8)
        }
        '€' => Some(0x80),
        '‚' => Some(0x82),
        'ƒ' => Some(0x83),
        '„' => Some(0x84),
        '…' => Some(0x85),
        '†' => Some(0x86),
        '‡' => Some(0x87),
        'ˆ' => Some(0x88),
        '‰' => Some(0x89),
        'Š' => Some(0x8A),
        '‹' => Some(0x8B),
        'Œ' => Some(0x8C),
        '‘' => Some(0x91),
        '’' => Some(0x92),
        '“' => Some(0x93),
        '”' => Some(0x94),
        '•' => Some(0x95),
        '–' => Some(0x96),
        '—' => Some(0x97),
        '˜' => Some(0x98),
        '™' => Some(0x99),
        'š' => Some(0x9A),
        '›' => Some(0x9B),
        'œ' => Some(0x9C),
        'Ÿ' => Some(0x9F),
        _ => None,
    }
}

/// Helvetica's widths in thousandths of an em, for the printable ASCII codes.
const HELVETICA_ASCII: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278,
    278, // ' '…'/'
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // '0'…'9'
    278, 278, 584, 584, 584, 556, 1015, // ':'…'@'
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, // 'A'…'M'
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, // 'N'…'Z'
    278, 278, 278, 469, 556, 333, // '['…'`'
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, // 'a'…'m'
    556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, // 'n'…'z'
    334, 260, 334, 584, // '{'…'~'
];

/// Helvetica's width of `c`, near enough to break lines: a letter with a mark is as wide as the
/// letter, other characters take the width of a digit. Bold runs about a tenth wider.
fn standard_width(c: char, bold: bool) -> f32 {
    let shown = if windows_1254(c).is_some() { c } else { '?' };
    let base = match shown {
        'ı' | 'İ' | 'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 278,
        _ => {
            let plain = base_letter(shown);
            if (' '..='~').contains(&plain) {
                HELVETICA_ASCII[plain as usize - 0x20]
            } else {
                556
            }
        }
    };
    f32::from(base) * if bold { 1.1 } else { 1.0 }
}

/// The letter under a mark, for the Latin letters Windows-1254 has.
fn base_letter(c: char) -> char {
    match c {
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ğ' => 'G',
        'Ñ' => 'N',
        'Ò'..='Ö' | 'Ø' => 'O',
        'Ş' | 'Š' => 'S',
        'Ù'..='Ü' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ğ' => 'g',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ş' | 'š' => 's',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_font() -> Option<TrueType> {
        candidates()
            .into_iter()
            .find_map(|(regular, _)| TrueType::load(&regular))
    }

    #[test]
    fn every_turkish_letter_has_a_windows_1254_code() {
        for c in "ÇĞİÖŞÜçğıöşü".chars() {
            assert!(windows_1254(c).is_some(), "{c}");
        }
        assert_eq!(windows_1254('ğ'), Some(0xF0));
        assert_eq!(
            windows_1254('ð'),
            None,
            "the Icelandic letter's place is taken"
        );
        assert_eq!(windows_1254('→'), None);
    }

    #[test]
    fn a_subset_holds_the_drawn_glyphs_renumbered_with_their_widths() {
        let Some(mut font) = system_font() else {
            eprintln!("no system TrueType font here; the embedded face is not checked");
            return;
        };
        let text = "Çalışma ğüşöı İĞŞ";
        let widths: Vec<f32> = text.chars().map(|c| font.glyph(c).1).collect();
        for c in text.chars() {
            font.use_glyph(c);
        }
        let subset = font.subset();
        let face = ttf_parser::Face::parse(&subset.file, 0).expect("the subset is a TrueType file");
        let distinct = text
            .chars()
            .filter(|c| font.glyph(*c).0 != 0)
            .collect::<std::collections::HashSet<_>>()
            .len();
        assert!(
            usize::from(face.number_of_glyphs()) > distinct,
            "the box and every letter"
        );
        assert_eq!(subset.widths.len(), usize::from(face.number_of_glyphs()));
        for (c, width) in text.chars().zip(widths) {
            let (id, _) = font.glyph(c);
            let new = subset.map[&id];
            assert!(
                (subset.widths[usize::from(new)] - width).abs() < 0.01,
                "{c}"
            );
            assert_eq!(subset.chars[usize::from(new)], Some(c));
            assert!(
                c == ' ' || face.outline_glyph(GlyphId(new), &mut Sink).is_some(),
                "{c} keeps its outline"
            );
        }
        assert!(
            subset.file.len() < 64 * 1024,
            "a subset is small: {}",
            subset.file.len()
        );
    }

    struct Sink;
    impl ttf_parser::OutlineBuilder for Sink {
        fn move_to(&mut self, _: f32, _: f32) {}
        fn line_to(&mut self, _: f32, _: f32) {}
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        fn close(&mut self) {}
    }
}
