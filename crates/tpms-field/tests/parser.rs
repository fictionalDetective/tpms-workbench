// SPDX-License-Identifier: Apache-2.0

//! P1-03: formula parser grammar, spans, parameters and readable errors.

use tpms_field::{
    Arena, Axis, ExprId, ParamId, ParseError, ParsedExpression, ScalarEvaluator, Span, parse,
};

fn parse_ok(arena: &mut Arena, src: &str) -> ParsedExpression {
    match parse(arena, src) {
        Ok(parsed) => parsed,
        Err(error) => panic!("expected `{src}` to parse, got: {error}"),
    }
}

fn parse_err(arena: &mut Arena, src: &str) -> ParseError {
    match parse(arena, src) {
        Err(error) => error,
        Ok(parsed) => panic!("expected `{src}` to fail, got root {:?}", parsed.root()),
    }
}

fn field_at(arena: &Arena, root: ExprId, point: [f64; 3], params: &[f64]) -> f64 {
    let mut evaluator = ScalarEvaluator::new();
    match evaluator.eval(arena, root, point, params) {
        Ok(value) => value,
        Err(error) => panic!("evaluation failed: {error}"),
    }
}

fn assert_close(actual: f64, expected: f64) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= 1e-12 * scale,
        "actual {actual:?}, expected {expected:?}"
    );
}

fn build_gyroid(arena: &mut Arena) -> ExprId {
    let x_axis = arena.var(Axis::X);
    let y_axis = arena.var(Axis::Y);
    let z_axis = arena.var(Axis::Z);
    let sin_x = arena.sin(x_axis);
    let cos_y = arena.cos(y_axis);
    let term_x = arena.mul(sin_x, cos_y);
    let sin_y = arena.sin(y_axis);
    let cos_z = arena.cos(z_axis);
    let term_y = arena.mul(sin_y, cos_z);
    let sin_z = arena.sin(z_axis);
    let cos_x = arena.cos(x_axis);
    let term_z = arena.mul(sin_z, cos_x);
    let sum_xy = arena.add(term_x, term_y);
    arena.add(sum_xy, term_z)
}

#[test]
fn parsed_gyroid_uses_the_same_hash_consed_nodes() {
    let mut arena = Arena::new();
    let manual_root = build_gyroid(&mut arena);
    let src = "sin(x)*cos(y) + sin(y)*cos(z) + sin(z)*cos(x)";
    let first = parse_ok(&mut arena, src);
    assert_eq!(first.root(), manual_root);
    assert_eq!(first.parameters().len(), 0);

    let length_before = arena.len();
    let second = parse_ok(&mut arena, src);
    assert_eq!(second.root(), manual_root);
    assert_eq!(arena.len(), length_before);

    let point = [0.4, -0.7, 1.1];
    let parsed_value = field_at(&arena, first.root(), point, &[]);
    let direct = point[0].sin() * point[1].cos()
        + point[1].sin() * point[2].cos()
        + point[2].sin() * point[0].cos();
    assert_close(parsed_value, direct);
}

#[test]
fn operators_follow_precedence_and_associativity() {
    let cases: [(&str, [f64; 3], f64); 16] = [
        ("1 + 2 * 3", [0.0; 3], 7.0),
        ("(1 + 2) * 3", [0.0; 3], 9.0),
        ("10 - 3 - 2", [0.0; 3], 5.0),
        ("8 / 2 / 2", [0.0; 3], 2.0),
        ("-x^2", [3.0, 0.0, 0.0], -9.0),
        ("(-x)^2", [3.0, 0.0, 0.0], 9.0),
        ("x^-2", [2.0, 0.0, 0.0], 0.25),
        ("x^(-2)", [2.0, 0.0, 0.0], 0.25),
        ("2^3^2", [0.0; 3], 512.0),
        ("x^(2)", [3.0, 0.0, 0.0], 9.0),
        ("2^3*4", [0.0; 3], 32.0),
        ("2*3^2", [0.0; 3], 18.0),
        ("--x", [2.0, 0.0, 0.0], 2.0),
        (".5 + 1.5", [0.0; 3], 2.0),
        ("1e2 + 2.5e-1", [0.0; 3], 100.25),
        (" 1 +\t2\n* 3 ", [0.0; 3], 7.0),
    ];
    for (src, point, expected) in cases {
        let mut arena = Arena::new();
        let parsed = parse_ok(&mut arena, src);
        let actual = field_at(&arena, parsed.root(), point, &[]);
        assert_close(actual, expected);
    }
}

#[test]
fn builtin_functions_evaluate_with_their_arity() {
    let point: [f64; 3] = [0.5, -0.75, 1.25];
    let cases: [(&str, f64); 10] = [
        ("sin(x)", point[0].sin()),
        ("cos(y)", point[1].cos()),
        ("exp(z)", point[2].exp()),
        ("abs(x - y)", (point[0] - point[1]).abs()),
        ("min(x, y)", point[0].min(point[1])),
        ("max(x, y)", point[0].max(point[1])),
        ("min(max(x, y), z)", point[0].max(point[1]).min(point[2])),
        ("sin ( x )", point[0].sin()),
        ("abs(-x)", point[0].abs()),
        ("exp(x * 2)", (point[0] * 2.0).exp()),
    ];
    for (src, expected) in cases {
        let mut arena = Arena::new();
        let parsed = parse_ok(&mut arena, src);
        let actual = field_at(&arena, parsed.root(), point, &[]);
        assert_close(actual, expected);
    }
}

#[test]
fn parameters_bind_names_in_first_occurrence_order() {
    let mut arena = Arena::new();
    let src = "gain * x + bias + gain";
    let parsed = parse_ok(&mut arena, src);
    assert_eq!(parsed.parameters(), ["gain".to_owned(), "bias".to_owned()]);
    assert_eq!(parsed.parameter_id("gain"), Some(ParamId::new(0)));
    assert_eq!(parsed.parameter_id("bias"), Some(ParamId::new(1)));
    assert_eq!(parsed.parameter_id("missing"), None);
    assert_eq!(parsed.parameter_name(ParamId::new(0)), Some("gain"));
    assert_eq!(parsed.parameter_name(ParamId::new(1)), Some("bias"));
    assert_eq!(parsed.parameter_name(ParamId::new(2)), None);

    let value = field_at(&arena, parsed.root(), [4.0, 0.0, 0.0], &[2.0, 3.0]);
    assert_close(value, 13.0);

    let length_before = arena.len();
    let again = parse_ok(&mut arena, src);
    assert_eq!(again.root(), parsed.root());
    assert_eq!(again.parameters(), parsed.parameters());
    assert_eq!(arena.len(), length_before);
}

#[test]
fn whitespace_and_identifier_spelling_are_preserved() {
    let mut arena = Arena::new();
    let compact = parse_ok(&mut arena, "sin(x)*cos(y)+1.0");
    let spaced = parse_ok(&mut arena, "  sin ( x )\n* cos(y)\t+ 1.0 ");
    assert_eq!(spaced.root(), compact.root());

    let mut named = Arena::new();
    let parsed = parse_ok(&mut named, "gain_1 * gain_1 + _offset2");
    assert_eq!(
        parsed.parameters(),
        ["gain_1".to_owned(), "_offset2".to_owned()]
    );
}

#[test]
fn span_and_error_accessors_report_positions() {
    let span = Span::new(2, 5);
    assert_eq!(span.start(), 2);
    assert_eq!(span.end(), 5);
    assert_eq!(span.len(), 3);
    assert!(!span.is_empty());
    assert_eq!(span.to_string(), "2..5");
    assert!(Span::default().is_empty());
    assert!(Span::new(5, 2).is_empty());
    assert_eq!(Span::new(5, 2).len(), 0);

    let mut arena = Arena::new();
    let error = parse_err(&mut arena, "x + )");
    assert_eq!(error.span(), Span::new(4, 5));
    assert_eq!(error.line(), 1);
    assert_eq!(error.column(), 5);
    assert_eq!(error.message(), "expected expression, found `)`");
    assert_eq!(
        error.to_string(),
        "line 1, column 5: expected expression, found `)`"
    );
    let dynamic: &dyn std::error::Error = &error;
    assert!(dynamic.to_string().contains("column 5"));

    let multiline = parse_err(&mut Arena::new(), "x +\n  * y");
    assert_eq!(multiline.span(), Span::new(6, 7));
    assert_eq!(multiline.line(), 2);
    assert_eq!(multiline.column(), 3);

    let unicode = parse_err(&mut Arena::new(), "x + π");
    assert_eq!(unicode.span(), Span::new(4, 6));
    assert_eq!(unicode.line(), 1);
    assert_eq!(unicode.column(), 5);
    assert_eq!(unicode.message(), "unexpected character `π`");
}

#[test]
fn syntax_errors_point_at_the_offending_text() {
    let cases: [(&str, usize, usize, &str); 14] = [
        ("", 0, 0, "expected expression, found end of input"),
        ("x +", 3, 3, "expected expression, found end of input"),
        ("x + )", 4, 5, "expected expression, found `)`"),
        ("sin(x", 5, 5, "expected `)`, found end of input"),
        ("(x + 1))", 7, 8, "unexpected `)` after expression"),
        ("sin()", 0, 5, "function `sin` expects 1 argument, found 0"),
        (
            "sin(x, y)",
            0,
            9,
            "function `sin` expects 1 argument, found 2",
        ),
        (
            "min(x)",
            0,
            6,
            "function `min` expects 2 arguments, found 1",
        ),
        (
            "min(x, y, z)",
            0,
            12,
            "function `min` expects 2 arguments, found 3",
        ),
        ("sin(x,)", 6, 7, "expected expression, found `)`"),
        (
            "x(y)",
            0,
            1,
            "`x` is a variable, not a function; use `*` for multiplication",
        ),
        ("sin + x", 0, 3, "function `sin` must be followed by `(`"),
        (
            "x^2.5",
            2,
            5,
            "power exponent must be an integer literal, found `2.5`",
        ),
        (
            "x^y",
            2,
            3,
            "power exponent must be an integer literal, found `y`",
        ),
    ];
    for (src, start, end, message) in cases {
        let error = parse_err(&mut Arena::new(), src);
        assert_eq!(error.span(), Span::new(start, end), "source {src:?}");
        assert_eq!(error.message(), message, "source {src:?}");
    }
}

#[test]
fn number_and_character_errors_span_the_token() {
    let cases: [(&str, usize, usize, &str); 8] = [
        (
            "x^",
            2,
            2,
            "power exponent must be an integer literal, found end of input",
        ),
        (
            "x^2147483648",
            2,
            12,
            "power exponent `2147483648` does not fit in i32",
        ),
        (
            "x^2^-1",
            2,
            6,
            "power inside an exponent must have a non-negative exponent",
        ),
        ("1e+", 0, 3, "invalid number: missing digits in exponent"),
        ("1.", 0, 2, "invalid number: expected digits after `.`"),
        ("1e999", 0, 5, "number `1e999` is out of range for f64"),
        ("$", 0, 1, "unexpected character `$`"),
        ("x @ y", 2, 3, "unexpected character `@`"),
    ];
    for (src, start, end, message) in cases {
        let error = parse_err(&mut Arena::new(), src);
        assert_eq!(error.span(), Span::new(start, end), "source {src:?}");
        assert_eq!(error.message(), message, "source {src:?}");
    }
}

#[test]
fn implicit_multiplication_is_rejected_with_a_hint() {
    let cases: [(&str, usize, usize, &str); 6] = [
        ("2x", 1, 2, "`x`"),
        ("sin(x)cos(y)", 6, 9, "`cos`"),
        ("(x+1)(x-1)", 5, 6, "`(`"),
        ("x y", 2, 3, "`y`"),
        ("sin(2x)", 5, 6, "`x`"),
        ("(x y)", 3, 4, "`y`"),
    ];
    for (src, start, end, token) in cases {
        let error = parse_err(&mut Arena::new(), src);
        assert_eq!(error.span(), Span::new(start, end), "source {src:?}");
        assert!(error.message().contains(token), "source {src:?}: {error}");
        assert!(
            error
                .message()
                .contains("implicit multiplication is not supported"),
            "source {src:?}: {error}"
        );
    }
}

#[test]
fn deeply_nested_input_returns_an_error_instead_of_overflowing() {
    let cases = [
        format!("{}x{}", "(".repeat(400), ")".repeat(400)),
        format!("{}x", "-".repeat(400)),
        format!("{}x{}", "sin(".repeat(300), ")".repeat(300)),
    ];
    for src in cases {
        let error = parse_err(&mut Arena::new(), &src);
        assert!(
            error.message().contains("formula is nested too deeply"),
            "unexpected error: {error}"
        );
        assert_eq!(error.line(), 1);
    }
}

#[test]
fn error_messages_match_the_snapshot() {
    let cases: [(&str, &str); 21] = [
        ("empty input", ""),
        ("dangling operator", "x +"),
        ("unexpected close paren", "x + )"),
        ("unclosed call", "sin(x"),
        ("unclosed group", "(x + 1"),
        ("wrong arity unary", "sin()"),
        ("wrong arity binary", "min(x)"),
        ("unknown function", "foo(x)"),
        ("variable called", "x(y)"),
        ("function without parens", "sin + x"),
        ("implicit adjacent call", "sin(x)cos(y)"),
        ("implicit coefficient", "2x"),
        ("implicit groups", "(x+1)(x-1)"),
        ("non-integer exponent", "x^2.5"),
        ("symbolic exponent", "x^y"),
        ("exponent out of range", "x^2147483648"),
        ("malformed exponent literal", "1e+"),
        ("non-finite literal", "1e999"),
        ("unknown character", "x @ y"),
        ("multi-line error", "x +\n  * y"),
        ("unicode error", "x + π"),
    ];
    let blocks: Vec<String> = cases
        .iter()
        .map(|(label, src)| {
            let error = parse_err(&mut Arena::new(), src);
            format!(
                "{label}\n  source: {src:?}\n  error:  {error}\n  span:   {}..{}\n",
                error.span().start(),
                error.span().end()
            )
        })
        .collect();
    let actual = format!("{}\n", blocks.join("\n"));
    let expected = include_str!("snapshots/parse_errors.txt");
    assert_eq!(actual, expected);
}
