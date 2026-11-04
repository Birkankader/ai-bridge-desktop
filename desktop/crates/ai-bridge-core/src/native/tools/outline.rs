//! One file's definitions and references, read with tree-sitter.
//!
//! The parser is error tolerant: a file with a syntax error still gives every definition the parser
//! could place, and says that it met one. Names are matched by text, not by type: tree-sitter knows
//! the shape of a file, not what a name refers to.

use super::grammars;
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tree_sitter::{Node, ParseOptions, Parser, QueryCursor, StreamingIterator};

/// How long one file may take to parse before it is given up.
const PARSE_TIME: Duration = Duration::from_secs(5);
/// The characters a name or a signature keeps.
const MAX_TEXT: usize = 200;

/// Kinds whose functions are methods.
const CONTAINERS: &[&str] = &[
    "class",
    "struct",
    "interface",
    "trait",
    "impl",
    "record",
    "enum",
    "union",
];

#[derive(Debug, Clone)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) kind: &'static str,
    /// One-based lines, both included.
    pub(super) start: usize,
    pub(super) end: usize,
    /// The line that names it, trimmed.
    pub(super) signature: String,
    /// The definition this one is inside.
    pub(super) parent: Option<usize>,
    start_byte: usize,
    end_byte: usize,
}

#[derive(Debug, Clone)]
pub(super) struct Reference {
    pub(super) name: String,
    pub(super) kind: &'static str,
    pub(super) line: usize,
    /// Used through a value or a module (`x.name()`, `pkg.Func`), not by its own name.
    pub(super) member: bool,
    /// The innermost definition the reference is inside.
    pub(super) enclosing: Option<usize>,
}

#[derive(Debug, Default)]
pub(super) struct Symbols {
    pub(super) definitions: Vec<Definition>,
    pub(super) references: Vec<Reference>,
    /// The parser met text it could not read, so a symbol may be missing.
    pub(super) errors: bool,
}

fn short(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match joined.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}…", &joined[..at]),
        None => joined,
    }
}

fn kind_of(capture: &str, prefix: &str) -> Option<&'static str> {
    const KINDS: &[&str] = &[
        "class",
        "interface",
        "enum",
        "record",
        "annotation",
        "method",
        "constructor",
        "destructor",
        "struct",
        "union",
        "type",
        "trait",
        "module",
        "namespace",
        "macro",
        "impl",
        "function",
        "constant",
        "declaration",
        "property",
        "delegate",
        "call",
        "new",
    ];
    let kind = capture.strip_prefix(prefix)?;
    KINDS.iter().copied().find(|known| *known == kind)
}

/// The last line a node covers: a node that ends at the start of a line ends on the one before.
fn last_line(node: Node) -> usize {
    let end = node.end_position();
    if end.column == 0 && end.row > node.start_position().row {
        end.row
    } else {
        end.row + 1
    }
}

/// Parse `text` and read its definitions, and its references when asked.
pub(super) fn read(
    grammar: usize,
    text: &str,
    references: bool,
    cancelled: &AtomicBool,
) -> Result<Symbols, String> {
    let compiled = grammars::compiled(grammar)?;
    let mut parser = Parser::new();
    parser
        .set_language(&compiled.language)
        .map_err(|error| error.to_string())?;
    let started = Instant::now();
    let mut progress = |_: &tree_sitter::ParseState| {
        if cancelled.load(Ordering::Relaxed) || started.elapsed() > PARSE_TIME {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let bytes = text.as_bytes();
    let tree = parser
        .parse_with_options(
            &mut |at: usize, _| bytes.get(at..).unwrap_or_default(),
            None,
            Some(ParseOptions::new().progress_callback(&mut progress)),
        )
        .ok_or_else(|| {
            if cancelled.load(Ordering::Relaxed) {
                "Tool cancelled".to_string()
            } else {
                format!(
                    "the file took longer than {} seconds to parse",
                    PARSE_TIME.as_secs()
                )
            }
        })?;
    let root = tree.root_node();
    let lines = text.lines().collect::<Vec<_>>();
    let mut symbols = Symbols {
        errors: root.has_error(),
        ..Symbols::default()
    };

    // Definitions, one per declaration: the pattern listed first wins.
    let names = compiled.definitions.capture_names();
    let mut found: HashMap<(usize, usize), (usize, Definition, usize)> = HashMap::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&compiled.definitions, root, bytes);
    while let Some(item) = matches.next() {
        let mut name = None;
        let mut declaration = None;
        for capture in item.captures {
            let capture_name = names[capture.index as usize];
            if capture_name == "name" {
                name = Some(capture.node);
            } else if let Some(kind) = kind_of(capture_name, "definition.") {
                declaration = Some((capture.node, kind));
            }
        }
        let (Some(name), Some((node, kind))) = (name, declaration) else {
            continue;
        };
        let key = (node.start_byte(), node.end_byte());
        if found
            .get(&key)
            .is_some_and(|(pattern, _, _)| *pattern <= item.pattern_index)
        {
            continue;
        }
        let row = name.start_position().row;
        let definition = Definition {
            name: short(name.utf8_text(bytes).unwrap_or_default()),
            kind,
            start: node.start_position().row + 1,
            end: last_line(node),
            signature: short(lines.get(row).copied().unwrap_or_default()),
            parent: None,
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
        };
        found.insert(key, (item.pattern_index, definition, name.start_byte()));
    }
    let mut found = found.into_values().collect::<Vec<_>>();
    found.sort_by(|a, b| {
        a.1.start_byte
            .cmp(&b.1.start_byte)
            .then(b.1.end_byte.cmp(&a.1.end_byte))
    });
    let own_names = found
        .iter()
        .map(|(_, _, name)| *name)
        .collect::<std::collections::HashSet<_>>();
    let mut open: Vec<usize> = Vec::new();
    for (_, mut definition, _) in found {
        while open.last().is_some_and(|&last| {
            symbols.definitions[last].end_byte <= definition.start_byte
                || symbols.definitions[last].end_byte < definition.end_byte
        }) {
            open.pop();
        }
        definition.parent = open.last().copied();
        // A function inside a class, or named by its class (`Shape::area`), is a method.
        if definition.kind == "function"
            && (definition.name.contains("::")
                || definition
                    .parent
                    .is_some_and(|parent| CONTAINERS.contains(&symbols.definitions[parent].kind)))
        {
            definition.kind = "method";
        }
        open.push(symbols.definitions.len());
        symbols.definitions.push(definition);
    }
    if !references {
        return Ok(symbols);
    }

    // References, one per name: the pattern listed first wins, and a definition's own name is not one.
    let names = compiled.references.capture_names();
    let mut seen: HashMap<usize, (usize, Reference)> = HashMap::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&compiled.references, root, bytes);
    while let Some(item) = matches.next() {
        let mut name = None;
        let mut kind = None;
        for capture in item.captures {
            let capture_name = names[capture.index as usize];
            if capture_name == "name" {
                name = Some(capture.node);
            } else if let Some(found) = kind_of(capture_name, "reference.") {
                kind = Some(found);
            }
        }
        let (Some(name), Some(kind)) = (name, kind) else {
            continue;
        };
        let at = name.start_byte();
        if own_names.contains(&at)
            || seen
                .get(&at)
                .is_some_and(|(pattern, _)| *pattern <= item.pattern_index)
        {
            continue;
        }
        seen.insert(
            at,
            (
                item.pattern_index,
                Reference {
                    name: short(name.utf8_text(bytes).unwrap_or_default()),
                    kind,
                    line: name.start_position().row + 1,
                    member: through_value(name),
                    enclosing: None,
                },
            ),
        );
    }
    let mut references = seen.into_iter().collect::<Vec<_>>();
    references.sort_by_key(|(at, _)| *at);
    for (at, (_, mut reference)) in references {
        reference.enclosing = innermost(&symbols.definitions, at);
        symbols.references.push(reference);
    }
    Ok(symbols)
}

/// Whether a name is used through a value or a module: `x.name`, `obj.method()`, `pkg.Func`.
fn through_value(name: Node) -> bool {
    let Some(mut parent) = name.parent() else {
        return false;
    };
    if parent.kind() == "generic_name" {
        if let Some(up) = parent.parent() {
            parent = up;
        }
    }
    match parent.kind() {
        "field_expression"
        | "member_expression"
        | "attribute"
        | "selector_expression"
        | "member_access_expression" => true,
        "method_invocation" => parent.child_by_field_name("object").is_some(),
        _ => false,
    }
}

/// The innermost definition holding a byte: the last one, in start order, that holds it.
fn innermost(definitions: &[Definition], at: usize) -> Option<usize> {
    let after = definitions.partition_point(|definition| definition.start_byte <= at);
    (0..after)
        .rev()
        .find(|&index| definitions[index].end_byte > at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(extension: &str, text: &str) -> Symbols {
        let grammar = grammars::for_extension(extension).expect("a grammar");
        read(grammar, text, true, &AtomicBool::new(false)).unwrap()
    }

    /// `kind name start-end`, with two spaces per level of nesting.
    fn shape(symbols: &Symbols) -> Vec<String> {
        symbols
            .definitions
            .iter()
            .map(|definition| {
                let mut depth = 0;
                let mut parent = definition.parent;
                while let Some(index) = parent {
                    depth += 1;
                    parent = symbols.definitions[index].parent;
                }
                format!(
                    "{}{} {} {}-{}",
                    "  ".repeat(depth),
                    definition.kind,
                    definition.name,
                    definition.start,
                    definition.end
                )
            })
            .collect()
    }

    fn references(symbols: &Symbols) -> Vec<String> {
        symbols
            .references
            .iter()
            .map(|reference| format!("{} {} {}", reference.kind, reference.name, reference.line))
            .collect()
    }

    #[test]
    fn every_query_compiles_against_its_grammar() {
        for index in 0..grammars::GRAMMARS.len() {
            grammars::compiled(index).unwrap();
        }
    }

    #[test]
    fn java_lists_constructors_enums_records_and_nested_types() {
        let symbols = outline(
            "java",
            "package a;\n@Deprecated\npublic class Map3D extends Base {\n    public Map3D(int x) { }\n    @Override\n    public void run() {\n        render(new Camera(), new java.util.Date());\n        list.forEach(this::draw);\n    }\n    void render(Camera c,\n                Layer l) { }\n    interface Listener { void changed(); }\n    enum Mode { A; void m() {} }\n    record Point(int x) { Point { } }\n}\n",
        );
        assert_eq!(
            shape(&symbols),
            [
                "class Map3D 2-15",
                "  constructor Map3D 4-4",
                "  method run 5-9",
                "  method render 10-11",
                "  interface Listener 12-12",
                "    method changed 12-12",
                "  enum Mode 13-13",
                "    method m 13-13",
                "  record Point 14-14",
                "    constructor Point 14-14",
            ]
        );
        // The line that names it, not the annotation the declaration starts with.
        assert_eq!(symbols.definitions[2].signature, "public void run() {");
        let found = references(&symbols);
        for expected in [
            "type Base 3",
            "call render 7",
            "new Camera 7",
            "new Date 7",
            "call forEach 8",
            "call draw 8",
            "type Camera 10",
        ] {
            assert!(
                found.contains(&expected.to_string()),
                "{expected}: {found:?}"
            );
        }
        // The class's own name is a definition, not a reference to itself.
        assert!(!found.iter().any(|reference| reference.ends_with("Map3D 3")));
        assert!(!symbols.errors);
    }

    #[test]
    fn rust_puts_methods_under_their_impl_and_trait() {
        let symbols = outline(
            "rs",
            "pub struct Foo<T> { a: T }\npub trait Draw { fn draw(&self); }\nimpl<T> Draw for Foo<T> {\n    fn draw(&self) { helper(1); self.render(); println!(\"x\"); }\n}\nfn helper(x: i32) -> Foo<i32> { Foo { a: x } }\nmod inner { pub const MAX: usize = 3; }\n",
        );
        assert_eq!(
            shape(&symbols),
            [
                "struct Foo 1-1",
                "trait Draw 2-2",
                "  method draw 2-2",
                "impl Foo<T> 3-5",
                "  method draw 4-4",
                "function helper 6-6",
                "module inner 7-7",
                "  constant MAX 7-7",
            ]
        );
        let found = references(&symbols);
        for expected in [
            "type Draw 3",
            "call helper 4",
            "call render 4",
            "macro println 4",
            "new Foo 6",
        ] {
            assert!(
                found.contains(&expected.to_string()),
                "{expected}: {found:?}"
            );
        }
    }

    #[test]
    fn python_javascript_and_typescript_read_their_own_shapes() {
        let python = outline(
            "py",
            "class Shape(Base):\n    def __init__(self):\n        self.a = compute(1)\ndef compute(x):\n    return Shape()\n",
        );
        assert_eq!(
            shape(&python),
            [
                "class Shape 1-3",
                "  method __init__ 2-3",
                "function compute 4-5"
            ]
        );
        assert!(references(&python).contains(&"call compute 3".to_string()));
        assert!(references(&python).contains(&"type Base 1".to_string()));

        let javascript = outline(
            "jsx",
            "class A extends B { run() { helper(); } }\nconst arrow = (x) => x;\nfunction View() { return <Panel title=\"x\" />; }\n",
        );
        assert_eq!(
            shape(&javascript),
            [
                "class A 1-1",
                "  method run 1-1",
                "function arrow 2-2",
                "function View 3-3"
            ]
        );
        assert!(references(&javascript).contains(&"call Panel 3".to_string()));

        let typescript = outline(
            "ts",
            "export interface Shape { area(): number }\ntype Id = string;\nenum Color { Red }\nexport class Circle extends Base implements Shape {\n    area(): number { return compute(1); }\n}\nnamespace NS { export function f() {} }\n",
        );
        assert_eq!(
            shape(&typescript),
            [
                "interface Shape 1-1",
                "  method area 1-1",
                "type Id 2-2",
                "enum Color 3-3",
                "class Circle 4-6",
                "  method area 5-5",
                "module NS 7-7",
                "  function f 7-7",
            ]
        );
        assert!(references(&typescript).contains(&"type Shape 4".to_string()));
        assert!(outline("tsx", "const Row = () => <Panel />;\n")
            .references
            .iter()
            .any(|reference| reference.name == "Panel"));
    }

    #[test]
    fn go_c_cpp_and_csharp_read_their_own_shapes() {
        let go = outline(
            "go",
            "package main\ntype Shape interface { Area() float64 }\ntype Rect struct { W float64 }\nfunc (r *Rect) Area() float64 { return r.W }\nfunc main() { r := Rect{W: 1}; r.Area() }\n",
        );
        assert_eq!(
            shape(&go),
            [
                "interface Shape 2-2",
                "  method Area 2-2",
                "struct Rect 3-3",
                "method Area 4-4",
                "function main 5-5",
            ]
        );
        assert!(references(&go).contains(&"new Rect 5".to_string()));

        let c = outline(
            "c",
            "#define MAX(a, b) ((a) > (b) ? (a) : (b))\nstruct point { int x; };\nstatic int add(int a, int b);\nchar *name(void) { return \"n\"; }\nint add(int a, int b) { return MAX(a, b); }\n",
        );
        assert_eq!(
            shape(&c),
            [
                "macro MAX 1-1",
                "struct point 2-2",
                "declaration add 3-3",
                "function name 4-4",
                "function add 5-5",
            ]
        );

        let cpp = outline(
            "h",
            "namespace geo {\nclass Shape {\npublic:\n    virtual double area() const = 0;\n    int id() const { return 1; }\n};\ndouble Shape::area() const { return 0; }\n}\n",
        );
        assert_eq!(
            shape(&cpp),
            [
                "namespace geo 1-8",
                "  class Shape 2-6",
                "    declaration area 4-4",
                "    method id 5-5",
                "  method Shape::area 7-7",
            ]
        );

        let csharp = outline(
            "cs",
            "namespace Geo {\n    public class Circle : Shape {\n        public double Radius { get; set; }\n        public Circle(double r) { }\n        public double Area() { return Compute(1); }\n    }\n    public record Point(double X);\n}\n",
        );
        assert_eq!(
            shape(&csharp),
            [
                "namespace Geo 1-8",
                "  class Circle 2-6",
                "    property Radius 3-3",
                "    constructor Circle 4-4",
                "    method Area 5-5",
                "  record Point 7-7",
            ]
        );
        assert!(references(&csharp).contains(&"type Shape 2".to_string()));
        assert!(references(&csharp).contains(&"call Compute 5".to_string()));
    }

    #[test]
    fn a_syntax_error_keeps_the_definitions_the_parser_could_place() {
        let symbols = outline(
            "java",
            "class A {\n    void ok() { }\n    void broken( { \n}\nclass B { void later() { } }\n",
        );
        assert!(symbols.errors);
        assert!(symbols
            .definitions
            .iter()
            .any(|definition| definition.name == "ok"));
    }

    #[test]
    fn a_cancelled_parse_ends_with_the_cancel_error() {
        let grammar = grammars::for_extension("rs").unwrap();
        let text = "fn a() {}\n".repeat(200_000);
        let error = read(grammar, &text, false, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(error, "Tool cancelled");
    }
}
