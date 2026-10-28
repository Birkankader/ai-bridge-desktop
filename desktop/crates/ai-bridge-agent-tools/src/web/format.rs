//! What the web tools tell the model, in text: a page as its elements with boxes and styles plus the
//! layout slips found in them, the console, and a shader's output as numbers.
//!
//! Ports `backend/src/agent-tools/web/format.ts`.

use ai_bridge_core::images::summary::{
    analyze_pixels, decode_base64, decode_image, format_analysis,
};

use super::browser::ConsoleEntry;
use super::page_scripts::{LayoutNode, LayoutSnapshot, ShaderMode, ShaderResult};
use crate::jsfmt::{js_num, js_round, json_string, slice_utf16, to_fixed};
use crate::layout::{outside_by, overlap_size, sibling_pairs, Axis, Box4, Boxed};

fn num(value: f64) -> String {
    if value.fract() == 0.0 {
        js_num(value)
    } else {
        to_fixed(value, 1)
    }
}

fn box_text(b: &Box4) -> String {
    format!("{},{} {}x{}", num(b[0]), num(b[1]), num(b[2]), num(b[3]))
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

/// `rgb()` and `rgba()` as #RRGGBB(AA); other color syntaxes (oklch, color()) stay as they are.
pub fn css_color(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while !rest.is_empty() {
        let start = match (rest.find("rgba("), rest.find("rgb(")) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let open = start
            + if rest[start..].starts_with("rgba(") {
                5
            } else {
                4
            };
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let inner = &rest[open..open + close];
        let whole = &rest[start..open + close + 1];
        out.push_str(&rest[..start]);
        out.push_str(&rgb_to_hex(inner).unwrap_or_else(|| whole.to_string()));
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

fn rgb_to_hex(inner: &str) -> Option<String> {
    let parts: Vec<f64> = inner
        .split(|c: char| c.is_whitespace() || c == ',' || c == '/')
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().unwrap_or(f64::NAN))
        .collect();
    if parts.len() < 3 || parts[..3].iter().any(|n| !n.is_finite()) {
        return None;
    }
    let hex = |n: f64| format!("{:02X}", js_round(n.clamp(0.0, 255.0)) as u32);
    let alpha = if parts.len() >= 4 && parts[3] < 1.0 {
        hex(parts[3] * 255.0)
    } else {
        String::new()
    };
    Some(format!(
        "#{}{}{}{}",
        hex(parts[0]),
        hex(parts[1]),
        hex(parts[2]),
        alpha
    ))
}

fn short_name(name: &str) -> &str {
    match name {
        "background-color" => "bg",
        "background-image" => "bg-image",
        "border-radius" => "radius",
        "justify-content" => "justify",
        "align-items" => "align",
        "align-self" => "self",
        "flex-grow" => "grow",
        "flex-wrap" => "wrap",
        "grid-template-columns" => "columns",
        "z-index" => "z",
        other => other,
    }
}

/// 656.0625px as 656.1px.
fn short_px(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        if let Some(end) = match_long_px(bytes, i) {
            out.push_str(&value[copied..i]);
            let number: f64 = value[i..end - 2].parse().unwrap_or(0.0);
            out.push_str(&js_num(js_round(number * 10.0) / 10.0));
            out.push_str("px");
            i = end;
            copied = end;
        } else {
            i += 1;
        }
    }
    out.push_str(&value[copied..]);
    out
}

/// The end of a match of `-?\d+\.\d{2,}px` starting at `start`.
fn match_long_px(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    if bytes.get(i) == Some(&b'-') {
        i += 1;
    }
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let whole = digits(i);
    if whole == 0 {
        return None;
    }
    i += whole;
    if bytes.get(i) != Some(&b'.') {
        return None;
    }
    i += 1;
    let fraction = digits(i);
    if fraction < 2 {
        return None;
    }
    i += fraction;
    (bytes.get(i) == Some(&b'p') && bytes.get(i + 1) == Some(&b'x')).then_some(i + 2)
}

pub fn css_text(css: &super::page_scripts::Css) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (name, value) in &css.0 {
        if name == "flex-direction" {
            continue;
        }
        if name == "display" {
            match css.get("flex-direction").filter(|d| !d.is_empty()) {
                Some(direction) if value.contains("flex") => {
                    parts.push(format!("{value} {direction}"))
                }
                _ => parts.push(value.clone()),
            }
        } else {
            parts.push(format!(
                "{} {}",
                short_name(name),
                short_px(&css_color(value))
            ));
        }
    }
    parts.join(" \u{b7} ")
}

pub fn node_name(node: &LayoutNode) -> String {
    let mut name = format!("{} {}", node.ref_, node.tag);
    if let Some(id) = non_empty(&node.id) {
        name.push('#');
        name.push_str(id);
    }
    for class in node.classes.iter().flatten() {
        name.push('.');
        name.push_str(class);
    }
    if let Some(role) = non_empty(&node.role) {
        name.push_str(&format!("[role={role}]"));
    }
    if let Some(kind) = non_empty(&node.type_) {
        name.push_str(&format!("[type={kind}]"));
    }
    if let Some(text) = non_empty(&node.text) {
        name.push_str(&format!(" {}", json_string(text)));
    } else if let Some(label) = non_empty(&node.label) {
        name.push_str(&format!(" ({})", json_string(label)));
    }
    name
}

fn node_line(node: &LayoutNode) -> String {
    let mut flags: Vec<String> = Vec::new();
    if let (Some(_), Some(label)) = (non_empty(&node.text), non_empty(&node.label)) {
        flags.push(format!("label {}", json_string(label)));
    }
    if let Some(placeholder) = non_empty(&node.placeholder) {
        flags.push(format!("placeholder {}", json_string(placeholder)));
    }
    if node.disabled == Some(true) {
        flags.push("disabled".to_string());
    }
    if let Some(checked) = node.checked {
        flags.push(if checked { "checked" } else { "unchecked" }.to_string());
    }
    let css = css_text(&node.css);
    let mut line = vec![format!("{} {}", node_name(node), box_text(&node.box_))];
    line.extend(flags);
    if !css.is_empty() {
        line.push(css);
    }
    line.join(" \u{b7} ")
}

const LAYOUT_PROPS: [&str; 13] = [
    "margin",
    "padding",
    "border",
    "font",
    "line-height",
    "vertical-align",
    "align-self",
    "position",
    "top",
    "bottom",
    "left",
    "right",
    "transform",
];

/// Siblings side by side or stacked whose edges miss each other by up to 6 px, with the styles that differ.
pub fn element_near_misses(nodes: &[LayoutNode]) -> Vec<String> {
    let mut out = Vec::new();
    let off = |d: f64| d.abs() >= 0.5 && d.abs() <= 6.0;
    let boxed: Vec<Boxed> = nodes
        .iter()
        .map(|n| Boxed {
            parent: n.parent,
            box4: n.box_,
        })
        .collect();
    for pair in sibling_pairs(&boxed, &|i| {
        nodes[i].box_[2] >= 8.0 && nodes[i].box_[3] >= 8.0
    }) {
        let (a, b) = (&nodes[pair.a], &nodes[pair.b]);
        let [ax, ay, aw, ah] = a.box_;
        let [bx, by, bw, bh] = b.box_;
        let mut notes: Vec<String> = Vec::new();
        if pair.axis == Axis::Row {
            if off(pair.start) {
                notes.push(format!("top {} vs {}", num(ay), num(by)));
            }
            if off(pair.end) {
                notes.push(format!("bottom {} vs {}", num(ay + ah), num(by + bh)));
            }
            if off(pair.size) {
                notes.push(format!("height {} vs {}", num(ah), num(bh)));
            }
        } else {
            if off(pair.start) {
                notes.push(format!("left {} vs {}", num(ax), num(bx)));
            }
            if off(pair.end) {
                notes.push(format!("right {} vs {}", num(ax + aw), num(bx + bw)));
            }
            if off(pair.size) {
                notes.push(format!("width {} vs {}", num(aw), num(bw)));
            }
        }
        if notes.is_empty() {
            continue;
        }
        let differ: Vec<String> = LAYOUT_PROPS
            .iter()
            .filter(|prop| a.css.get(prop).unwrap_or("") != b.css.get(prop).unwrap_or(""))
            .map(|prop| {
                format!(
                    "{} {} vs {}",
                    prop,
                    a.css.get(prop).unwrap_or("(none)"),
                    b.css.get(prop).unwrap_or("(none)")
                )
            })
            .collect();
        out.push(format!(
            "{} and {}: {}{}",
            node_name(a),
            node_name(b),
            notes.join(", "),
            if differ.is_empty() {
                String::new()
            } else {
                format!("; styles that differ: {}", differ.join(", "))
            }
        ));
        if out.len() >= 12 {
            break;
        }
    }
    out
}

fn rounded1(value: f64) -> f64 {
    js_round(value * 10.0) / 10.0
}

/// Layout slips besides near misses: cut-off content, children out of their parent, overlaps, sideways scrolling.
pub fn layout_findings(snapshot: &LayoutSnapshot) -> Vec<String> {
    let nodes = &snapshot.nodes;
    let mut out: Vec<String> = Vec::new();
    for node in nodes {
        let Some(o) = &node.overflow else { continue };
        if o.kind == "cut" {
            out.push(format!(
                "{}: content {}x{} is cut off to {}x{} (overflow {}{})",
                node_name(node),
                js_num(o.width),
                js_num(o.height),
                js_num(o.client_width),
                js_num(o.client_height),
                node.css.get("overflow").unwrap_or("hidden"),
                node.css
                    .get("text-overflow")
                    .filter(|v| !v.is_empty())
                    .map_or(String::new(), |v| format!(", {v}"))
            ));
        } else if o.kind == "spills" {
            out.push(format!(
                "{}: content {}x{} spills out of its {}x{} box",
                node_name(node),
                js_num(o.width),
                js_num(o.height),
                js_num(o.client_width),
                js_num(o.client_height)
            ));
        }
    }
    let positioned = |node: &LayoutNode| {
        let position = node.css.get("position").unwrap_or("");
        position.contains("absolute") || position.contains("fixed")
    };
    for node in nodes {
        let Some(parent) = (node.parent >= 0).then(|| &nodes[node.parent as usize]) else {
            continue;
        };
        let clips = {
            let overflow = parent.css.get("overflow").unwrap_or("");
            ["hidden", "clip", "auto", "scroll"]
                .iter()
                .any(|w| overflow.contains(w))
        };
        if positioned(node) || clips || parent.tag == "body" || parent.tag == "html" {
            continue;
        }
        let outside: Vec<String> = outside_by(node.box_, parent.box_)
            .into_iter()
            .filter(|(_, d)| *d > 1.0)
            .map(|(side, d)| format!("{} px on the {}", num(rounded1(d)), side.name()))
            .collect();
        if !outside.is_empty() {
            out.push(format!(
                "{} sticks out of {} by {}",
                node_name(node),
                node_name(parent),
                outside.join(", ")
            ));
        }
    }
    let mut order: Vec<isize> = Vec::new();
    let mut by_parent: std::collections::HashMap<isize, Vec<&LayoutNode>> =
        std::collections::HashMap::new();
    for node in nodes {
        if !by_parent.contains_key(&node.parent) {
            order.push(node.parent);
        }
        by_parent.entry(node.parent).or_default().push(node);
    }
    let mut overlaps = 0;
    for parent in order {
        let siblings = &by_parent[&parent];
        for i in 0..siblings.len() {
            if overlaps >= 8 {
                break;
            }
            for j in i + 1..siblings.len() {
                if overlaps >= 8 {
                    break;
                }
                let (a, b) = (siblings[i], siblings[j]);
                if non_empty(&a.text).is_none() && non_empty(&b.text).is_none() {
                    continue;
                }
                let (ix, iy) = overlap_size(a.box_, b.box_);
                if ix > 2.0 && iy > 2.0 {
                    out.push(format!(
                        "{} and {} overlap by {}x{} px",
                        node_name(a),
                        node_name(b),
                        num(rounded1(ix)),
                        num(rounded1(iy))
                    ));
                    overlaps += 1;
                }
            }
        }
    }
    let vw = snapshot.viewport[0];
    if snapshot.document[0] > vw + 1.0 {
        let mut wide: Vec<&LayoutNode> = nodes
            .iter()
            .filter(|n| n.box_[0] + n.box_[2] > vw + 1.0)
            .collect();
        wide.sort_by(|a, b| (b.box_[0] + b.box_[2]).total_cmp(&(a.box_[0] + a.box_[2])));
        let widest: Vec<String> = wide
            .iter()
            .take(3)
            .map(|n| format!("{} reaches x={}", node_name(n), num(n.box_[0] + n.box_[2])))
            .collect();
        out.push(format!(
            "The page is {} px wide in a {} px viewport, so it scrolls sideways{}",
            js_num(snapshot.document[0]),
            js_num(vw),
            if widest.is_empty() {
                String::new()
            } else {
                format!(": {}", widest.join("; "))
            }
        ));
    }
    out.truncate(30);
    out
}

pub fn format_console_summary(log: &[ConsoleEntry], limit: usize) -> Vec<String> {
    let errors: Vec<&ConsoleEntry> = log
        .iter()
        .filter(|e| e.level == "error" || e.level == "assert")
        .collect();
    let warnings = log.iter().filter(|e| e.level == "warn").count();
    if errors.is_empty() && warnings == 0 {
        let others = if log.is_empty() {
            String::new()
        } else {
            format!(
                " ({} other message{})",
                log.len(),
                if log.len() == 1 { "" } else { "s" }
            )
        };
        return vec![format!("Console: no errors or warnings{others}.")];
    }
    let mut out = vec![format!(
        "Console: {} error{}, {} warning{}{}.",
        errors.len(),
        if errors.len() == 1 { "" } else { "s" },
        warnings,
        if warnings == 1 { "" } else { "s" },
        if errors.len() > limit {
            format!(" (first {limit} errors below; page_console has all)")
        } else {
            String::new()
        }
    )];
    for entry in errors.iter().take(limit) {
        let first_line = entry.text.split('\n').next().unwrap_or("");
        out.push(format!(
            "- {}{}",
            slice_utf16(first_line, 300),
            non_empty(&entry.where_).map_or(String::new(), |w| format!(" ({w})"))
        ));
    }
    out
}

pub fn format_console(log: &[ConsoleEntry]) -> String {
    if log.is_empty() {
        return "The console is empty since the page was opened.".to_string();
    }
    log[log.len().saturating_sub(150)..]
        .iter()
        .map(|entry| {
            let where_ = match non_empty(&entry.where_) {
                Some(w) if !entry.text.contains(w) => format!(" ({w})"),
                _ => String::new(),
            };
            format!(
                "[{}] {}{}",
                entry.level,
                slice_utf16(&entry.text, 1000),
                where_
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_layout(snapshot: &LayoutSnapshot, status: Option<u16>) -> String {
    let [vw, vh] = snapshot.viewport;
    let [dw, dh] = snapshot.document;
    let scrolls = [
        if dh > vh + 1.0 { "down" } else { "" },
        if dw > vw + 1.0 { "sideways" } else { "" },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" and ");
    let scrolled = if snapshot.scroll[0] != 0.0 || snapshot.scroll[1] != 0.0 {
        format!(
            ", scrolled to {},{}",
            num(snapshot.scroll[0]),
            num(snapshot.scroll[1])
        )
    } else {
        String::new()
    };
    let mut out = vec![
        format!(
            "Page {} at {}{}: viewport {}x{}, page {}x{}{}{}.",
            json_string(&snapshot.title),
            snapshot.url,
            status.filter(|s| *s != 0).map_or(String::new(), |s| format!(" (HTTP {s})")),
            js_num(vw),
            js_num(vh),
            js_num(dw),
            js_num(dh),
            if scrolls.is_empty() { String::new() } else { format!(" (scrolls {scrolls})") },
            scrolled
        ),
        String::new(),
        "Elements (box x,y WxH in CSS pixels from the page's top-left; indented = inside the element above; a ref such as e12 can stand for a selector in the other tools):"
            .to_string(),
    ];
    let mut depth: Vec<usize> = Vec::with_capacity(snapshot.nodes.len());
    for node in &snapshot.nodes {
        let d = if node.parent >= 0 {
            depth[node.parent as usize] + 1
        } else {
            0
        };
        depth.push(d);
        out.push(format!("{}- {}", "  ".repeat(d), node_line(node)));
    }
    if snapshot.total > snapshot.nodes.len() {
        out.push(format!(
            "\u{2026} {} more elements not listed. Pass page_layout a target (selector or ref) to see one part.",
            snapshot.total - snapshot.nodes.len()
        ));
    }
    let misses = element_near_misses(&snapshot.nodes);
    if !misses.is_empty() {
        out.push(String::new());
        out.push(
            "Almost aligned (siblings whose edges differ by a few pixels, often a layout slip):"
                .to_string(),
        );
        out.extend(misses.iter().map(|m| format!("- {m}")));
    }
    let findings = layout_findings(snapshot);
    if !findings.is_empty() {
        out.push(String::new());
        out.push("Worth a look:".to_string());
        out.extend(findings.iter().map(|f| format!("- {f}")));
    }
    out.join("\n")
}

fn fixed(value: Option<f64>) -> String {
    match value {
        None => "NaN".to_string(),
        Some(v) if v.is_nan() => "NaN".to_string(),
        Some(v) if v.is_infinite() => if v > 0.0 { "Inf" } else { "-Inf" }.to_string(),
        Some(v) => to_fixed(v, 3),
    }
}

fn percent(count: f64, total: f64) -> String {
    let p = count / total * 100.0;
    if p >= 1.0 {
        format!("{}%", js_num(js_round(p)))
    } else if p > 0.0 {
        format!("{}%", to_fixed(p, 2))
    } else {
        "0%".to_string()
    }
}

/// "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device ...))" as "SwiftShader on the CPU".
fn renderer_name(renderer: &str) -> String {
    if renderer.to_lowercase().contains("swiftshader") {
        "SwiftShader on the CPU".to_string()
    } else {
        renderer.to_string()
    }
}

fn mode_name(mode: ShaderMode) -> &'static str {
    match mode {
        ShaderMode::Shadertoy => "a Shadertoy mainImage",
        ShaderMode::Glsl300 => "GLSL ES 3.00",
        ShaderMode::Glsl100 => "GLSL ES 1.00",
    }
}

/// A shader's result as text: compile errors with their lines, or the output's numbers, and for a
/// text-only model the image described.
pub fn format_shader(result: &ShaderResult, width: u32, height: u32, describe: bool) -> String {
    let renderer = renderer_name(&result.renderer);
    if !result.ok {
        let mut out = vec![format!(
            "The shader failed at the {} stage ({}{}):",
            result.stage.as_deref().unwrap_or("undefined"),
            mode_name(result.mode),
            if renderer.is_empty() {
                String::new()
            } else {
                format!(", {renderer}")
            }
        )];
        for error in result.errors.iter().flatten() {
            out.push(format!(
                "- {}{}{}",
                error.line.map_or(String::new(), |l| format!("line {l}: ")),
                error.message,
                non_empty(&error.source).map_or(String::new(), |s| format!("  \u{2190} {s}"))
            ));
        }
        return out.join("\n");
    }
    let mut out = vec![format!(
        "Drew {}x{} with WebGL2 ({}), as {}{}.",
        width,
        height,
        if renderer.is_empty() {
            "unknown renderer"
        } else {
            renderer.as_str()
        },
        mode_name(result.mode),
        if result.float {
            "; the raw float output is read, before the 0\u{2013}1 clamp"
        } else {
            "; read as 8-bit colors"
        }
    )];
    let set: Vec<&str> = result
        .uniforms
        .iter()
        .filter(|n| !result.unset.contains(n))
        .map(String::as_str)
        .collect();
    if !set.is_empty() {
        out.push(format!("Uniforms set: {}.", set.join(", ")));
    }
    if !result.unset.is_empty() {
        out.push(format!(
            "Uniforms left at 0 (pass them in uniforms): {}.",
            result.unset.join(", ")
        ));
    }
    if !result.samplers.is_empty() {
        out.push(format!(
            "Textures, which have no image here and read as black: {}.",
            result.samplers.join(", ")
        ));
    }
    let total = f64::from(width) * f64::from(height);
    let channels = ["r", "g", "b", "a"];
    for frame in &result.frames {
        out.push(String::new());
        out.push(format!(
            "Frame at time {} s ({} ms):",
            js_num(frame.time),
            js_num(frame.ms)
        ));
        let at = |values: &[Option<f64>], i: usize| values.get(i).copied().flatten();
        out.push(format!(
            "  Output: {}.",
            channels
                .iter()
                .enumerate()
                .map(|(i, c)| format!(
                    "{c} {}..{} (mean {})",
                    fixed(at(&frame.min, i)),
                    fixed(at(&frame.max, i)),
                    fixed(at(&frame.mean, i))
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        let outside: Vec<String> = channels
            .iter()
            .enumerate()
            .flat_map(|(i, c)| {
                [
                    frame
                        .above
                        .get(i)
                        .filter(|n| **n != 0.0)
                        .map(|n| format!("{c} above 1 in {}", percent(*n, total))),
                    frame
                        .below
                        .get(i)
                        .filter(|n| **n != 0.0)
                        .map(|n| format!("{c} below 0 in {}", percent(*n, total))),
                ]
            })
            .flatten()
            .collect();
        if !outside.is_empty() && result.float {
            out.push(format!(
                "  Outside 0\u{2013}1 (clamped on screen): {} of the pixels.",
                outside.join(", ")
            ));
        }
        if frame.nan != 0.0 || frame.inf != 0.0 {
            out.push(format!(
                "  {}{}{}; drawn black here, undefined on a real GPU.",
                if frame.nan != 0.0 {
                    format!(
                        "NaN in {} pixels ({})",
                        js_num(frame.nan),
                        percent(frame.nan, total)
                    )
                } else {
                    String::new()
                },
                if frame.nan != 0.0 && frame.inf != 0.0 {
                    ", "
                } else {
                    ""
                },
                if frame.inf != 0.0 {
                    format!(
                        "infinity in {} pixels ({})",
                        js_num(frame.inf),
                        percent(frame.inf, total)
                    )
                } else {
                    String::new()
                }
            ));
        }
        out.push(format!(
            "  Samples (fragCoord x,y from the bottom-left \u{2192} r, g, b, a): {}.",
            frame
                .samples
                .iter()
                .map(|s| format!(
                    "{} {},{} \u{2192} {}",
                    s.name,
                    js_num(s.x),
                    js_num(s.y),
                    s.rgba
                        .iter()
                        .map(|v| fixed(*v))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .collect::<Vec<_>>()
                .join("; ")
        ));
        if describe {
            if let Ok(Some(pixels)) = decode_image(&decode_base64(&frame.png)) {
                out.push("  The image (positions here from the top-left, y down; the color channels only):".to_string());
                out.extend(
                    format_analysis(&analyze_pixels(&pixels, &[]), "PNG")
                        .into_iter()
                        .map(|line| {
                            if line.is_empty() {
                                line
                            } else {
                                format!("  {line}")
                            }
                        }),
                );
            }
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::page_scripts::{Css, Overflow, ShaderFrame, ShaderSample};

    fn node(ref_: &str, parent: isize, tag: &str, box_: Box4) -> LayoutNode {
        LayoutNode {
            ref_: ref_.to_string(),
            parent,
            tag: tag.to_string(),
            id: None,
            classes: None,
            role: None,
            label: None,
            text: None,
            type_: None,
            placeholder: None,
            disabled: None,
            checked: None,
            box_,
            css: Css::default(),
            overflow: None,
        }
    }

    fn with(mut n: LayoutNode, edit: impl FnOnce(&mut LayoutNode)) -> LayoutNode {
        edit(&mut n);
        n
    }

    /// A card with a cut-off label and two buttons in a row, the second 4px lower for its margin.
    fn dialog() -> LayoutSnapshot {
        LayoutSnapshot {
            url: "http://localhost:5173/".into(),
            title: "Settings".into(),
            viewport: [1280.0, 800.0],
            document: [1280.0, 800.0],
            scroll: [0.0, 0.0],
            total: 5,
            nodes: vec![
                with(node("e1", -1, "body", [0.0, 0.0, 1280.0, 800.0]), |n| {
                    n.css = Css::from_pairs(&[("background-color", "rgb(245, 246, 248)")])
                }),
                with(node("e2", 0, "div", [40.0, 96.0, 600.0, 200.0]), |n| {
                    n.classes = Some(vec!["card".into()]);
                    n.css = Css::from_pairs(&[
                        ("background-color", "rgb(255, 255, 255)"),
                        ("border-radius", "8px"),
                    ]);
                }),
                with(node("e3", 1, "span", [72.0, 120.0, 120.0, 21.0]), |n| {
                    n.classes = Some(vec!["label".into()]);
                    n.text = Some("A long label".into());
                    n.css =
                        Css::from_pairs(&[("overflow", "hidden"), ("text-overflow", "ellipsis")]);
                    n.overflow = Some(Overflow {
                        kind: "cut".into(),
                        width: 200.0,
                        height: 21.0,
                        client_width: 120.0,
                        client_height: 21.0,
                    });
                }),
                with(node("e4", 1, "button", [400.0, 224.0, 86.0, 36.0]), |n| {
                    n.text = Some("Cancel".into())
                }),
                with(node("e5", 1, "button", [498.0, 228.0, 84.0, 36.0]), |n| {
                    n.id = Some("save".into());
                    n.text = Some("Save".into());
                    n.css = Css::from_pairs(&[
                        ("margin", "4px 0px 0px"),
                        ("background-color", "rgba(37, 99, 235, 0.5)"),
                    ]);
                }),
            ],
        }
    }

    #[test]
    fn writes_rgb_colors_as_hex_and_leaves_other_color_syntaxes() {
        assert_eq!(css_color("rgb(37, 99, 235)"), "#2563EB");
        assert_eq!(css_color("rgba(0, 0, 0, 0.5)"), "#00000080");
        assert_eq!(
            css_color("1px solid rgb(220, 224, 230)"),
            "1px solid #DCE0E6"
        );
        assert_eq!(css_color("oklch(0.5 0.1 200)"), "oklch(0.5 0.1 200)");
        assert_eq!(css_color("rgb(1 2 3 / 50%)"), "#010203");
        assert_eq!(css_color("rgb(50%, 0, 0)"), "rgb(50%, 0, 0)");
        assert_eq!(css_color("rgba(300, -5, 0, 1)"), "#FF0000");
        assert_eq!(
            css_color("rgb(1, 2, 3) rgb(4, 5, 6) rgb(7"),
            "#010203 #040506 rgb(7"
        );
    }

    #[test]
    fn joins_the_styles_with_the_flex_direction_beside_display_and_long_pixel_values_rounded() {
        let css = Css::from_pairs(&[
            ("display", "flex"),
            ("flex-direction", "column"),
            ("gap", "6px"),
            ("background-color", "rgb(255, 255, 255)"),
            ("left", "656.0625px"),
        ]);
        assert_eq!(
            css_text(&css),
            "flex column \u{b7} gap 6px \u{b7} bg #FFFFFF \u{b7} left 656.1px"
        );
        assert_eq!(
            css_text(&Css::from_pairs(&[
                ("display", "block"),
                ("flex-direction", "row")
            ])),
            "block"
        );
        assert_eq!(short_px("-1.234px 12.3px 4.567px"), "-1.2px 12.3px 4.6px");
        assert_eq!(short_px("calc(100% - 3.14159px)"), "calc(100% - 3.1px)");
    }

    #[test]
    fn finds_siblings_a_few_pixels_apart_and_names_the_styles_that_differ() {
        let misses = element_near_misses(&dialog().nodes);
        assert_eq!(
            misses,
            ["e4 button \"Cancel\" and e5 button#save \"Save\": top 224 vs 228, bottom 260 vs 264; styles that differ: margin (none) vs 4px 0px 0px"]
        );
    }

    #[test]
    fn leaves_exact_alignment_and_gaps_over_6px_alone() {
        let mut nodes = dialog().nodes;
        nodes[4].box_ = [498.0, 224.0, 84.0, 36.0];
        assert!(element_near_misses(&nodes).is_empty());
        nodes[4].box_ = [498.0, 240.0, 84.0, 36.0];
        assert!(element_near_misses(&nodes).is_empty());
    }

    #[test]
    fn reports_cut_off_content_a_child_out_of_its_parent_overlapping_text_and_sideways_scrolling() {
        let mut snapshot = dialog();
        snapshot.nodes.push(with(
            node("e6", 1, "div", [72.0, 270.0, 700.0, 10.0]),
            |n| n.classes = Some(vec!["wide".into()]),
        ));
        snapshot
            .nodes
            .push(with(node("e7", 1, "p", [80.0, 122.0, 60.0, 18.0]), |n| {
                n.text = Some("Over".into())
            }));
        snapshot.nodes.push(with(
            node("e8", 0, "div", [0.0, 700.0, 1400.0, 20.0]),
            |n| n.classes = Some(vec!["banner".into()]),
        ));
        snapshot.document = [1400.0, 800.0];
        let findings = layout_findings(&snapshot);
        let has = |s: &str| assert!(findings.iter().any(|f| f == s), "{s}\n{findings:#?}");
        has("e3 span.label \"A long label\": content 200x21 is cut off to 120x21 (overflow hidden, ellipsis)");
        has("e6 div.wide sticks out of e2 div.card by 132 px on the right");
        has("e3 span.label \"A long label\" and e7 p \"Over\" overlap by 60x18 px");
        has("The page is 1400 px wide in a 1280 px viewport, so it scrolls sideways: e8 div.banner reaches x=1400");
    }

    #[test]
    fn does_not_count_an_absolutely_placed_badge_as_sticking_out() {
        let mut snapshot = dialog();
        snapshot.nodes.push(with(
            node("e6", 1, "span", [630.0, 90.0, 20.0, 20.0]),
            |n| {
                n.classes = Some(vec!["badge".into()]);
                n.css = Css::from_pairs(&[("position", "absolute")]);
            },
        ));
        assert!(!layout_findings(&snapshot)
            .iter()
            .any(|f| f.contains("badge")));
    }

    #[test]
    fn lists_the_elements_as_an_indented_tree_after_the_page_line() {
        let mut snapshot = dialog();
        snapshot.total = 9;
        let text = format_layout(&snapshot, Some(200));
        assert_eq!(text.lines().next().unwrap(), "Page \"Settings\" at http://localhost:5173/ (HTTP 200): viewport 1280x800, page 1280x800.");
        assert!(text.contains(
            "\n- e1 body 0,0 1280x800 \u{b7} bg #F5F6F8\n  - e2 div.card 40,96 600x200 \u{b7} bg #FFFFFF \u{b7} radius 8px\n    - e3 span.label \"A long label\" 72,120 120x21"
        ), "{text}");
        assert!(text.contains("    - e5 button#save \"Save\" 498,228 84x36 \u{b7} margin 4px 0px 0px \u{b7} bg #2563EB80"), "{text}");
        assert!(text.contains("\u{2026} 4 more elements not listed."));
        assert!(text.contains(
            "Almost aligned (siblings whose edges differ by a few pixels, often a layout slip):\n- e4 button \"Cancel\" and e5 button#save \"Save\""
        ));
        assert!(text.contains("Worth a look:\n- e3 span.label"));
    }

    #[test]
    fn the_page_line_tells_a_page_that_scrolls_and_where_it_is() {
        let mut snapshot = dialog();
        snapshot.document = [1400.0, 2000.0];
        snapshot.scroll = [0.0, 240.5];
        snapshot.title = "A \"quoted\" title".into();
        let first = format_layout(&snapshot, None)
            .lines()
            .next()
            .unwrap()
            .to_string();
        assert_eq!(
            first,
            "Page \"A \\\"quoted\\\" title\" at http://localhost:5173/: viewport 1280x800, page 1400x2000 (scrolls down and sideways), scrolled to 0,240.5."
        );
    }

    fn entry(level: &str, text: &str, where_: Option<&str>) -> ConsoleEntry {
        ConsoleEntry {
            level: level.into(),
            text: text.into(),
            where_: where_.map(String::from),
        }
    }

    #[test]
    fn counts_errors_and_warnings_and_shows_the_first_errors_with_where_they_came_from() {
        assert_eq!(
            format_console_summary(&[], 5),
            ["Console: no errors or warnings."]
        );
        assert_eq!(
            format_console_summary(&[entry("log", "hi", None)], 5),
            ["Console: no errors or warnings (1 other message)."]
        );
        assert_eq!(
            format_console_summary(
                &[
                    entry("warn", "deprecated", None),
                    entry(
                        "error",
                        "ReferenceError: x is not defined\n    at save",
                        Some("app.js:3:5")
                    )
                ],
                5
            ),
            [
                "Console: 1 error, 1 warning.",
                "- ReferenceError: x is not defined (app.js:3:5)"
            ]
        );
        let many: Vec<ConsoleEntry> = (0..7)
            .map(|i| entry("error", &format!("e{i}"), None))
            .collect();
        let summary = format_console_summary(&many, 5);
        assert_eq!(
            summary[0],
            "Console: 7 errors, 0 warnings (first 5 errors below; page_console has all)."
        );
        assert_eq!(summary.len(), 6);
    }

    #[test]
    fn the_whole_console_shows_the_last_150_entries() {
        assert_eq!(
            format_console(&[]),
            "The console is empty since the page was opened."
        );
        assert_eq!(
            format_console(&[
                entry("error", "boom", Some("a.js:1:2")),
                entry("log", "has a.js:1:2 inside", Some("a.js:1:2"))
            ]),
            "[error] boom (a.js:1:2)\n[log] has a.js:1:2 inside"
        );
        let many: Vec<ConsoleEntry> = (0..200)
            .map(|i| entry("log", &format!("m{i}"), None))
            .collect();
        let text = format_console(&many);
        assert_eq!(text.lines().count(), 150);
        assert!(text.starts_with("[log] m50\n"));
    }

    fn frame(edit: impl FnOnce(&mut ShaderFrame)) -> ShaderFrame {
        let mut f = ShaderFrame {
            time: 0.0,
            ms: 3.0,
            png: String::new(),
            min: vec![Some(0.0), Some(0.0), Some(0.0), Some(1.0)],
            max: vec![Some(1.5), Some(1.0), Some(1.0), Some(1.0)],
            mean: vec![Some(0.5), Some(0.5), Some(0.5), Some(1.0)],
            nan: 0.0,
            inf: 0.0,
            above: vec![16.0, 0.0, 0.0, 0.0],
            below: vec![0.0; 4],
            samples: vec![ShaderSample {
                name: "center".into(),
                x: 4.0,
                y: 4.0,
                rgba: vec![Some(1.0), Some(0.5), Some(0.0), Some(1.0)],
            }],
        };
        edit(&mut f);
        f
    }

    fn shader(edit: impl FnOnce(&mut ShaderResult)) -> ShaderResult {
        let mut r = ShaderResult {
            ok: true,
            stage: None,
            errors: None,
            mode: ShaderMode::Shadertoy,
            float: true,
            renderer:
                "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)), SwiftShader driver)"
                    .into(),
            uniforms: vec!["iResolution".into(), "uGain".into()],
            unset: vec!["uGain".into()],
            samplers: vec!["iChannel0".into()],
            frames: vec![frame(|_| {})],
        };
        edit(&mut r);
        r
    }

    #[test]
    fn a_shader_gives_compile_errors_with_their_line() {
        let result = shader(|r| {
            r.ok = false;
            r.stage = Some("fragment".into());
            r.frames = vec![];
            r.errors = Some(vec![crate::web::page_scripts::ShaderError {
                line: Some(5),
                message: "'fragColor' : syntax error".into(),
                source: Some("fragColor = c;".into()),
            }]);
        });
        assert_eq!(
            format_shader(&result, 8, 8, false),
            "The shader failed at the fragment stage (a Shadertoy mainImage, SwiftShader on the CPU):\n- line 5: 'fragColor' : syntax error  \u{2190} fragColor = c;"
        );
    }

    #[test]
    fn a_shader_gives_the_output_range_values_outside_0_1_nan_and_samples() {
        let result = shader(|r| {
            r.frames = vec![frame(|f| {
                f.nan = 8.0;
                f.samples[0].rgba = vec![Some(1.0), None, Some(0.0), Some(1.0)];
            })];
        });
        let text = format_shader(&result, 8, 8, false);
        assert!(text.contains("Drew 8x8 with WebGL2 (SwiftShader on the CPU), as a Shadertoy mainImage; the raw float output is read"), "{text}");
        assert!(text.contains("Uniforms set: iResolution."));
        assert!(text.contains("Uniforms left at 0 (pass them in uniforms): uGain."));
        assert!(text.contains("read as black: iChannel0."));
        assert!(text.contains("Output: r 0.000..1.500 (mean 0.500)"));
        assert!(
            text.contains(
                "Outside 0\u{2013}1 (clamped on screen): r above 1 in 25% of the pixels."
            ),
            "{text}"
        );
        assert!(text.contains("NaN in 8 pixels (13%)"));
        assert!(text.contains("center 4,4 \u{2192} 1.000, NaN, 0.000, 1.000"));
        assert!(!text.contains("Color grid"));
    }

    #[test]
    fn a_shader_describes_the_drawn_image_for_a_model_that_does_not_read_images() {
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let encoded =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png.into_inner());
        let result = shader(|r| r.frames = vec![frame(|f| f.png = encoded.clone())]);
        let text = format_shader(&result, 8, 8, true);
        assert!(
            text.contains(
                "  The image (positions here from the top-left, y down; the color channels only):"
            ),
            "{text}"
        );
        assert!(text.contains("  Colors: #FFFFFF 100%"), "{text}");
    }

    #[test]
    fn small_shares_of_pixels_keep_two_decimals() {
        assert_eq!(percent(1.0, 1000.0), "0.10%");
        assert_eq!(percent(0.0, 1000.0), "0%");
        assert_eq!(percent(5.0, 100.0), "5%");
        assert_eq!(fixed(Some(f64::INFINITY)), "Inf");
        assert_eq!(fixed(Some(-1.0)), "-1.000");
    }
}
