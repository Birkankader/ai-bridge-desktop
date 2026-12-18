use std::fmt;

use crate::Shape;

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Shape::Circle { r } => write!(f, "{} {}", self.name(), r),
            Shape::Rect { w, h } => write!(f, "{} {} {}", self.name(), w, h),
            Shape::Triangle { a, b, c } => write!(f, "{} {} {} {}", self.name(), a, b, c),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Shape;

    #[test]
    fn display() {
        assert_eq!(Shape::Circle { r: 1.5 }.to_string(), "circle 1.5");
        assert_eq!(Shape::Rect { w: 2.0, h: 3.0 }.to_string(), "rect 2 3");
    }
}
