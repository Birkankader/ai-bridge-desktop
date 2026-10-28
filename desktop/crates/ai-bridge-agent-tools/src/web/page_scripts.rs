//! Functions that run inside the page, not here: [`super::browser::Page::call`] sends their source with
//! `Runtime.evaluate`.
//!
//! Ports `backend/src/agent-tools/web/page-scripts.ts`. The JavaScript is not rewritten: the three
//! functions are the compiled output of that file (`Function.prototype.toString()` of
//! `collectLayout`, `locateElement` and `renderShader`, which is exactly what the Node tools injected),
//! kept in `src/web/js/` and included here byte for byte. Each is self-contained, using nothing from
//! outside its own body but its arguments and the page's globals, and gives back plain JSON.
//!
//! Elements found once keep a short ref (`e12`) in a page global, so the model can point at what
//! page_layout listed without writing a selector. The refs go when the page navigates.
//!
//! The types below are the shapes of the JSON those functions return.

use serde::Deserialize;
use serde_json::{Map, Value};

/// `collectLayout({ target?, maxNodes })` -> [`LayoutSnapshot`].
pub const COLLECT_LAYOUT: &str = include_str!("js/collect_layout.js");
/// `locateElement(target, focus)` -> [`Located`]: finds an element by ref or CSS selector, scrolls it into
/// view and gives the point to click in viewport pixels, and what the page has on top there.
pub const LOCATE_ELEMENT: &str = include_str!("js/locate_element.js");
/// `renderShader(options)` -> [`ShaderResult`]: draws a fragment shader over a full-screen triangle with
/// WebGL2, in this browser's CPU renderer, and reads back what it wrote.
pub const RENDER_SHADER: &str = include_str!("js/render_shader.js");

/// Computed styles, only those that differ from the usual default, in the order the page wrote them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Css(pub Vec<(String, String)>);

impl Css {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Css(pairs
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect())
    }
}

impl<'de> Deserialize<'de> for Css {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = Map::<String, Value>::deserialize(deserializer)?;
        Ok(Css(map
            .into_iter()
            .map(|(name, value)| {
                (
                    name,
                    value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_string),
                )
            })
            .collect()))
    }
}

/// Content bigger than the box: cut off (overflow hidden), scrolling, or spilling out.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Overflow {
    pub kind: String,
    pub width: f64,
    pub height: f64,
    #[serde(rename = "clientWidth")]
    pub client_width: f64,
    #[serde(rename = "clientHeight")]
    pub client_height: f64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LayoutNode {
    #[serde(rename = "ref")]
    pub ref_: String,
    /// Index of the listed element this one is inside, -1 for the top.
    pub parent: isize,
    pub tag: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub classes: Option<Vec<String>>,
    #[serde(default)]
    pub role: Option<String>,
    /// aria-label, alt or title.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    /// An input's type, when it is not text.
    #[serde(default, rename = "type")]
    pub type_: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub disabled: Option<bool>,
    #[serde(default)]
    pub checked: Option<bool>,
    /// x, y, width, height in CSS pixels from the page's top-left corner.
    #[serde(rename = "box")]
    pub box_: [f64; 4],
    #[serde(default)]
    pub css: Css,
    #[serde(default)]
    pub overflow: Option<Overflow>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LayoutSnapshot {
    pub url: String,
    pub title: String,
    pub viewport: [f64; 2],
    pub document: [f64; 2],
    pub scroll: [f64; 2],
    pub nodes: Vec<LayoutNode>,
    /// Elements worth listing in the part asked for, listed or not.
    pub total: usize,
}

/// What `locateElement` found.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Located {
    #[serde(rename = "ref")]
    pub ref_: String,
    pub tag: String,
    pub text: String,
    pub x: f64,
    pub y: f64,
    #[serde(rename = "box")]
    pub box_: [f64; 4],
    #[serde(default)]
    pub covered: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ShaderError {
    #[serde(default)]
    pub line: Option<u32>,
    pub message: String,
    #[serde(default)]
    pub source: Option<String>,
}

/// One drawn frame. A channel the page could not put in JSON (NaN, infinity) arrives as `null`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ShaderFrame {
    pub time: f64,
    pub ms: f64,
    /// PNG of the color channels, without the data: prefix.
    pub png: String,
    pub min: Vec<Option<f64>>,
    pub max: Vec<Option<f64>>,
    pub mean: Vec<Option<f64>>,
    /// Pixels with a NaN or an infinite channel.
    pub nan: f64,
    pub inf: f64,
    /// Per channel: pixels above 1 and below 0, before the output is clamped.
    pub above: Vec<f64>,
    pub below: Vec<f64>,
    pub samples: Vec<ShaderSample>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ShaderSample {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub rgba: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub enum ShaderMode {
    #[serde(rename = "shadertoy")]
    Shadertoy,
    #[serde(rename = "glsl300")]
    Glsl300,
    #[serde(rename = "glsl100")]
    Glsl100,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ShaderResult {
    pub ok: bool,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub errors: Option<Vec<ShaderError>>,
    pub mode: ShaderMode,
    /// Whether the raw output was read as floats, before the 0-1 clamp.
    pub float: bool,
    pub renderer: String,
    pub uniforms: Vec<String>,
    pub unset: Vec<String>,
    pub samplers: Vec<String>,
    pub frames: Vec<ShaderFrame>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_scripts_are_the_compiled_functions() {
        assert!(COLLECT_LAYOUT.starts_with("function collectLayout(options) {"));
        assert!(LOCATE_ELEMENT.starts_with("function locateElement(target, focus) {"));
        assert!(RENDER_SHADER.starts_with("function renderShader(o) {"));
        for source in [COLLECT_LAYOUT, LOCATE_ELEMENT, RENDER_SHADER] {
            assert!(source.trim_end().ends_with('}'));
            assert!(
                !source.contains("__name"),
                "no helper left over from the bundler"
            );
        }
    }

    #[test]
    fn reads_a_layout_snapshot_the_page_sent() {
        let snapshot: LayoutSnapshot = serde_json::from_value(json!({
            "url": "http://localhost/", "title": "T", "viewport": [1280, 800], "document": [1280, 900], "scroll": [0, 0], "total": 2,
            "nodes": [
                {"ref": "e1", "parent": -1, "tag": "body", "box": [0, 0, 1280, 900], "css": {"background-color": "rgb(1, 2, 3)", "display": "flex"}},
                {"ref": "e2", "parent": 0, "tag": "input", "type": "checkbox", "checked": true, "box": [1.5, 2, 3, 4], "css": {},
                 "overflow": {"kind": "cut", "width": 200, "height": 21, "clientWidth": 120, "clientHeight": 21}},
            ],
        }))
        .unwrap();
        assert_eq!(
            snapshot.nodes[0].css.0,
            [
                ("background-color".to_string(), "rgb(1, 2, 3)".to_string()),
                ("display".to_string(), "flex".to_string())
            ]
        );
        assert_eq!(snapshot.nodes[1].type_.as_deref(), Some("checkbox"));
        assert_eq!(snapshot.nodes[1].checked, Some(true));
        assert_eq!(
            snapshot.nodes[1].overflow.as_ref().unwrap().client_width,
            120.0
        );
        assert_eq!(snapshot.nodes[1].box_, [1.5, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn reads_a_shader_result_with_nulls_for_what_json_cannot_hold() {
        let result: ShaderResult = serde_json::from_value(json!({
            "ok": true, "mode": "glsl100", "float": true, "renderer": "ANGLE", "uniforms": [], "unset": [], "samplers": [],
            "frames": [{"time": 0, "ms": 3, "png": "", "min": [0, 0, 0, 1], "max": [1, 1, 1, 1], "mean": [0.5, 0.5, 0.5, 1], "nan": 0, "inf": 0,
                        "above": [0, 0, 0, 0], "below": [0, 0, 0, 0],
                        "samples": [{"name": "center", "x": 4, "y": 4, "rgba": [1, null, 0, 1]}]}],
        }))
        .unwrap();
        assert_eq!(result.mode, ShaderMode::Glsl100);
        assert_eq!(
            result.frames[0].samples[0].rgba,
            [Some(1.0), None, Some(0.0), Some(1.0)]
        );
    }
}
