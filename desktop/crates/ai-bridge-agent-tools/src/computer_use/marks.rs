//! What a model asks to have drawn over the screen, checked and put into screen coordinates.

use std::time::Duration;

use serde_json::{json, Map, Value};

use super::desktop::View;
use super::driver::{Mark, MarkShape, Rect};

/// How long a mark stays when nothing else is asked for.
const STAYS: f64 = 6.0;
/// Numbers on every control of a window are the most anyone draws at once.
const MOST: usize = 120;
const LONGEST_TEXT: usize = 200;

pub use ai_bridge_core::voice_control::MARK_SHAPES as SHAPES;

/// The schema of one mark, for both tools that draw.
pub fn schema(target: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "shape": { "type": "string", "enum": SHAPES, "description": "point: a ring on one place; box and circle: around an area; arrow and line: from (x, y) to (to_x, to_y); label: words alone; number: a numbered badge for the steps of an explanation." },
            target: { "type": "number", "description": "The control to mark, by its number, instead of coordinates." },
            "x": { "type": "number" }, "y": { "type": "number" },
            "width": { "type": "number" }, "height": { "type": "number" },
            "to_x": { "type": "number" }, "to_y": { "type": "number" },
            "number": { "type": "number", "description": "What a number badge shows." },
            "text": { "type": "string", "description": "A few words beside it, in the user's language." },
            "seconds": { "type": "number", "description": "How long it stays, 0.5-120; 0 keeps it until it is cleared (default 6)." },
        },
        "required": ["shape"],
    })
}

/// Reads `items`; `place` finds the rectangle of a numbered control in screen coordinates.
pub fn read(
    items: &Value,
    target: &str,
    view: &View,
    place: &dyn Fn(usize) -> Result<Rect, String>,
) -> Result<Vec<Mark>, String> {
    let items = items.as_array().ok_or("marks must be a list")?;
    if items.is_empty() || items.len() > MOST {
        return Err(format!("marks must hold 1 to {MOST} marks"));
    }
    items
        .iter()
        .map(|item| {
            let item = item.as_object().ok_or("a mark must be an object")?;
            one(item, target, view, place)
        })
        .collect()
}

fn one(
    item: &Map<String, Value>,
    target: &str,
    view: &View,
    place: &dyn Fn(usize) -> Result<Rect, String>,
) -> Result<Mark, String> {
    let shape = item.get("shape").and_then(Value::as_str).unwrap_or("point");
    let number = |key: &str| {
        item.get(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
    };
    let (area, shot) = (view.area(), view.shot);
    let across = |n: f64| (n * area.width as f64 / shot.width as f64).round() as i64;
    let down = |n: f64| (n * area.height as f64 / shot.height as f64).round() as i64;
    let at = |x: &str, y: &str| -> Option<(i64, i64)> {
        Some((area.x + across(number(x)?), area.y + down(number(y)?)))
    };
    let control = match number(target) {
        Some(n) if n >= 0.0 && n.fract() == 0.0 => Some(place(n as usize)?),
        Some(_) => return Err(format!("{target} must be the number of a control")),
        None => None,
    };
    let here = control
        .map(|r| r.center())
        .or_else(|| at("x", "y"))
        .ok_or_else(|| format!("a mark needs {target}, or x and y"))?;
    let around = || -> Result<Rect, String> {
        if let Some(control) = control {
            return Ok(control);
        }
        let (width, height) = (
            across(number("width").ok_or("a box or a circle needs a width and a height")?),
            down(number("height").ok_or("a box or a circle needs a width and a height")?),
        );
        if width < 1 || height < 1 {
            return Err("width and height must be more than 0".into());
        }
        Ok(Rect::new(here.0, here.1, width, height))
    };
    let text = item
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(LONGEST_TEXT).collect::<String>());
    let shape = match shape {
        "point" => MarkShape::Point {
            x: here.0,
            y: here.1,
        },
        "box" => MarkShape::Box(around()?),
        "circle" => MarkShape::Circle(around()?),
        "arrow" | "line" => {
            // With a control, the arrow leads to it: from (x, y) when given, else from beside it.
            let (from, to) = match (control, at("x", "y"), at("to_x", "to_y")) {
                (Some(_), Some(from), _) => (from, here),
                (Some(control), None, _) => {
                    let off = down(90.0);
                    let below = control.y - area.y < off + down(20.0);
                    (
                        (
                            here.0 - across(60.0),
                            if below {
                                control.bottom() + off
                            } else {
                                control.y - off
                            },
                        ),
                        (here.0, if below { control.bottom() } else { control.y }),
                    )
                }
                (None, _, Some(to)) => (here, to),
                (None, _, None) => return Err("an arrow or a line needs to_x and to_y".into()),
            };
            if shape == "arrow" {
                MarkShape::Arrow { from, to }
            } else {
                MarkShape::Line { from, to }
            }
        }
        "label" => {
            if text.is_none() {
                return Err("a label needs text".into());
            }
            MarkShape::Label {
                x: here.0,
                y: here.1,
            }
        }
        "number" => {
            // Beside a control rather than over its words.
            let (x, y) = control.map_or(here, |r| (r.x, r.y));
            MarkShape::Number {
                x,
                y,
                number: number("number").unwrap_or(1.0).clamp(0.0, 999.0) as u32,
            }
        }
        other => {
            return Err(format!(
                "There is no shape {other:?}: {}",
                SHAPES.join(", ")
            ))
        }
    };
    let seconds = number("seconds").unwrap_or(STAYS);
    Ok(Mark {
        shape,
        text,
        lasts: (seconds > 0.0).then(|| Duration::from_secs_f64(seconds.clamp(0.5, 120.0))),
    })
}

#[cfg(test)]
mod tests {
    use super::super::driver::ScreenSize;
    use super::*;

    fn read_one(item: Value) -> Result<Mark, String> {
        let view = View {
            displays: vec![Rect::new(1920, 0, 2560, 1600)],
            display: 0,
            shot: ScreenSize {
                width: 1280,
                height: 800,
            },
        };
        read(&json!([item]), "label", &view, &|n| {
            if n == 3 {
                Ok(Rect::new(2000, 400, 100, 40))
            } else {
                Err(format!("no control {n}"))
            }
        })
        .map(|mut marks| marks.remove(0))
    }

    #[test]
    fn a_mark_is_put_into_the_pixels_of_its_display() {
        let point = read_one(json!({"shape":"point","x":10,"y":20,"text":" Buraya "})).unwrap();
        assert_eq!(point.shape, MarkShape::Point { x: 1940, y: 40 });
        assert_eq!(point.text.as_deref(), Some("Buraya"));
        assert_eq!(point.lasts, Some(Duration::from_secs(6)));
        let area = read_one(json!({"shape":"box","x":0,"y":0,"width":50,"height":10,"seconds":0}))
            .unwrap();
        assert_eq!(area.shape, MarkShape::Box(Rect::new(1920, 0, 100, 20)));
        assert_eq!(area.lasts, None);
    }

    #[test]
    fn a_control_stands_for_its_place_and_an_arrow_leads_to_it() {
        assert_eq!(
            read_one(json!({"shape":"circle","label":3})).unwrap().shape,
            MarkShape::Circle(Rect::new(2000, 400, 100, 40))
        );
        match read_one(json!({"shape":"arrow","label":3})).unwrap().shape {
            MarkShape::Arrow { from, to } => {
                assert_eq!(to, (2050, 400));
                assert!(from.1 < to.1);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_mark_that_cannot_be_drawn_says_why() {
        for (item, why) in [
            (json!({"shape":"point"}), "x and y"),
            (json!({"shape":"box","x":1,"y":1}), "width"),
            (json!({"shape":"arrow","x":1,"y":1}), "to_x"),
            (json!({"shape":"label","x":1,"y":1}), "text"),
            (json!({"shape":"star","x":1,"y":1}), "no shape"),
            (json!({"shape":"box","label":9}), "no control 9"),
        ] {
            let error = read_one(item).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
