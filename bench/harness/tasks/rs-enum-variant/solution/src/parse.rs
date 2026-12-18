use std::fmt;

use crate::Shape;

#[derive(Debug, Clone, PartialEq)]
pub enum ParseShapeError {
    /// The first word is not a known shape.
    UnknownShape(String),
    /// The shape has the wrong number of numbers after its name.
    WrongArity { shape: &'static str, expected: usize, found: usize },
    /// A word is not a number.
    BadNumber(String),
    /// The numbers do not describe a real shape (zero or negative sizes, ...).
    Invalid(String),
}

impl fmt::Display for ParseShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseShapeError::UnknownShape(name) => write!(f, "unknown shape '{name}'"),
            ParseShapeError::WrongArity { shape, expected, found } => {
                write!(f, "{shape} takes {expected} numbers, found {found}")
            }
            ParseShapeError::BadNumber(word) => write!(f, "'{word}' is not a number"),
            ParseShapeError::Invalid(why) => write!(f, "invalid shape: {why}"),
        }
    }
}

fn numbers(shape: &'static str, words: &[&str], expected: usize) -> Result<Vec<f64>, ParseShapeError> {
    if words.len() != expected {
        return Err(ParseShapeError::WrongArity { shape, expected, found: words.len() });
    }
    let mut out = Vec::with_capacity(expected);
    for word in words {
        let value: f64 = word.parse().map_err(|_| ParseShapeError::BadNumber(word.to_string()))?;
        if !value.is_finite() || value <= 0.0 {
            return Err(ParseShapeError::Invalid(format!("{shape} sizes must be positive")));
        }
        out.push(value);
    }
    Ok(out)
}

/// Parse text such as `circle 2` or `rect 3 4` (case-insensitive name, any whitespace).
pub fn parse_shape(text: &str) -> Result<Shape, ParseShapeError> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some((name, rest)) = words.split_first() else {
        return Err(ParseShapeError::UnknownShape(String::new()));
    };
    match name.to_ascii_lowercase().as_str() {
        "circle" => {
            let n = numbers("circle", rest, 1)?;
            Ok(Shape::Circle { r: n[0] })
        }
        "rect" => {
            let n = numbers("rect", rest, 2)?;
            Ok(Shape::Rect { w: n[0], h: n[1] })
        }
        "triangle" => {
            let n = numbers("triangle", rest, 3)?;
            let (a, b, c) = (n[0], n[1], n[2]);
            if a + b <= c || a + c <= b || b + c <= a {
                return Err(ParseShapeError::Invalid("triangle sides break the triangle inequality".into()));
            }
            Ok(Shape::Triangle { a, b, c })
        }
        other => Err(ParseShapeError::UnknownShape(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(parse_shape("circle 2").unwrap(), Shape::Circle { r: 2.0 });
        assert_eq!(parse_shape("  RECT 3   4 ").unwrap(), Shape::Rect { w: 3.0, h: 4.0 });
    }

    #[test]
    fn rejects() {
        assert_eq!(parse_shape("hexagon 1"), Err(ParseShapeError::UnknownShape("hexagon".into())));
        assert_eq!(
            parse_shape("rect 1"),
            Err(ParseShapeError::WrongArity { shape: "rect", expected: 2, found: 1 })
        );
        assert!(matches!(parse_shape("circle -1"), Err(ParseShapeError::Invalid(_))));
    }

    #[test]
    fn triangles() {
        assert_eq!(parse_shape("triangle 3 4 5").unwrap(), Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 });
        assert!(matches!(parse_shape("triangle 1 2 3"), Err(ParseShapeError::Invalid(_))));
    }
}
