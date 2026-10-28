//! Describes an image in text for a model that cannot see images (the `textOnlyModels` setting).
//!
//! Ports `backend/src/core/features/image-summary.ts`. Everything runs on the CPU, in this process plus
//! the operating system's own OCR ([`super::ocr`]):
//!
//! * Text: what the OCR engine reads, with where each piece sits.
//! * Layout: the one-color shapes (panels, buttons, frames, divider lines), nested by containment, each
//!   with the text inside it.
//! * Almost aligned: neighbouring shapes whose edges miss by a few pixels.
//! * Colors and a coarse color grid, for images that are not interfaces.
//!
//! It is not sight. Positions, sizes, colors and text survive; shapes of icons, photos and "does this
//! look right" do not.
//!
//! The output text is the Node text, character for character (the tests below are the Node tests). The
//! numbers follow JavaScript's rules where they differ from Rust's: `Math.round` rounds halves up, and
//! string slices count UTF-16 units.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;

use async_trait::async_trait;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::{alphabet, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::ocr::{recognize_text, OcrImage, OcrResult};

#[derive(Debug, Clone)]
pub struct ImageAttachment {
    pub file_name: String,
    pub mime_type: String,
    pub base64: String,
}

/// RGBA, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    WebP,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Gif => "GIF",
            Format::WebP => "WebP",
        }
    }
}

pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.len() >= 8 && bytes[..4] == [0x89, 0x50, 0x4e, 0x47] {
        Some(Format::Png)
    } else if bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        Some(Format::Jpeg)
    } else if bytes.len() >= 6 && &bytes[..4] == b"GIF8" {
        Some(Format::Gif)
    } else if bytes.len() >= 30 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::WebP)
    } else {
        None
    }
}

/// The pixels of a PNG, a JPEG or a GIF's first frame; `Ok(None)` for other formats and `Err` (with
/// the decoder's message) for a file of those formats that is broken.
pub fn decode_image(bytes: &[u8]) -> Result<Option<Pixels>, String> {
    let format = match sniff(bytes) {
        Some(Format::Png) => image::ImageFormat::Png,
        Some(Format::Jpeg) => image::ImageFormat::Jpeg,
        Some(Format::Gif) => image::ImageFormat::Gif,
        _ => return Ok(None),
    };
    let decoded =
        image::load_from_memory_with_format(bytes, format).map_err(|error| error.to_string())?;
    let rgba = decoded.to_rgba8();
    Ok(Some(Pixels {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        data: rgba.into_raw(),
    }))
}

/// A WebP's size from its header. WebP is not decoded here, but OCR still reads it.
fn webp_size(bytes: &[u8]) -> Option<(usize, usize)> {
    let u24 = |at: usize| {
        usize::from(bytes[at]) | usize::from(bytes[at + 1]) << 8 | usize::from(bytes[at + 2]) << 16
    };
    let u16le = |at: usize| usize::from(bytes[at]) | usize::from(bytes[at + 1]) << 8;
    match &bytes[12..16] {
        b"VP8X" => Some((1 + u24(24), 1 + u24(27))),
        b"VP8L" => {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            Some((
                1 + (bits & 0x3fff) as usize,
                1 + ((bits >> 14) & 0x3fff) as usize,
            ))
        }
        b"VP8 " => Some((u16le(26) & 0x3fff, u16le(28) & 0x3fff)),
        _ => None,
    }
}

/// `Buffer.from(text, 'base64')`: lenient like Node's, which skips what is not in the alphabet and
/// accepts the URL-safe characters and missing padding.
pub fn decode_base64(text: &str) -> Vec<u8> {
    let cleaned: String = text
        .chars()
        .filter_map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '+' | '/' => Some(c),
            '-' => Some('+'),
            '_' => Some('/'),
            _ => None,
        })
        .collect();
    let engine = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    // A single leftover character cannot hold a byte; Node drops it.
    let usable = if cleaned.len() % 4 == 1 {
        &cleaned[..cleaned.len() - 1]
    } else {
        cleaned.as_str()
    };
    engine.decode(usable).unwrap_or_default()
}

/// JavaScript's `Math.round`: halves go up.
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// JavaScript's `String.prototype.slice(0, max)` on a string whose pieces are UTF-16 units. A cut
/// through a surrogate pair (which JavaScript keeps as a lone surrogate) becomes U+FFFD.
pub fn slice_utf16(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max {
        return text.to_string();
    }
    String::from_utf16_lossy(&units[..max])
}

// --- Analysis -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Bounds {
    fn area(&self) -> i64 {
        self.w * self.h
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextItem {
    pub text: String,
    pub bounds: Bounds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    /// A filled shape.
    Area,
    /// A border around something.
    Frame,
    /// A divider.
    Line,
}

impl RegionKind {
    fn name(self) -> &'static str {
        match self {
            RegionKind::Area => "area",
            RegionKind::Frame => "frame",
            RegionKind::Line => "line",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub kind: RegionKind,
    pub color: u32,
    pub bounds: Bounds,
    /// Index of the smallest shape this one lies inside, or -1.
    pub parent: isize,
    pub texts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaletteEntry {
    pub color: u32,
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cell_w: i64,
    pub cell_h: i64,
    pub colors: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageAnalysis {
    /// Original pixels per analysed pixel (1 unless the image was very large).
    pub factor: usize,
    pub regions: Vec<Region>,
    pub palette: Vec<PaletteEntry>,
    pub grid: Grid,
}

/// Above this many pixels the image is averaged down before the shapes are traced. A 4K screen still
/// fits, so its few-pixel misses are still found.
const MAX_ANALYSED_PIXELS: f64 = 3840.0 * 2400.0;
/// How far (per channel) a pixel may be from where its shape started and still belong to it.
const TOLERANCE: i32 = 12;
const MAX_SHAPES: usize = 60;
const MAX_LINES: usize = 20;

/// Packs RGB in one int, with transparency laid over white and blocks of `factor`² averaged.
fn flatten(pixels: &Pixels, factor: usize) -> (Vec<i32>, usize, usize) {
    let w = (pixels.width / factor).max(1);
    let h = (pixels.height / factor).max(1);
    let mut rgb = vec![0i32; w * h];
    let n = (factor * factor) as f64;
    for y in 0..h {
        for x in 0..w {
            let (mut r, mut g, mut b) = (0f64, 0f64, 0f64);
            for dy in 0..factor {
                for dx in 0..factor {
                    let sy = (y * factor + dy).min(pixels.height - 1);
                    let sx = (x * factor + dx).min(pixels.width - 1);
                    let i = (sy * pixels.width + sx) * 4;
                    let a = f64::from(pixels.data[i + 3]);
                    r += (f64::from(pixels.data[i]) * a + 255.0 * (255.0 - a)) / 255.0;
                    g += (f64::from(pixels.data[i + 1]) * a + 255.0 * (255.0 - a)) / 255.0;
                    b += (f64::from(pixels.data[i + 2]) * a + 255.0 * (255.0 - a)) / 255.0;
                }
            }
            rgb[y * w + x] = ((js_round(r / n) as i32) << 16)
                | ((js_round(g / n) as i32) << 8)
                | js_round(b / n) as i32;
        }
    }
    (rgb, w, h)
}

struct Traced {
    count: usize,
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
    r: u64,
    g: u64,
    b: u64,
}

fn channel(c: i32, shift: i32) -> i32 {
    (c >> shift) & 255
}

/// Splits the image into connected runs of nearly one color (4-neighbour flood fill).
fn trace(rgb: &[i32], w: usize, h: usize) -> (Vec<i32>, Vec<Traced>) {
    let n = w * h;
    let mut labels = vec![-1i32; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut shapes: Vec<Traced> = Vec::new();
    for start in 0..n {
        if labels[start] != -1 {
            continue;
        }
        let id = shapes.len() as i32;
        let seed = rgb[start];
        let (r0, g0, b0) = (channel(seed, 16), channel(seed, 8), channel(seed, 0));
        let mut shape = Traced {
            count: 0,
            min_x: w,
            min_y: h,
            max_x: 0,
            max_y: 0,
            r: 0,
            g: 0,
            b: 0,
        };
        labels[start] = id;
        stack.push(start);
        let visit = |labels: &mut Vec<i32>, stack: &mut Vec<usize>, q: usize| {
            if labels[q] != -1 {
                return;
            }
            let c = rgb[q];
            if (channel(c, 16) - r0).abs() > TOLERANCE
                || (channel(c, 8) - g0).abs() > TOLERANCE
                || (channel(c, 0) - b0).abs() > TOLERANCE
            {
                return;
            }
            labels[q] = id;
            stack.push(q);
        };
        while let Some(p) = stack.pop() {
            let y = p / w;
            let x = p - y * w;
            let c = rgb[p];
            shape.count += 1;
            shape.r += channel(c, 16) as u64;
            shape.g += channel(c, 8) as u64;
            shape.b += channel(c, 0) as u64;
            shape.min_x = shape.min_x.min(x);
            shape.max_x = shape.max_x.max(x);
            shape.min_y = shape.min_y.min(y);
            shape.max_y = shape.max_y.max(y);
            if x > 0 {
                visit(&mut labels, &mut stack, p - 1);
            }
            if x < w - 1 {
                visit(&mut labels, &mut stack, p + 1);
            }
            if y > 0 {
                visit(&mut labels, &mut stack, p - w);
            }
            if y < h - 1 {
                visit(&mut labels, &mut stack, p + w);
            }
        }
        shapes.push(shape);
    }
    (labels, shapes)
}

/// Whether a thin shape runs along all four sides of its box, like a border.
fn is_frame(labels: &[i32], w: usize, id: i32, s: &Traced) -> bool {
    const BAND: isize = 3;
    let w = w as isize;
    let covered = |from: usize, to: usize, at: &dyn Fn(isize, isize) -> isize| -> f64 {
        let mut hits = 0usize;
        for i in from..=to {
            for d in 0..BAND {
                let index = at(i as isize, d);
                if index >= 0 && labels.get(index as usize) == Some(&id) {
                    hits += 1;
                    break;
                }
            }
        }
        hits as f64 / (to - from + 1) as f64
    };
    let (min_x, max_x, min_y, max_y) = (
        s.min_x as isize,
        s.max_x as isize,
        s.min_y as isize,
        s.max_y as isize,
    );
    covered(s.min_x, s.max_x, &|x, d| (min_y + d) * w + x) >= 0.6
        && covered(s.min_x, s.max_x, &|x, d| (max_y - d) * w + x) >= 0.6
        && covered(s.min_y, s.max_y, &|y, d| y * w + min_x + d) >= 0.6
        && covered(s.min_y, s.max_y, &|y, d| y * w + max_x - d) >= 0.6
}

fn contains(outer: &Bounds, inner: &Bounds, margin: i64) -> bool {
    inner.x >= outer.x - margin
        && inner.y >= outer.y - margin
        && inner.x + inner.w <= outer.x + outer.w + margin
        && inner.y + inner.h <= outer.y + outer.h + margin
}

fn pack(r: u64, g: u64, b: u64, count: u64) -> u32 {
    let avg = |sum: u64| js_round(sum as f64 / count as f64) as u32;
    (avg(r) << 16) | (avg(g) << 8) | avg(b)
}

/// The shapes, colors and grid of an image. `texts` (from OCR) keeps glyphs from being listed as shapes
/// and is attached to the shape it sits in.
pub fn analyze_pixels(pixels: &Pixels, texts: &[TextItem]) -> ImageAnalysis {
    let factor = ((pixels.width as f64 * pixels.height as f64 / MAX_ANALYSED_PIXELS)
        .sqrt()
        .ceil() as usize)
        .max(1);
    let (rgb, w, h) = flatten(pixels, factor);
    let (labels, shapes) = trace(&rgb, w, h);
    let min_area = f64::max(64.0, (w * h) as f64 * 0.0004);
    let mut kept: Vec<Region> = Vec::new();
    let mut lines: Vec<Region> = Vec::new();
    for (id, s) in shapes.iter().enumerate() {
        let bw = s.max_x - s.min_x + 1;
        let bh = s.max_y - s.min_y + 1;
        let fill = s.count as f64 / (bw * bh) as f64;
        let kind = if (bh <= 3 && bw >= 24) || (bw <= 3 && bh >= 24) {
            if fill >= 0.8 {
                Some(RegionKind::Line)
            } else {
                None
            }
        } else if bw >= 16
            && bh >= 12
            && fill < 0.5
            && s.count <= 6 * (bw + bh)
            && is_frame(&labels, w, id as i32, s)
        {
            Some(RegionKind::Frame)
        } else if s.count as f64 >= min_area && bw >= 4 && bh >= 4 {
            Some(RegionKind::Area)
        } else {
            None
        };
        let Some(kind) = kind else { continue };
        let region = Region {
            kind,
            color: pack(s.r, s.g, s.b, s.count as u64),
            bounds: Bounds {
                x: (s.min_x * factor) as i64,
                y: (s.min_y * factor) as i64,
                w: (bw * factor) as i64,
                h: (bh * factor) as i64,
            },
            parent: -1,
            texts: Vec::new(),
        };
        // Big letters are shapes of their own; the OCR already has them as text.
        if kind != RegionKind::Line && texts.iter().any(|t| contains(&t.bounds, &region.bounds, 3))
        {
            continue;
        }
        if kind == RegionKind::Line {
            lines.push(region);
        } else {
            kept.push(region);
        }
    }
    kept.sort_by_key(|r| std::cmp::Reverse(r.bounds.area()));
    lines.sort_by_key(|r| std::cmp::Reverse(r.bounds.w.max(r.bounds.h)));
    kept.truncate(MAX_SHAPES);
    let shapes_kept = kept.len();
    let mut regions = kept;
    regions.extend(lines.into_iter().take(MAX_LINES));
    let parents: Vec<isize> = (0..regions.len())
        .map(|i| {
            let mut best: isize = -1;
            for j in 0..shapes_kept {
                let (aj, ai) = (regions[j].bounds.area(), regions[i].bounds.area());
                if j == i || aj < ai || (aj == ai && j > i) {
                    continue;
                }
                if contains(&regions[j].bounds, &regions[i].bounds, 0)
                    && (best == -1 || aj < regions[best as usize].bounds.area())
                {
                    best = j as isize;
                }
            }
            best
        })
        .collect();
    for (region, parent) in regions.iter_mut().zip(parents) {
        region.parent = parent;
    }
    for text in texts {
        let cx = text.bounds.x as f64 + text.bounds.w as f64 / 2.0;
        let cy = text.bounds.y as f64 + text.bounds.h as f64 / 2.0;
        let mut best: isize = -1;
        for (i, region) in regions.iter().take(shapes_kept).enumerate() {
            let b = &region.bounds;
            if cx >= b.x as f64
                && cx < (b.x + b.w) as f64
                && cy >= b.y as f64
                && cy < (b.y + b.h) as f64
                && (best == -1 || b.area() < regions[best as usize].bounds.area())
            {
                best = i as isize;
            }
        }
        if best >= 0 {
            regions[best as usize].texts.push(text.text.clone());
        }
    }
    ImageAnalysis {
        factor,
        regions,
        palette: palette(&rgb),
        grid: grid(&rgb, w, h, factor),
    }
}

/// The most common colors (5 bits per channel), each at least 1% of the image.
fn palette(rgb: &[i32]) -> Vec<PaletteEntry> {
    let mut counts = vec![0u64; 32768];
    let mut sums = vec![0u64; 32768 * 3];
    for &c in rgb {
        let key = (((c >> 19) & 31) << 10 | ((c >> 11) & 31) << 5 | ((c >> 3) & 31)) as usize;
        counts[key] += 1;
        sums[key * 3] += channel(c, 16) as u64;
        sums[key * 3 + 1] += channel(c, 8) as u64;
        sums[key * 3 + 2] += channel(c, 0) as u64;
    }
    let len = rgb.len() as f64;
    let mut keys: Vec<usize> = (0..32768)
        .filter(|&k| counts[k] as f64 / len >= 0.01)
        .collect();
    keys.sort_by_key(|&k| std::cmp::Reverse(counts[k]));
    keys.into_iter()
        .take(8)
        .map(|k| PaletteEntry {
            color: pack(sums[k * 3], sums[k * 3 + 1], sums[k * 3 + 2], counts[k]),
            share: counts[k] as f64 / len,
        })
        .collect()
}

/// Average colors over a grid of 16 cells along the longer side.
fn grid(rgb: &[i32], w: usize, h: usize, factor: usize) -> Grid {
    let cols = if w >= h {
        w.min(16)
    } else {
        1usize.max(w.min(js_round(16.0 * w as f64 / h as f64) as usize))
    };
    let rows = if h >= w {
        h.min(16)
    } else {
        1usize.max(h.min(js_round(16.0 * h as f64 / w as f64) as usize))
    };
    let mut colors = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let (x0, x1) = (col * w / cols, (col + 1) * w / cols);
            let (y0, y1) = (row * h / rows, (row + 1) * h / rows);
            let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = rgb[y * w + x];
                    r += channel(c, 16) as u64;
                    g += channel(c, 8) as u64;
                    b += channel(c, 0) as u64;
                }
            }
            let count = ((x1 - x0) * (y1 - y0)).max(1) as u64;
            colors.push(pack(r, g, b, count));
        }
    }
    Grid {
        cols,
        rows,
        cell_w: js_round((w * factor) as f64 / cols as f64) as i64,
        cell_h: js_round((h * factor) as f64 / rows as f64) as i64,
        colors,
    }
}

// --- Text ----------------------------------------------------------------------------------------

const MAX_TEXTS: usize = 150;

/// OCR lines as positioned pieces. A line is split where its words are far apart, since an engine
/// reading a toolbar puts separate buttons on one line.
pub fn text_items(ocr: Option<&OcrResult>) -> Vec<TextItem> {
    let mut items: Vec<TextItem> = Vec::new();
    for line in ocr.map(|o| o.lines.as_slice()).unwrap_or_default() {
        if line.words.is_empty() {
            continue;
        }
        let mut words = line.words.clone();
        words.sort_by(|a, b| a.x.total_cmp(&b.x));
        let height = words.iter().fold(f64::NEG_INFINITY, |m, w| m.max(w.h));
        let flush = |piece: &[super::ocr::OcrWord], items: &mut Vec<TextItem>| {
            let x = piece.iter().fold(f64::INFINITY, |m, w| m.min(w.x));
            let y = piece.iter().fold(f64::INFINITY, |m, w| m.min(w.y));
            let right = piece
                .iter()
                .fold(f64::NEG_INFINITY, |m, w| m.max(w.x + w.w));
            let bottom = piece
                .iter()
                .fold(f64::NEG_INFINITY, |m, w| m.max(w.y + w.h));
            let text = piece
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            items.push(TextItem {
                text: slice_utf16(&text, 120),
                bounds: Bounds {
                    x: js_round(x) as i64,
                    y: js_round(y) as i64,
                    w: js_round(right - x) as i64,
                    h: js_round(bottom - y) as i64,
                },
            });
        };
        let mut piece = vec![words[0].clone()];
        for word in &words[1..] {
            let previous = piece.last().expect("a piece has a word");
            if word.x - (previous.x + previous.w) > f64::max(2.0 * height, 20.0) {
                flush(&piece, &mut items);
                piece = vec![word.clone()];
            } else {
                piece.push(word.clone());
            }
        }
        flush(&piece, &mut items);
    }
    items.sort_by(|a, b| {
        a.bounds
            .y
            .cmp(&b.bounds.y)
            .then(a.bounds.x.cmp(&b.bounds.x))
    });
    items.truncate(MAX_TEXTS);
    items
}

// --- Formatting ----------------------------------------------------------------------------------

fn hex(color: u32) -> String {
    format!("#{color:06X}")
}

fn box_text(b: &Bounds) -> String {
    format!("{},{} {}x{}", b.x, b.y, b.w, b.h)
}

fn describe_region(region: &Region) -> String {
    let text = if region.texts.is_empty() {
        String::new()
    } else {
        format!(" \"{}\"", slice_utf16(&region.texts.join(" / "), 60))
    };
    format!(
        "{} {} {}{}",
        region.kind.name(),
        hex(region.color),
        box_text(&region.bounds),
        text
    )
}

/// Neighbouring shapes (same parent) whose edges miss each other by 1-6 pixels.
pub fn near_misses(regions: &[Region], minimum: i64) -> Vec<String> {
    let mut out = Vec::new();
    let shapes: Vec<&Region> = regions
        .iter()
        .filter(|r| r.kind != RegionKind::Line && r.bounds.w >= 8 && r.bounds.h >= 8)
        .collect();
    let off = |a: i64, b: i64| {
        let d = (a - b).abs();
        d >= minimum && d <= 6
    };
    for i in 0..shapes.len() {
        for j in i + 1..shapes.len() {
            let (a, b) = (shapes[i], shapes[j]);
            if a.parent != b.parent {
                continue;
            }
            let (ab, bb) = (&a.bounds, &b.bounds);
            let row_overlap = (ab.y + ab.h).min(bb.y + bb.h) - ab.y.max(bb.y);
            let col_overlap = (ab.x + ab.w).min(bb.x + bb.w) - ab.x.max(bb.x);
            let mut notes: Vec<String> = Vec::new();
            if row_overlap as f64 >= ab.h.min(bb.h) as f64 / 2.0 {
                if off(ab.y, bb.y) {
                    notes.push(format!("top {} vs {}", ab.y, bb.y));
                }
                if off(ab.y + ab.h, bb.y + bb.h) {
                    notes.push(format!("bottom {} vs {}", ab.y + ab.h, bb.y + bb.h));
                }
                if off(ab.h, bb.h) {
                    notes.push(format!("height {} vs {}", ab.h, bb.h));
                }
            }
            if col_overlap as f64 >= ab.w.min(bb.w) as f64 / 2.0 {
                if off(ab.x, bb.x) {
                    notes.push(format!("left {} vs {}", ab.x, bb.x));
                }
                if off(ab.x + ab.w, bb.x + bb.w) {
                    notes.push(format!("right {} vs {}", ab.x + ab.w, bb.x + bb.w));
                }
                if off(ab.w, bb.w) {
                    notes.push(format!("width {} vs {}", ab.w, bb.w));
                }
            }
            if !notes.is_empty() {
                out.push(format!(
                    "{} and {}: {}",
                    describe_region(a),
                    describe_region(b),
                    notes.join(", ")
                ));
            }
            if out.len() >= 12 {
                return out;
            }
        }
    }
    out
}

pub struct SummaryInput {
    pub file_name: String,
    pub format: String,
    pub width: Option<usize>,
    pub height: Option<usize>,
    pub analysis: Option<ImageAnalysis>,
    /// Why there is no analysis, when there is none.
    pub analysis_note: Option<String>,
    pub ocr: Option<OcrResult>,
    pub texts: Vec<TextItem>,
}

/// The Layout, Almost aligned, Colors and Color grid lines of a description.
pub fn format_analysis(analysis: &ImageAnalysis, format: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let regions = &analysis.regions;
    if regions.is_empty() {
        out.push("Layout: no clear one-color shapes.".to_string());
    } else {
        out.push(
            "Layout (one-color shapes: area = filled, frame = border, line = divider; indented = inside the shape above; largest first):"
                .to_string(),
        );
        let mut children: HashMap<isize, Vec<usize>> = HashMap::new();
        for (index, region) in regions.iter().enumerate() {
            children.entry(region.parent).or_default().push(index);
        }
        fn walk(
            parent: isize,
            depth: usize,
            regions: &[Region],
            children: &HashMap<isize, Vec<usize>>,
            out: &mut Vec<String>,
        ) {
            for &index in children.get(&parent).map(Vec::as_slice).unwrap_or_default() {
                out.push(format!(
                    "{}- {}",
                    "  ".repeat(depth),
                    describe_region(&regions[index])
                ));
                walk(index as isize, depth + 1, regions, children, out);
            }
        }
        walk(-1, 0, regions, &children, &mut out);
        // Averaging a huge image down blurs edges by more than these misses.
        let misses = if analysis.factor == 1 {
            near_misses(regions, if format == "JPEG" { 2 } else { 1 })
        } else {
            Vec::new()
        };
        if !misses.is_empty() {
            out.push(String::new());
            out.push(
                "Almost aligned (shapes side by side whose edges differ by a few pixels, often a layout slip):".to_string(),
            );
            for miss in misses {
                out.push(format!("- {miss}"));
            }
        }
    }
    out.push(String::new());
    out.push(if analysis.palette.is_empty() {
        "Colors: no one color covers 1% of the image (a gradient or noise); see the grid."
            .to_string()
    } else {
        format!(
            "Colors: {}",
            analysis
                .palette
                .iter()
                .map(|p| format!("{} {}%", hex(p.color), js_round(p.share * 100.0)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    let Grid {
        cols,
        rows,
        cell_w,
        cell_h,
        colors,
    } = &analysis.grid;
    out.push(String::new());
    out.push(format!("Color grid ({cols}x{rows} cells of about {cell_w}x{cell_h} px, average color, rows top to bottom):"));
    for row in 0..*rows {
        out.push(
            colors[row * cols..(row + 1) * cols]
                .iter()
                .map(|&c| hex(c)[1..].to_string())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    out
}

pub fn format_summary(input: &SummaryInput) -> String {
    let attr = |value: &str| value.replace(['"', '<', '>'], "_");
    let size = match (input.width, input.height) {
        (Some(w), Some(h)) if w != 0 && h != 0 => format!(" size=\"{w}x{h}\""),
        _ => String::new(),
    };
    let mut out: Vec<String> = vec![
        format!("<image-summary file=\"{}\" format=\"{}\"{}>", attr(&input.file_name), input.format, size),
        "An image is attached here. The current model does not read images, so AI Bridge describes it in text instead. \
         Positions are in the image's pixels, x to the right and y down from the top-left corner; a box is \"x,y WxH\"."
            .to_string(),
        String::new(),
    ];
    match &input.ocr {
        None => out.push("Text: not read.".to_string()),
        Some(ocr) if ocr.error.is_some() => out.push(format!(
            "Text: not read ({}: {}).",
            ocr.engine,
            ocr.error.as_deref().unwrap_or_default()
        )),
        Some(ocr) if input.texts.is_empty() => {
            out.push(format!("Text ({}): none found.", ocr.engine))
        }
        Some(ocr) => {
            let language = match &ocr.language {
                Some(l) if !l.is_empty() => {
                    format!(", read as {l}; letters that language lacks may come out wrong")
                }
                _ => String::new(),
            };
            out.push(format!("Text ({}{}):", ocr.engine, language));
            for item in &input.texts {
                out.push(format!(
                    "- {} {}",
                    serde_json::to_string(&item.text).unwrap_or_default(),
                    box_text(&item.bounds)
                ));
            }
        }
    }
    out.push(String::new());
    match &input.analysis {
        None => out.push(format!(
            "Layout and colors: not available ({}).",
            input
                .analysis_note
                .as_deref()
                .unwrap_or("the image could not be decoded")
        )),
        Some(analysis) => out.extend(format_analysis(analysis, &input.format)),
    }
    out.push("</image-summary>".to_string());
    out.join("\n")
}

// --- Entry point ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct SummaryOptions {
    /// Multiplies every position and size in the description. A screenshot is read from a sharper
    /// capture than the one its coordinates refer to, since small text in a scaled-down screen is past
    /// reading. `None` is 1.
    pub scale: Option<f64>,
}

/// The same description with positions and sizes multiplied by `scale`.
fn scale_input(mut input: SummaryInput, scale: f64) -> SummaryInput {
    if scale == 1.0 {
        return input;
    }
    let n = |value: i64| js_round(value as f64 * scale) as i64;
    let scaled = |b: &Bounds| Bounds {
        x: n(b.x),
        y: n(b.y),
        w: n(b.w).max(1),
        h: n(b.h).max(1),
    };
    if let Some(analysis) = &mut input.analysis {
        for region in &mut analysis.regions {
            region.bounds = scaled(&region.bounds);
        }
        analysis.grid.cell_w = n(analysis.grid.cell_w);
        analysis.grid.cell_h = n(analysis.grid.cell_h);
    }
    input.width = input.width.map(|w| n(w as i64) as usize);
    input.height = input.height.map(|h| n(h as i64) as usize);
    for text in &mut input.texts {
        text.bounds = scaled(&text.bounds);
    }
    input
}

/// Where the text of images comes from. The system's own OCR in production, a fake in tests.
#[async_trait]
pub trait TextRecognizer: Send + Sync {
    async fn recognize(&self, images: &[OcrImage]) -> Vec<OcrResult>;
}

/// The operating system's OCR ([`recognize_text`]).
pub struct SystemOcr;

#[async_trait]
impl TextRecognizer for SystemOcr {
    async fn recognize(&self, images: &[OcrImage]) -> Vec<OcrResult> {
        recognize_text(images).await
    }
}

const CACHE_SIZE: usize = 32;

/// The descriptions of images seen recently, so a retried or re-sent message does not read them again.
#[derive(Default)]
pub struct SummaryCache {
    entries: Mutex<Vec<(String, String)>>,
}

impl SummaryCache {
    pub const fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    fn get(&self, key: &str) -> Option<String> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    fn insert(&self, key: String, value: String) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = entries.iter_mut().find(|(k, _)| *k == key) {
            entry.1 = value;
            return;
        }
        entries.push((key, value));
        if entries.len() > CACHE_SIZE {
            entries.remove(0);
        }
    }
}

static CACHE: SummaryCache = SummaryCache::new();

/// A scratch folder for the files OCR reads, removed when it goes out of scope.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn create() -> Result<Self, String> {
        let path =
            std::env::temp_dir().join(format!("ai-bridge-image-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Prepared {
    key: String,
    file_name: String,
    mime_type: String,
    format: Option<Format>,
    pixels: Option<Pixels>,
    note: Option<String>,
    size: Option<(usize, usize)>,
    path: PathBuf,
}

fn prepare(
    index: usize,
    key: String,
    image: &ImageAttachment,
    dir: &std::path::Path,
) -> Result<Prepared, String> {
    let bytes = decode_base64(&image.base64);
    let format = sniff(&bytes);
    let mut pixels: Option<Pixels> = None;
    let mut note: Option<String> = None;
    match decode_image(&bytes) {
        Ok(Some(decoded)) => pixels = Some(decoded),
        Ok(None) => {
            note = Some(
                if format == Some(Format::WebP) {
                    "WebP is not decoded here"
                } else {
                    "not a PNG, JPEG, GIF or WebP image"
                }
                .to_string(),
            )
        }
        Err(error) => note = Some(format!("could not decode it: {error}")),
    }
    let size = pixels.as_ref().map(|p| (p.width, p.height)).or_else(|| {
        if format == Some(Format::WebP) {
            webp_size(&bytes)
        } else {
            None
        }
    });
    let extension = format.map_or("bin".to_string(), |f| f.name().to_lowercase());
    let path = dir.join(format!("{index}.{extension}"));
    if size.is_some() {
        std::fs::write(&path, &bytes).map_err(|error| error.to_string())?;
    }
    Ok(Prepared {
        key,
        file_name: image.file_name.clone(),
        mime_type: image.mime_type.clone(),
        format,
        pixels,
        note,
        size,
        path,
    })
}

fn cache_key(image: &ImageAttachment, scale: f64) -> String {
    let digest = Sha256::digest(image.base64.as_bytes());
    let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{hash}:{scale}")
}

/// A text description for each image, in order. Images seen recently come from a cache, so a retried
/// or re-sent message does not read them again.
pub async fn summarize_images(
    images: &[ImageAttachment],
    options: &SummaryOptions,
) -> Result<Vec<String>, String> {
    summarize_images_with(&SystemOcr, &CACHE, images, options).await
}

/// [`summarize_images`] with the OCR and the cache handed in.
pub async fn summarize_images_with(
    recognizer: &dyn TextRecognizer,
    cache: &SummaryCache,
    images: &[ImageAttachment],
    options: &SummaryOptions,
) -> Result<Vec<String>, String> {
    let scale = options.scale.unwrap_or(1.0);
    let keys: Vec<String> = images.iter().map(|image| cache_key(image, scale)).collect();
    let pending: Vec<usize> = (0..images.len())
        .filter(|&i| cache.get(&keys[i]).is_none())
        .collect();
    let mut computed: HashMap<String, String> = HashMap::new();

    if !pending.is_empty() {
        let dir = ScratchDir::create()?;
        let jobs: Vec<(usize, String, ImageAttachment)> = pending
            .iter()
            .map(|&i| (i, keys[i].clone(), images[i].clone()))
            .collect();
        let dir_path = dir.0.clone();
        let prepared: Vec<Prepared> = tokio::task::spawn_blocking(move || {
            jobs.into_iter()
                .map(|(index, key, image)| prepare(index, key, &image, &dir_path))
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .map_err(|error| error.to_string())??;

        let readable: Vec<usize> = (0..prepared.len())
            .filter(|&i| prepared[i].size.is_some())
            .collect();
        let ocr_images: Vec<OcrImage> = readable
            .iter()
            .map(|&i| {
                let (width, height) = prepared[i].size.expect("readable");
                OcrImage {
                    path: prepared[i].path.clone(),
                    width,
                    height,
                }
            })
            .collect();
        let ocr_results = recognizer.recognize(&ocr_images).await;
        let described: Vec<(String, String)> = {
            let work: Vec<(Prepared, Option<OcrResult>)> = prepared
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    let ocr = readable
                        .iter()
                        .position(|&r| r == i)
                        .and_then(|at| ocr_results.get(at).cloned());
                    (p, ocr)
                })
                .collect();
            tokio::task::spawn_blocking(move || {
                work.into_iter()
                    .map(|(p, ocr)| {
                        let texts = text_items(ocr.as_ref().filter(|o| o.error.is_none()));
                        let analysis = p
                            .pixels
                            .as_ref()
                            .map(|pixels| analyze_pixels(pixels, &texts));
                        let summary = format_summary(&scale_input(
                            SummaryInput {
                                file_name: p.file_name.clone(),
                                format: p
                                    .format
                                    .map_or(p.mime_type.clone(), |f| f.name().to_string()),
                                width: p.size.map(|s| s.0),
                                height: p.size.map(|s| s.1),
                                analysis,
                                analysis_note: p.note.clone(),
                                ocr,
                                texts,
                            },
                            scale,
                        ));
                        (p.key, summary)
                    })
                    .collect()
            })
            .await
            .map_err(|error| error.to_string())?
        };
        for (key, summary) in described {
            cache.insert(key.clone(), summary.clone());
            computed.insert(key, summary);
        }
    }
    Ok(keys
        .iter()
        .map(|key| {
            computed
                .get(key)
                .cloned()
                .or_else(|| cache.get(key))
                .unwrap_or_default()
        })
        .collect())
}

/// A message's images as content blocks: image blocks, or with `as_text` (a text-only model) one text
/// block describing each. A description that fails still never lets the image through to a model that
/// would fail on it.
pub async fn image_blocks(images: &[ImageAttachment], as_text: bool) -> Vec<Value> {
    image_blocks_with(images, as_text, |images| async move {
        summarize_images(&images, &SummaryOptions::default()).await
    })
    .await
}

/// [`image_blocks`] with the description handed in.
pub async fn image_blocks_with<F, Fut>(
    images: &[ImageAttachment],
    as_text: bool,
    describe: F,
) -> Vec<Value>
where
    F: FnOnce(Vec<ImageAttachment>) -> Fut,
    Fut: Future<Output = Result<Vec<String>, String>>,
{
    if !as_text {
        return images
            .iter()
            .map(|image| {
                json!({ "type": "image", "source": { "type": "base64", "media_type": image.mime_type, "data": image.base64 } })
            })
            .collect();
    }
    match describe(images.to_vec()).await {
        Ok(texts) => texts
            .into_iter()
            .map(|text| json!({ "type": "text", "text": text }))
            .collect(),
        Err(reason) => {
            tracing::error!("Could not describe the images: {reason}");
            vec![json!({
                "type": "text",
                "text": format!(
                    "[{} attached image(s) left out: the current model does not read images, and AI Bridge could not describe them ({}).]",
                    images.len(),
                    reason
                ),
            })]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::ocr::{OcrLine, OcrWord};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A small settings dialog: a page, a white card with a 1px border, and two buttons in a row where
    /// the second sits 4px lower than the first.
    fn dialog() -> Pixels {
        let (width, height) = (400usize, 200usize);
        let mut data = vec![0u8; width * height * 4];
        let inside = |x: usize, y: usize, x0: usize, y0: usize, w: usize, h: usize| {
            x >= x0 && x < x0 + w && y >= y0 && y < y0 + h
        };
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = if inside(x, y, 200, 140, 80, 30) {
                    [229, 231, 235]
                } else if inside(x, y, 290, 144, 80, 30) {
                    [37, 99, 235]
                } else if inside(x, y, 21, 21, 358, 158) {
                    [255, 255, 255]
                } else if inside(x, y, 20, 20, 360, 160) {
                    [192, 196, 204]
                } else {
                    [245, 246, 248]
                };
                data[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        Pixels {
            width,
            height,
            data,
        }
    }

    fn png_of(pixels: &Pixels) -> Vec<u8> {
        let img = image::RgbaImage::from_raw(
            pixels.width as u32,
            pixels.height as u32,
            pixels.data.clone(),
        )
        .unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn text(text: &str, x: i64, y: i64, w: i64, h: i64) -> TextItem {
        TextItem {
            text: text.to_string(),
            bounds: Bounds { x, y, w, h },
        }
    }

    fn word(text: &str, x: f64, y: f64, w: f64, h: f64) -> OcrWord {
        OcrWord {
            text: text.to_string(),
            x,
            y,
            w,
            h,
        }
    }

    fn ocr_saying(words: Vec<OcrWord>) -> OcrResult {
        OcrResult {
            engine: "Fake OCR".to_string(),
            language: Some("en-US".to_string()),
            lines: words
                .into_iter()
                .map(|w| OcrLine { words: vec![w] })
                .collect(),
            error: None,
        }
    }

    struct FakeOcr {
        result: OcrResult,
        calls: AtomicUsize,
    }

    impl FakeOcr {
        fn saying(result: OcrResult) -> Self {
            Self {
                result,
                calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl TextRecognizer for FakeOcr {
        async fn recognize(&self, images: &[OcrImage]) -> Vec<OcrResult> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            images.iter().map(|_| self.result.clone()).collect()
        }
    }

    async fn summary_of(ocr: &FakeOcr, pixels: &Pixels, name: &str, scale: Option<f64>) -> String {
        let image = ImageAttachment {
            file_name: name.to_string(),
            mime_type: "image/png".to_string(),
            base64: b64(&png_of(pixels)),
        };
        summarize_images_with(
            ocr,
            &SummaryCache::new(),
            &[image],
            &SummaryOptions { scale },
        )
        .await
        .unwrap()
        .remove(0)
    }

    /// A GIF of 4x2 pixels (red, red, blue, blue / red, red, blue, blue) written by hand: each pair of
    /// pixels follows a clear code, so the code table never grows past the 3-bit codes.
    fn tiny_gif() -> Vec<u8> {
        let mut bits: Vec<(u32, u32)> = Vec::new();
        for pair in [0u32, 1, 0, 1] {
            bits.extend([(4, 3), (pair, 3), (pair, 3)]);
        }
        bits.push((5, 3));
        let (mut packed, mut acc, mut n) = (Vec::new(), 0u32, 0u32);
        for (value, width) in bits {
            acc |= value << n;
            n += width;
            while n >= 8 {
                packed.push((acc & 0xff) as u8);
                acc >>= 8;
                n -= 8;
            }
        }
        if n > 0 {
            packed.push(acc as u8);
        }
        let mut gif = b"GIF89a".to_vec();
        gif.extend([4, 0, 2, 0, 0x80, 0, 0]); // 4x2, a global table of 2 colors
        gif.extend([0xff, 0, 0, 0, 0, 0xff]); // red, blue
        gif.extend([0x2c, 0, 0, 0, 0, 4, 0, 2, 0, 0]); // the one image
        gif.push(2); // minimum code size
        gif.push(packed.len() as u8);
        gif.extend(packed);
        gif.extend([0, 0x3b]);
        gif
    }

    #[test]
    fn decodes_png_jpeg_and_the_first_frame_of_a_gif() {
        let pixels = dialog();
        let png = decode_image(&png_of(&pixels)).unwrap().unwrap();
        assert_eq!((png.width, png.height), (400, 200));
        assert_eq!(png.data, pixels.data);

        let img = image::RgbImage::from_fn(400, 200, |x, y| {
            let i = (y as usize * 400 + x as usize) * 4;
            image::Rgb([pixels.data[i], pixels.data[i + 1], pixels.data[i + 2]])
        });
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&img)
            .unwrap();
        let decoded = decode_image(jpeg.get_ref()).unwrap().unwrap();
        assert_eq!((decoded.width, decoded.height), (400, 200));
        // The blue button survives JPEG within a few levels.
        let i = (150 * 400 + 340) * 4;
        assert!((i32::from(decoded.data[i + 2]) - 235).abs() < 8);

        let gif = decode_image(&tiny_gif()).unwrap().unwrap();
        assert_eq!((gif.width, gif.height), (4, 2));
        assert_eq!(&gif.data[8..12], &[0, 0, 255, 255]);
    }

    #[test]
    fn gives_none_for_anything_else_and_an_error_for_a_broken_file() {
        assert_eq!(decode_image(b"not an image at all").unwrap(), None);
        let mut broken = png_of(&dialog());
        broken.truncate(60);
        assert!(decode_image(&broken).is_err());
    }

    #[test]
    fn nests_the_shapes_and_puts_each_text_in_the_shape_it_sits_in() {
        let analysis = analyze_pixels(&dialog(), &[text("Save", 325, 152, 30, 12)]);
        let describe = |i: usize| {
            let r = &analysis.regions[i];
            format!(
                "{} {},{} {}x{}",
                r.kind.name(),
                r.bounds.x,
                r.bounds.y,
                r.bounds.w,
                r.bounds.h
            )
        };
        let find = |f: &dyn Fn(&Region) -> bool| analysis.regions.iter().position(f).unwrap();
        let page = find(&|r| r.color == 0xf5f6f8);
        let frame = find(&|r| r.kind == RegionKind::Frame);
        let card = find(&|r| r.color == 0xffffff);
        let blue = find(&|r| r.color == 0x2563eb);
        assert_eq!(describe(page), "area 0,0 400x200");
        assert_eq!(describe(frame), "frame 20,20 360x160");
        assert_eq!(describe(card), "area 21,21 358x158");
        assert_eq!(describe(blue), "area 290,144 80x30");
        assert_eq!(analysis.regions[frame].parent, page as isize);
        assert_eq!(analysis.regions[card].parent, frame as isize);
        assert_eq!(analysis.regions[blue].parent, card as isize);
        assert_eq!(analysis.regions[blue].texts, ["Save"]);
        assert_eq!(analysis.factor, 1);
    }

    #[test]
    fn averages_a_very_large_image_down_before_tracing_it() {
        let (width, height) = (4000usize, 3000usize);
        let pixels = Pixels {
            width,
            height,
            data: vec![255; width * height * 4],
        };
        assert_eq!(analyze_pixels(&pixels, &[]).factor, 2);
    }

    #[test]
    fn splits_a_line_where_its_words_are_far_apart() {
        let items = text_items(Some(&OcrResult {
            engine: "Fake OCR".to_string(),
            lines: vec![OcrLine {
                words: vec![
                    word("File", 10.0, 5.0, 30.0, 12.0),
                    word("name", 44.0, 5.0, 36.0, 12.0),
                    word("Help", 300.0, 6.0, 30.0, 12.0),
                ],
            }],
            ..Default::default()
        }));
        assert_eq!(
            items,
            [
                text("File name", 10, 5, 70, 12),
                text("Help", 300, 6, 30, 12)
            ]
        );
    }

    #[test]
    fn math_round_rounds_halves_up_and_slices_count_utf16_units() {
        assert_eq!(js_round(162.5), 163.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(2.4999), 2.0);
        assert_eq!(slice_utf16("abc", 2), "ab");
        // An emoji is two UTF-16 units: a cut through it becomes the replacement character.
        assert_eq!(slice_utf16("a\u{1F600}", 2), "a\u{FFFD}");
        assert_eq!(slice_utf16("a\u{1F600}", 3), "a\u{1F600}");
    }

    #[test]
    fn reads_base64_as_node_does() {
        assert_eq!(decode_base64("ZmFrZQ=="), b"fake");
        assert_eq!(decode_base64("ZmFrZQ"), b"fake");
        assert_eq!(decode_base64("Zm Fr\nZQ=="), b"fake");
        assert_eq!(decode_base64("-_-_"), decode_base64("+/+/"));
        assert!(decode_base64("").is_empty());
    }

    #[tokio::test]
    async fn writes_text_layout_and_the_near_miss_into_one_block() {
        let ocr = FakeOcr::saying(ocr_saying(vec![word("Save", 325.0, 152.0, 30.0, 12.0)]));
        let summary = summary_of(&ocr, &dialog(), "dialog.png", None).await;
        assert!(
            summary
                .starts_with("<image-summary file=\"dialog.png\" format=\"PNG\" size=\"400x200\">"),
            "{summary}"
        );
        assert!(summary.contains("Text (Fake OCR, read as en-US"));
        assert!(summary.contains("- \"Save\" 325,152 30x12"));
        assert!(
            summary.contains("      - area #2563EB 290,144 80x30 \"Save\""),
            "{summary}"
        );
        assert!(summary.contains(
            "area #E5E7EB 200,140 80x30 and area #2563EB 290,144 80x30 \"Save\": top 140 vs 144, bottom 170 vs 174"
        ));
        assert!(summary.contains("Color grid (16x8 cells"));
        assert!(summary.trim_end().ends_with("</image-summary>"));
    }

    #[tokio::test]
    async fn scales_every_position_as_for_a_screenshot_read_from_a_sharper_capture() {
        let ocr = FakeOcr::saying(ocr_saying(vec![word("Save", 325.0, 152.0, 30.0, 12.0)]));
        let mut pixels = dialog();
        pixels.data[0] = 3;
        let summary = summary_of(&ocr, &pixels, "screen.png", Some(0.5)).await;
        assert!(
            summary
                .starts_with("<image-summary file=\"screen.png\" format=\"PNG\" size=\"200x100\">"),
            "{summary}"
        );
        assert!(summary.contains("- \"Save\" 163,76 15x6"), "{summary}");
        assert!(summary.contains("area #2563EB 145,72 40x15 \"Save\""));
        assert!(summary.contains(": top 70 vs 72, bottom 85 vs 87"));
    }

    #[tokio::test]
    async fn reads_an_image_once_and_answers_from_the_cache_after_that() {
        let ocr = FakeOcr::saying(ocr_saying(vec![]));
        let cache = SummaryCache::new();
        let image = ImageAttachment {
            file_name: "again.png".into(),
            mime_type: "image/png".into(),
            base64: b64(&png_of(&dialog())),
        };
        let first = summarize_images_with(
            &ocr,
            &cache,
            std::slice::from_ref(&image),
            &SummaryOptions::default(),
        )
        .await
        .unwrap();
        let second = summarize_images_with(
            &ocr,
            &cache,
            std::slice::from_ref(&image),
            &SummaryOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(second, first);
        assert_eq!(ocr.calls.load(Ordering::SeqCst), 1);
        // The same image at another scale is another description.
        summarize_images_with(&ocr, &cache, &[image], &SummaryOptions { scale: Some(0.5) })
            .await
            .unwrap();
        assert_eq!(ocr.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn still_reads_the_text_of_a_webp_which_it_does_not_decode() {
        let ocr = FakeOcr::saying(ocr_saying(vec![word("Hello", 1.0, 2.0, 3.0, 4.0)]));
        // A lossless WebP header for a 640x480 image; nothing after it is read.
        let mut webp = vec![0u8; 40];
        webp[..4].copy_from_slice(b"RIFF");
        webp[8..16].copy_from_slice(b"WEBPVP8L");
        webp[20] = 0x2f;
        webp[21..25].copy_from_slice(&(639u32 | (479 << 14)).to_le_bytes());
        let image = ImageAttachment {
            file_name: "shot.webp".into(),
            mime_type: "image/webp".into(),
            base64: b64(&webp),
        };
        let summary = summarize_images_with(
            &ocr,
            &SummaryCache::new(),
            &[image],
            &SummaryOptions::default(),
        )
        .await
        .unwrap()
        .remove(0);
        assert!(
            summary.contains("format=\"WebP\" size=\"640x480\""),
            "{summary}"
        );
        assert!(summary.contains("- \"Hello\" 1,2 3x4"));
        assert!(summary.contains("Layout and colors: not available (WebP is not decoded here)."));
    }

    #[tokio::test]
    async fn says_why_the_text_is_missing_when_ocr_fails() {
        let ocr = FakeOcr::saying(OcrResult {
            engine: "Tesseract".into(),
            error: Some("no OCR engine found".into()),
            ..Default::default()
        });
        let summary = summary_of(&ocr, &dialog(), "x.png", None).await;
        assert!(summary.contains("Text: not read (Tesseract: no OCR engine found)."));
        assert!(summary.contains("area #2563EB 290,144 80x30"));
    }

    #[tokio::test]
    async fn something_that_is_not_an_image_is_described_as_such_and_not_sent_to_ocr() {
        let ocr = FakeOcr::saying(ocr_saying(vec![]));
        let image = ImageAttachment {
            file_name: "a\"<b>.txt".into(),
            mime_type: "text/plain".into(),
            base64: b64(b"hello there"),
        };
        let summary = summarize_images_with(
            &ocr,
            &SummaryCache::new(),
            &[image],
            &SummaryOptions::default(),
        )
        .await
        .unwrap()
        .remove(0);
        assert!(
            summary.starts_with("<image-summary file=\"a__b_.txt\" format=\"text/plain\">"),
            "{summary}"
        );
        assert!(summary.contains("Text: not read."));
        assert!(summary
            .contains("Layout and colors: not available (not a PNG, JPEG, GIF or WebP image)."));
    }

    #[tokio::test]
    async fn keeps_image_blocks_for_a_model_that_reads_images() {
        let image = ImageAttachment {
            file_name: "a.png".into(),
            mime_type: "image/png".into(),
            base64: "ZmFrZQ==".into(),
        };
        assert_eq!(
            image_blocks(&[image], false).await,
            vec![
                json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "ZmFrZQ==" } })
            ]
        );
    }

    #[tokio::test]
    async fn turns_each_image_into_its_description_for_a_text_only_model() {
        let image = ImageAttachment {
            file_name: "a.png".into(),
            mime_type: "image/png".into(),
            base64: "ZmFrZQ==".into(),
        };
        let blocks = image_blocks_with(&[image.clone(), image], true, |images| async move {
            Ok(images
                .iter()
                .enumerate()
                .map(|(i, _)| format!("summary {i}"))
                .collect())
        })
        .await;
        assert_eq!(
            blocks,
            vec![
                json!({"type": "text", "text": "summary 0"}),
                json!({"type": "text", "text": "summary 1"})
            ]
        );
    }

    #[tokio::test]
    async fn leaves_the_images_out_rather_than_sending_them_when_the_description_fails() {
        let image = ImageAttachment {
            file_name: "a.png".into(),
            mime_type: "image/png".into(),
            base64: "ZmFrZQ==".into(),
        };
        let blocks =
            image_blocks_with(&[image], true, |_| async { Err("disk full".to_string()) }).await;
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "text");
        assert!(blocks[0]["text"]
            .as_str()
            .unwrap()
            .contains("could not describe them (disk full)"));
    }

    #[test]
    fn the_cache_forgets_the_oldest_entry_past_its_size() {
        let cache = SummaryCache::new();
        for i in 0..=CACHE_SIZE {
            cache.insert(format!("k{i}"), format!("v{i}"));
        }
        assert_eq!(cache.get("k0"), None);
        assert_eq!(cache.get("k1").as_deref(), Some("v1"));
        assert_eq!(
            cache.get(&format!("k{CACHE_SIZE}")).as_deref(),
            Some(format!("v{CACHE_SIZE}").as_str())
        );
        // Setting a key again keeps its place and takes the new value.
        cache.insert("k1".into(), "new".into());
        assert_eq!(cache.get("k1").as_deref(), Some("new"));
    }

    #[test]
    fn a_wide_image_gets_a_grid_that_follows_its_shape() {
        // 256x64: 16 columns along the longer side and a quarter as many rows.
        let (width, height) = (256usize, 64usize);
        let mut data = vec![255u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 4;
                data[i] = x as u8;
                data[i + 1] = 255 - x as u8;
                data[i + 2] = ((x * 7) % 256) as u8;
            }
        }
        let analysis = analyze_pixels(
            &Pixels {
                width,
                height,
                data,
            },
            &[],
        );
        assert_eq!(
            (
                analysis.grid.cols,
                analysis.grid.rows,
                analysis.grid.cell_w,
                analysis.grid.cell_h
            ),
            (16, 4, 16, 16)
        );
        let lines = format_analysis(&analysis, "PNG");
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("Color grid (16x4 cells of about 16x16 px")),
            "{lines:?}"
        );
        assert_eq!(
            lines.iter().filter(|l| l.len() == 16 * 7 - 1).count(),
            4,
            "{lines:?}"
        );
    }

    #[test]
    fn an_image_of_one_color_has_one_area_and_a_one_color_palette() {
        let data: Vec<u8> = std::iter::repeat_n([200u8, 200, 200, 255], 64 * 64)
            .flatten()
            .collect();
        let lines = format_analysis(
            &analyze_pixels(
                &Pixels {
                    width: 64,
                    height: 64,
                    data,
                },
                &[],
            ),
            "PNG",
        );
        assert!(
            lines.iter().any(|l| l == "- area #C8C8C8 0,0 64x64"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l == "Colors: #C8C8C8 100%"),
            "{lines:?}"
        );
    }

    #[test]
    fn an_image_of_noise_has_no_shape_and_no_dominant_color() {
        // Every pixel a different color, so no run of one color and no color over 1%.
        let (width, height) = (96usize, 96usize);
        let mut data = vec![255u8; width * height * 4];
        let mut seed = 12345u32;
        for i in 0..width * height {
            for c in 0..3 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                data[i * 4 + c] = (seed >> 24) as u8;
            }
        }
        let lines = format_analysis(
            &analyze_pixels(
                &Pixels {
                    width,
                    height,
                    data,
                },
                &[],
            ),
            "PNG",
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "Layout: no clear one-color shapes."),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("Colors: no one color covers 1%")),
            "{lines:?}"
        );
    }
}
