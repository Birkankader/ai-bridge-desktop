//! Plane shapes with their area and perimeter.

mod display;
mod parse;

pub use parse::{parse_shape, ParseShapeError};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Circle { r: f64 },
    Rect { w: f64, h: f64 },
    Triangle { a: f64, b: f64, c: f64 },
}

impl Shape {
    pub fn area(&self) -> f64 {
        match *self {
            Shape::Circle { r } => std::f64::consts::PI * r * r,
            Shape::Rect { w, h } => w * h,
            Shape::Triangle { a, b, c } => {
                let s = (a + b + c) / 2.0;
                (s * (s - a) * (s - b) * (s - c)).sqrt()
            }
        }
    }

    pub fn perimeter(&self) -> f64 {
        match *self {
            Shape::Circle { r } => 2.0 * std::f64::consts::PI * r,
            Shape::Rect { w, h } => 2.0 * (w + h),
            Shape::Triangle { a, b, c } => a + b + c,
        }
    }

    /// The name used in text, the first word of the `Display` form.
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Circle { .. } => "circle",
            Shape::Rect { .. } => "rect",
            Shape::Triangle { .. } => "triangle",
        }
    }
}

/// The total area of several shapes.
pub fn total_area(shapes: &[Shape]) -> f64 {
    shapes.iter().map(Shape::area).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas() {
        assert_eq!(Shape::Rect { w: 2.0, h: 3.0 }.area(), 6.0);
        assert!((Shape::Circle { r: 1.0 }.area() - std::f64::consts::PI).abs() < 1e-12);
        assert_eq!(Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 }.area(), 6.0);
        assert_eq!(total_area(&[Shape::Rect { w: 1.0, h: 1.0 }, Shape::Rect { w: 2.0, h: 2.0 }]), 5.0);
    }
}
