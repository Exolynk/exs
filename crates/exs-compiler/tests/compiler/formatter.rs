use super::*;

/// Formats valid source into a stable, reparsable canonical layout.
#[test]
fn formats_source_into_canonical_layout() {
    let source = "import \"./math.exs\" as math;use math::{add as plus,Point};fn main(value:Int)->Int{let point=Point{value:value};if value>0{ret plus(point.value,1);}else{ret 0;}}";
    let formatted = match format(Source::new("format.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "import \"./math.exs\" as math;\nuse math::{add as plus, Point};\n\nfn main(value: Int) -> Int {\n    let point = Point {value: value};\n    if value > 0 {\n        ret plus(point.value, 1);\n    }\n    else {\n        ret 0;\n    }\n}\n"
    );
    let reformatted = match format(Source::new("format.exs", &formatted)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("reformatting failed: {error}"),
    };
    assert_eq!(reformatted, formatted);
}

/// Preserves general source-visible type tests during canonical formatting.
#[test]
fn formats_general_type_tests() {
    let source = "type Label{text:String}fn main(value:Any){ret value is String|Label;}";
    let formatted = match format(Source::new("format-is-type.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "type Label {\n    text: String,\n}\n\nfn main(value: Any) {\n    ret value is String | Label;\n}\n"
    );
}

/// Retains comments and empty source lines while canonicalizing ExS syntax.
#[test]
fn formatter_preserves_comments_and_blank_lines() {
    let source = "//file\n\nfn main(){\n//before\nlet value=1; //trailing\n\n//between\nret value;\n//last\n}";
    let formatted = match format(Source::new("format-trivia.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "// file\n\nfn main() {\n    // before\n    let value = 1;\n    // trailing\n\n    // between\n    ret value;\n    // last\n}\n"
    );
    let reformatted = match format(Source::new("format-trivia.exs", &formatted)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(reformatted, formatted);
}

/// Keeps module documentation and header comments, and the blank line after them, above a
/// documented declaration.
#[test]
fn formatter_preserves_module_documentation() {
    let formatted_source =
        "//! Module docs.\n//! Second line.\n\n/// Function docs.\nfn main() {\n    ret 1;\n}\n";
    let cases = [
        (formatted_source, formatted_source),
        (
            "//!Module docs.\n//!Second line.\n\n\n/// Function docs.\n\nfn main(){ret 1;}",
            formatted_source,
        ),
        (
            "// Header.\n\n/// Function docs.\nfn main() {\n    ret 1;\n}\n",
            "// Header.\n\n/// Function docs.\nfn main() {\n    ret 1;\n}\n",
        ),
    ];
    for (source, expected) in cases {
        let formatted = match format(Source::new("format-module-docs.exs", source)) {
            Ok(formatted) => formatted,
            Err(error) => panic!("formatting failed: {error}"),
        };
        assert_eq!(formatted, expected);
        let reformatted = match format(Source::new("format-module-docs.exs", &formatted)) {
            Ok(formatted) => formatted,
            Err(error) => panic!("reformatting failed: {error}"),
        };
        assert_eq!(reformatted, formatted);
    }
}

/// Canonicalizes empty functions and documentation-declaration boundaries on reformatting.
#[test]
fn formatter_normalizes_empty_blocks_and_preserves_declaration_spacing() {
    let source = "\n\n///asdasdasd\nfn main() {\n    let value = 21 * 2;\n    Host::call(\"println\", \"The result is\", value);\n    //lala\n    ret value;\n}\n\n\n///Hallo\n\nfn test() {\n\n\n}\n";
    let formatted = match format(Source::new("format-empty-block.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "/// asdasdasd\nfn main() {\n    let value = 21 * 2;\n    Host::call(\"println\", \"The result is\", value);\n    // lala\n    ret value;\n}\n\n/// Hallo\nfn test() {}\n"
    );
    let reformatted = match format(Source::new("format-empty-block.exs", &formatted)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("reformatting failed: {error}"),
    };
    assert_eq!(reformatted, formatted);
}

/// Preserves conditional chains instead of converting them into nested else blocks.
#[test]
fn formats_else_if_chains() {
    let source = "fn main(value:Int)->Int{if value>0{ret 1;}else if value<0{ret -1;}else{ret 0;}}";
    let formatted = match format(Source::new("format-else-if.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "fn main(value: Int) -> Int {\n    if value > 0 {\n        ret 1;\n    }\n    else if value < 0 {\n        ret -1;\n    }\n    else {\n        ret 0;\n    }\n}\n"
    );
    assert!(
        compile(
            Source::new("format-else-if.exs", &formatted),
            CompileOptions::default()
        )
        .is_ok()
    );
}

/// Formats standalone lexical blocks without treating them as object expressions.
#[test]
fn formats_standalone_lexical_blocks() {
    let source = "fn main(input)->Int{let value=1;{let value=2;}ret value;}";
    let formatted = match format(Source::new("format-block.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "fn main(input) -> Int {\n    let value = 1;\n    {\n        let value = 2;\n    }\n    ret value;\n}\n"
    );
    assert!(
        compile(
            Source::new("format-block.exs", &formatted),
            CompileOptions::default()
        )
        .is_ok()
    );
}

/// Rejects malformed source instead of attempting a best-effort rewrite.
#[test]
fn formatter_returns_syntax_diagnostics() {
    let error = match format(Source::new("format-error.exs", "fn main( {")) {
        Ok(_) => panic!("malformed source was formatted"),
        Err(error) => error,
    };
    assert!(!error.diagnostics.is_empty());
}

/// Formats statement-block match arms in their compact expression position.
#[test]
fn formats_match_block_arms() {
    let formatted = match format(Source::new(
        "format-match.exs",
        "enum Color{Transparent,}fn main(value:Color)->Int{ret match value{Color::Transparent=>{ret -1;}};}",
    )) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert_eq!(
        formatted,
        "enum Color {\n    Transparent,\n}\n\nfn main(value: Color) -> Int {\n    ret match value { Color::Transparent => { ret -1; } };\n}\n"
    );
}

/// Keeps declarations in source order, so their comments stay with them.
#[test]
fn keeps_declarations_in_source_order() {
    let source = "// Helpers\n/// Helper.\nfn helper() { ret 1; }\n\n// Types\n/// A point.\ntype Point { x: Int }\n\nfn main() { ret helper(); }\n";
    let formatted = match format(Source::new("./main.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert!(
        formatted.starts_with(
            "// Helpers\n/// Helper.\nfn helper() {\n    ret 1;\n}\n\n// Types\n/// A point.\ntype Point {"
        ),
        "{formatted}"
    );
}

/// Keeps closures with an expression body in their short form.
#[test]
fn formats_expression_closures() {
    let formatted = match format(Source::new(
        "./main.exs",
        "fn main(){let f=(v)=>v*2;let g=(v)=>{ret v;};ret f(1);}",
    )) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    assert!(formatted.contains("let f = (v) => v * 2;"), "{formatted}");
    assert!(
        formatted.contains("let g = (v) => { ret v; };"),
        "{formatted}"
    );
}

/// Keeps closures meaning the same: Object bodies stay parenthesized, variadic parameters keep
/// their `...`, and closures followed by a method call stay parenthesized.
#[test]
fn formats_closures_without_changing_their_meaning() {
    let source = "fn main()->Any{let make=()=>({a:1});let rest=(first,more...)=>more;\
        let typed=(value:Int,more:Int...)=>more;let text=((x)=>x).to_string();\
        let negated=!((x)=>x).to_string().is_empty();let passed=[(x)=>x*2];\
        ret [make(),rest(1,2),typed(1,2),text,negated,passed];}";
    let formatted = match format(Source::new("./main.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    for expected in [
        "let make = () => ({a: 1});",
        "let rest = (first, more...) => more;",
        "let typed = (value: Int, more: Int...) => more;",
        "let text = ((x) => x).to_string();",
        "let negated = !((x) => x).to_string().is_empty();",
        "let passed = [(x) => x * 2];",
    ] {
        assert!(formatted.contains(expected), "{expected}\n{formatted}");
    }
    let reformatted = match format(Source::new("./main.exs", &formatted)) {
        Ok(reformatted) => reformatted,
        Err(error) => panic!("reformatting failed: {error}"),
    };
    assert_eq!(reformatted, formatted);
    if let Err(error) = compile(
        Source::new("./main.exs", &formatted),
        CompileOptions::default(),
    ) {
        panic!("formatted source does not compile: {error}");
    }
}

/// Keeps the type annotations of `let` and `for` bindings, which decode host-boundary values, in
/// ordinary statements and in inline closure blocks.
#[test]
fn formatter_preserves_binding_type_annotations() {
    let source = "type Item{name:String}fn main(input:Object)->Any{\
        let item:Item=input.get(\"item\");\
        for entry:Item in input.get(\"items\"){let name:String|None=entry.name;}\
        let f=(x:Int)=>{let y:Int=x;for z:Int in [1]{let q:List<Int> =[z];}ret y;};\
        let plain=f(1);for value in [plain]{ret value;}ret item;}";
    let formatted = match format(Source::new("./main.exs", source)) {
        Ok(formatted) => formatted,
        Err(error) => panic!("formatting failed: {error}"),
    };
    for expected in [
        "    let item: Item = input.get(\"item\");\n",
        "    for entry: Item in input.get(\"items\") {\n        let name: String | None = entry.name;\n",
        "let f = (x: Int) => { let y: Int = x; for z: Int in [1] { let q: List<Int> = [z]; } ret y; };",
        "    let plain = f(1);\n    for value in [plain] {\n",
    ] {
        assert!(formatted.contains(expected), "{expected}\n{formatted}");
    }
    let reformatted = match format(Source::new("./main.exs", &formatted)) {
        Ok(reformatted) => reformatted,
        Err(error) => panic!("reformatting failed: {error}"),
    };
    assert_eq!(reformatted, formatted);
    if let Err(error) = compile(
        Source::new("./main.exs", &formatted),
        CompileOptions::default(),
    ) {
        panic!("formatted source does not compile: {error}");
    }
}
