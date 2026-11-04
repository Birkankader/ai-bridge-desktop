//! The languages the symbol tools read, and the tree-sitter queries that find their definitions
//! and references.
//!
//! Each definition pattern captures the whole declaration as `@definition.<kind>` and its name as
//! `@name`; each reference pattern captures the name as `@name` and a node as `@reference.<kind>`.
//! A node one pattern lists earlier wins over a later one, so a specific pattern (a Go struct) goes
//! before a general one (any Go type). The queries are this app's own: the `tags.scm` files the
//! grammar crates ship leave out what an outline needs (Java constructors, enums and records).
//! A test compiles every query against its grammar, so a pattern naming a node the grammar does
//! not have fails the build's tests, not a user's chat.

use std::sync::OnceLock;
use tree_sitter::{Language, Query};

pub(super) struct Grammar {
    pub(super) name: &'static str,
    extensions: &'static [&'static str],
    language: fn() -> Language,
    definitions: &'static str,
    references: &'static str,
}

pub(super) struct Compiled {
    pub(super) language: Language,
    pub(super) definitions: Query,
    pub(super) references: Query,
}

const JAVA_DEFINITIONS: &str = r#"
(class_declaration name: (identifier) @name) @definition.class
(interface_declaration name: (identifier) @name) @definition.interface
(enum_declaration name: (identifier) @name) @definition.enum
(record_declaration name: (identifier) @name) @definition.record
(annotation_type_declaration name: (identifier) @name) @definition.annotation
(method_declaration name: (identifier) @name) @definition.method
(constructor_declaration name: (identifier) @name) @definition.constructor
(compact_constructor_declaration name: (identifier) @name) @definition.constructor
"#;

const JAVA_REFERENCES: &str = r#"
(method_invocation name: (identifier) @name) @reference.call
(method_reference "::" (identifier) @name) @reference.call
(object_creation_expression type: [
  (type_identifier) @name
  (scoped_type_identifier (type_identifier) @name .)
  (generic_type [(type_identifier) @name (scoped_type_identifier (type_identifier) @name .)])
]) @reference.new
(type_identifier) @name @reference.type
"#;

const RUST_DEFINITIONS: &str = r#"
(struct_item name: (type_identifier) @name) @definition.struct
(enum_item name: (type_identifier) @name) @definition.enum
(union_item name: (type_identifier) @name) @definition.union
(type_item name: (type_identifier) @name) @definition.type
(trait_item name: (type_identifier) @name) @definition.trait
(mod_item name: (identifier) @name) @definition.module
(macro_definition name: (identifier) @name) @definition.macro
(impl_item type: (_) @name) @definition.impl
(function_item name: (identifier) @name) @definition.function
(function_signature_item name: (identifier) @name) @definition.function
(const_item name: (identifier) @name) @definition.constant
(static_item name: (identifier) @name) @definition.constant
"#;

const RUST_REFERENCES: &str = r#"
(call_expression function: [
  (identifier) @name
  (field_expression field: (field_identifier) @name)
  (scoped_identifier name: (identifier) @name)
  (generic_function function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
    (scoped_identifier name: (identifier) @name)
  ])
]) @reference.call
(macro_invocation macro: [(identifier) @name (scoped_identifier name: (identifier) @name)]) @reference.macro
(struct_expression name: [(type_identifier) @name (scoped_type_identifier name: (type_identifier) @name)]) @reference.new
(type_identifier) @name @reference.type
"#;

const PYTHON_DEFINITIONS: &str = r#"
(class_definition name: (identifier) @name) @definition.class
(function_definition name: (identifier) @name) @definition.function
"#;

const PYTHON_REFERENCES: &str = r#"
(call function: [(identifier) @name (attribute attribute: (identifier) @name)]) @reference.call
(class_definition superclasses: (argument_list [(identifier) @name (attribute attribute: (identifier) @name)])) @reference.type
"#;

const JAVASCRIPT_DEFINITIONS: &str = r#"
(class_declaration name: (_) @name) @definition.class
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(method_definition name: (_) @name) @definition.method
(field_definition property: (_) @name value: [(arrow_function) (function_expression)]) @definition.method
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @definition.function
(variable_declarator name: (identifier) @name value: (class)) @definition.class
"#;

const JAVASCRIPT_REFERENCES: &str = r#"
(call_expression function: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(new_expression constructor: [(identifier) @name (member_expression property: (_) @name)]) @reference.new
(class_heritage (identifier) @name) @reference.type
(jsx_opening_element name: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(jsx_self_closing_element name: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
"#;

const TYPESCRIPT_DEFINITIONS: &str = r#"
(class_declaration name: (_) @name) @definition.class
(abstract_class_declaration name: (_) @name) @definition.class
(interface_declaration name: (_) @name) @definition.interface
(type_alias_declaration name: (_) @name) @definition.type
(enum_declaration name: (_) @name) @definition.enum
(module name: (_) @name) @definition.module
(internal_module name: (_) @name) @definition.module
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(function_signature name: (_) @name) @definition.function
(method_definition name: (_) @name) @definition.method
(method_signature name: (_) @name) @definition.method
(abstract_method_signature name: (_) @name) @definition.method
(public_field_definition name: (_) @name value: [(arrow_function) (function_expression)]) @definition.method
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @definition.function
(variable_declarator name: (identifier) @name value: (class)) @definition.class
"#;

const TYPESCRIPT_REFERENCES: &str = r#"
(call_expression function: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(new_expression constructor: [(identifier) @name (member_expression property: (_) @name)]) @reference.new
(extends_clause value: (identifier) @name) @reference.type
(type_identifier) @name @reference.type
"#;

const TSX_REFERENCES: &str = r#"
(call_expression function: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(new_expression constructor: [(identifier) @name (member_expression property: (_) @name)]) @reference.new
(extends_clause value: (identifier) @name) @reference.type
(jsx_opening_element name: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(jsx_self_closing_element name: [(identifier) @name (member_expression property: (_) @name)]) @reference.call
(type_identifier) @name @reference.type
"#;

const GO_DEFINITIONS: &str = r#"
(function_declaration name: (identifier) @name) @definition.function
(method_declaration name: (field_identifier) @name) @definition.method
(type_spec name: (type_identifier) @name type: (struct_type)) @definition.struct
(type_spec name: (type_identifier) @name type: (interface_type)) @definition.interface
(type_spec name: (type_identifier) @name) @definition.type
(type_alias name: (type_identifier) @name) @definition.type
(method_elem name: (field_identifier) @name) @definition.method
"#;

const GO_REFERENCES: &str = r#"
(call_expression function: [(identifier) @name (selector_expression field: (field_identifier) @name)]) @reference.call
(composite_literal type: (type_identifier) @name) @reference.new
(type_identifier) @name @reference.type
"#;

const C_DEFINITIONS: &str = r#"
(function_definition declarator: (function_declarator declarator: (identifier) @name)) @definition.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @definition.function
(function_definition declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)))) @definition.function
(declaration declarator: (function_declarator declarator: (identifier) @name)) @definition.declaration
(declaration declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @definition.declaration
(struct_specifier name: (type_identifier) @name body: (_)) @definition.struct
(union_specifier name: (type_identifier) @name body: (_)) @definition.union
(enum_specifier name: (type_identifier) @name body: (_)) @definition.enum
(type_definition declarator: (type_identifier) @name) @definition.type
(preproc_function_def name: (identifier) @name) @definition.macro
"#;

const C_REFERENCES: &str = r#"
(call_expression function: [(identifier) @name (field_expression field: (field_identifier) @name)]) @reference.call
(type_identifier) @name @reference.type
"#;

const CPP_DEFINITIONS: &str = r#"
(class_specifier name: (_) @name body: (_)) @definition.class
(struct_specifier name: (_) @name body: (_)) @definition.struct
(union_specifier name: (_) @name body: (_)) @definition.union
(enum_specifier name: (_) @name body: (_)) @definition.enum
(namespace_definition name: (_) @name) @definition.namespace
(alias_declaration name: (type_identifier) @name) @definition.type
(type_definition declarator: (type_identifier) @name) @definition.type
(function_definition declarator: (function_declarator declarator: (_) @name)) @definition.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (_) @name))) @definition.function
(function_definition declarator: (reference_declarator (function_declarator declarator: (_) @name))) @definition.function
(field_declaration declarator: (function_declarator declarator: (_) @name)) @definition.declaration
(declaration declarator: (function_declarator declarator: (_) @name)) @definition.declaration
(preproc_function_def name: (identifier) @name) @definition.macro
"#;

const CPP_REFERENCES: &str = r#"
(call_expression function: [
  (identifier) @name
  (field_expression field: (field_identifier) @name)
  (qualified_identifier name: (identifier) @name)
  (template_function name: (identifier) @name)
]) @reference.call
(new_expression type: (type_identifier) @name) @reference.new
(type_identifier) @name @reference.type
"#;

const CSHARP_DEFINITIONS: &str = r#"
(class_declaration name: (identifier) @name) @definition.class
(struct_declaration name: (identifier) @name) @definition.struct
(interface_declaration name: (identifier) @name) @definition.interface
(enum_declaration name: (identifier) @name) @definition.enum
(record_declaration name: (identifier) @name) @definition.record
(namespace_declaration name: (_) @name) @definition.namespace
(file_scoped_namespace_declaration name: (_) @name) @definition.namespace
(method_declaration name: (identifier) @name) @definition.method
(constructor_declaration name: (identifier) @name) @definition.constructor
(destructor_declaration name: (identifier) @name) @definition.destructor
(property_declaration name: (identifier) @name) @definition.property
(delegate_declaration name: (identifier) @name) @definition.delegate
(local_function_statement name: (identifier) @name) @definition.function
"#;

const CSHARP_REFERENCES: &str = r#"
(invocation_expression function: [
  (identifier) @name
  (generic_name (identifier) @name)
  (member_access_expression name: [(identifier) @name (generic_name (identifier) @name)])
]) @reference.call
(object_creation_expression type: [(identifier) @name (generic_name (identifier) @name)]) @reference.new
(base_list (identifier) @name) @reference.type
(variable_declaration type: (identifier) @name) @reference.type
(parameter type: (identifier) @name) @reference.type
(method_declaration returns: (identifier) @name) @reference.type
(property_declaration type: (identifier) @name) @reference.type
(type_argument_list (identifier) @name) @reference.type
"#;

pub(super) static GRAMMARS: &[Grammar] = &[
    Grammar {
        name: "Java",
        extensions: &["java"],
        language: || tree_sitter_java::LANGUAGE.into(),
        definitions: JAVA_DEFINITIONS,
        references: JAVA_REFERENCES,
    },
    Grammar {
        name: "Rust",
        extensions: &["rs"],
        language: || tree_sitter_rust::LANGUAGE.into(),
        definitions: RUST_DEFINITIONS,
        references: RUST_REFERENCES,
    },
    Grammar {
        name: "Python",
        extensions: &["py", "pyi", "pyw"],
        language: || tree_sitter_python::LANGUAGE.into(),
        definitions: PYTHON_DEFINITIONS,
        references: PYTHON_REFERENCES,
    },
    Grammar {
        name: "JavaScript",
        extensions: &["js", "mjs", "cjs", "jsx"],
        language: || tree_sitter_javascript::LANGUAGE.into(),
        definitions: JAVASCRIPT_DEFINITIONS,
        references: JAVASCRIPT_REFERENCES,
    },
    Grammar {
        name: "TypeScript",
        extensions: &["ts", "mts", "cts"],
        language: || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        definitions: TYPESCRIPT_DEFINITIONS,
        references: TYPESCRIPT_REFERENCES,
    },
    Grammar {
        name: "TSX",
        extensions: &["tsx"],
        language: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        definitions: TYPESCRIPT_DEFINITIONS,
        references: TSX_REFERENCES,
    },
    Grammar {
        name: "Go",
        extensions: &["go"],
        language: || tree_sitter_go::LANGUAGE.into(),
        definitions: GO_DEFINITIONS,
        references: GO_REFERENCES,
    },
    Grammar {
        name: "C",
        extensions: &["c"],
        language: || tree_sitter_c::LANGUAGE.into(),
        definitions: C_DEFINITIONS,
        references: C_REFERENCES,
    },
    Grammar {
        name: "C++",
        extensions: &[
            "cpp", "cc", "cxx", "c++", "h", "hpp", "hh", "hxx", "h++", "ipp", "inl", "tpp",
        ],
        language: || tree_sitter_cpp::LANGUAGE.into(),
        definitions: CPP_DEFINITIONS,
        references: CPP_REFERENCES,
    },
    Grammar {
        name: "C#",
        extensions: &["cs"],
        language: || tree_sitter_c_sharp::LANGUAGE.into(),
        definitions: CSHARP_DEFINITIONS,
        references: CSHARP_REFERENCES,
    },
];

/// The grammar of a file name's extension. A `.h` header is read as C++, which reads C headers too.
pub(super) fn for_extension(extension: &str) -> Option<usize> {
    GRAMMARS.iter().position(|grammar| {
        grammar
            .extensions
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// A grammar with its queries compiled once per process.
pub(super) fn compiled(index: usize) -> Result<&'static Compiled, String> {
    static COMPILED: OnceLock<Vec<Result<Compiled, String>>> = OnceLock::new();
    COMPILED
        .get_or_init(|| {
            GRAMMARS
                .iter()
                .map(|grammar| {
                    let language = (grammar.language)();
                    let definitions = Query::new(&language, grammar.definitions)
                        .map_err(|error| format!("{} definitions: {error}", grammar.name))?;
                    let references = Query::new(&language, grammar.references)
                        .map_err(|error| format!("{} references: {error}", grammar.name))?;
                    Ok(Compiled {
                        language,
                        definitions,
                        references,
                    })
                })
                .collect()
        })
        .get(index)
        .ok_or_else(|| "unknown grammar".to_string())?
        .as_ref()
        .map_err(Clone::clone)
}
