HIDDEN = r'''
use shapes::{parse_shape, total_area, ParseShapeError, Shape};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn triangle_math() {
    let t = Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 };
    assert!(close(t.area(), 6.0));
    assert!(close(t.perimeter(), 12.0));
    let e = Shape::Triangle { a: 2.0, b: 2.0, c: 2.0 };
    assert!(close(e.area(), 3f64.sqrt()));
    assert!(close(total_area(&[t, Shape::Rect { w: 1.0, h: 2.0 }]), 8.0));
    assert_eq!(t.name(), "triangle");
}

#[test]
fn triangle_display_round_trip() {
    let t = Shape::Triangle { a: 3.0, b: 4.5, c: 5.0 };
    assert_eq!(t.to_string(), "triangle 3 4.5 5");
    assert_eq!(parse_shape(&t.to_string()).unwrap(), t);
}

#[test]
fn triangle_parse() {
    assert_eq!(parse_shape("Triangle 3 4 5").unwrap(), Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 });
    assert_eq!(
        parse_shape("triangle 3 4"),
        Err(ParseShapeError::WrongArity { shape: "triangle", expected: 3, found: 2 })
    );
    assert!(matches!(parse_shape("triangle 1 2 3"), Err(ParseShapeError::Invalid(_))));
    assert!(matches!(parse_shape("triangle 1 10 2"), Err(ParseShapeError::Invalid(_))));
    assert!(matches!(parse_shape("triangle 0 1 1"), Err(ParseShapeError::Invalid(_))));
    assert!(matches!(parse_shape("triangle 3 x 5"), Err(ParseShapeError::BadNumber(_))));
}

#[test]
fn old_shapes_unchanged() {
    assert_eq!(parse_shape("circle 2").unwrap().to_string(), "circle 2");
    assert_eq!(parse_shape("rect 2 3").unwrap().to_string(), "rect 2 3");
    assert_eq!(parse_shape("square 1"), Err(ParseShapeError::UnknownShape("square".into())));
}
'''


def verify(ctx):
    ctx.write("tests/hidden.rs", HIDDEN)
    ctx.passes(["cargo", "test", "--quiet", "--offline"], timeout=600)
    added = sum(ctx.read(f"src/{name}").count("Triangle") for name in ("lib.rs", "display.rs", "parse.rs"))
    ctx.check(added >= 5, "Triangle is not handled in every module")
    ctx.check(ctx.count_rust_tests() > 4, "no test was added for the new variant")
