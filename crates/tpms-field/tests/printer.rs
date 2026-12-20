// SPDX-License-Identifier: Apache-2.0

//! P1-04: expression printer and parser round-trip tests.

use tpms_field::{
    Arena, Axis, ExprId, ParamId, ParseError, ParsedExpression, Preset, PrintError, parse,
    print_expression,
};

fn parse_ok(arena: &mut Arena, src: &str) -> ParsedExpression {
    match parse(arena, src) {
        Ok(parsed) => parsed,
        Err(error) => panic!("expected `{src}` to parse, got: {error}"),
    }
}

fn print_ok(arena: &Arena, root: ExprId, parameters: &[String]) -> String {
    match print_expression(arena, root, parameters) {
        Ok(source) => source,
        Err(error) => panic!("printing failed: {error}"),
    }
}

#[test]
fn preset_formulas_parse_to_the_built_roots_and_print_back() {
    for preset in Preset::ALL {
        let mut arena = Arena::new();
        let built = preset.build(&mut arena);
        let parsed = parse_ok(&mut arena, preset.formula());
        assert_eq!(
            parsed.root(),
            built,
            "{} formula and builder differ",
            preset.name()
        );
        assert_eq!(parsed.parameters(), &[] as &[String]);

        let printed = print_ok(&arena, built, &[]);
        assert_eq!(printed, preset.formula());
        let length = arena.len();
        let reparsed = parse_ok(&mut arena, &printed);
        assert_eq!(reparsed.root(), built);
        assert_eq!(arena.len(), length, "reparsing must add no nodes");
    }
}

#[test]
fn printer_round_trips_precedence_association_parameters_and_calls() {
    let cases = [
        "x + y * z",
        "(x + y) * z",
        "x - y - z",
        "x - (y - z)",
        "x + (y + z)",
        "(x + y) + z",
        "-x^2",
        "(-x)^2",
        "x^-2",
        "x^(-2)^31",
        "2^3^2",
        "sin(x + y) * cos(z) + exp(abs(-x))",
        "min(x, max(y, z)) + abs(y - z)",
        "gain * sin(x) + bias",
        "gain * gain + offset",
        "(x + y) * (z + gain)",
        "3.5 * x + .25",
        "X * pi + _p1",
        "x * (y * z)",
        "(x * y) * z",
    ];
    for src in cases {
        let mut arena = Arena::new();
        let parsed = parse_ok(&mut arena, src);
        let printed = print_ok(&arena, parsed.root(), parsed.parameters());
        let length = arena.len();
        let reparsed = parse_ok(&mut arena, &printed);
        assert_eq!(
            reparsed.root(),
            parsed.root(),
            "source {src:?} printed {printed:?}"
        );
        assert_eq!(
            reparsed.parameters(),
            parsed.parameters(),
            "source {src:?} printed {printed:?}"
        );
        assert_eq!(
            arena.len(),
            length,
            "source {src:?} printed {printed:?} added nodes"
        );
    }
}

#[test]
fn printer_output_is_minimally_parenthesized() {
    let cases = [
        ("x + (y + z)", "x + (y + z)"),
        ("x + y + z", "x + y + z"),
        ("x - y - z", "x - y - z"),
        ("x - (y - z)", "x - (y - z)"),
        ("x * (y * z)", "x * (y * z)"),
        ("x * y * z", "x * y * z"),
        ("(x + y) * z", "(x + y) * z"),
        ("-(x + y)", "-(x + y)"),
        ("--x", "--x"),
        ("x^(-2)^31", "x^(-2)^31"),
    ];
    for (input, expected) in cases {
        let mut arena = Arena::new();
        let parsed = parse_ok(&mut arena, input);
        let printed = print_ok(&arena, parsed.root(), parsed.parameters());
        assert_eq!(printed, expected, "input {input:?}");
    }
}

#[test]
fn printer_returns_typed_errors_instead_of_panicking() {
    let mut source = Arena::new();
    let x = source.var(Axis::X);
    let target = Arena::new();
    let missing_root = print_expression(&target, x, &[]);
    assert_eq!(missing_root, Err(PrintError::UnknownExpr(x)));

    let mut arena = Arena::new();
    let infinity = arena.constant(f64::INFINITY);
    assert_eq!(
        print_expression(&arena, infinity, &[]),
        Err(PrintError::NonFiniteConstant(infinity))
    );
    let nan = arena.constant(f64::NAN);
    assert_eq!(
        print_expression(&arena, nan, &[]),
        Err(PrintError::NonFiniteConstant(nan))
    );
    let negative = arena.constant(-1.0);
    assert_eq!(
        print_expression(&arena, negative, &[]),
        Err(PrintError::NegativeConstant(negative))
    );
    let negative_zero = arena.constant(-0.0);
    assert_eq!(
        print_expression(&arena, negative_zero, &[]),
        Err(PrintError::NegativeConstant(negative_zero))
    );

    let param = arena.param(ParamId::new(1));
    assert_eq!(
        print_expression(&arena, param, &["gain".to_owned()]),
        Err(PrintError::MissingParameter(ParamId::new(1)))
    );

    let first_param = arena.param(ParamId::new(0));
    for invalid in ["", "1bad", "with space", "x", "sin"] {
        assert_eq!(
            print_expression(&arena, first_param, &[invalid.to_owned()]),
            Err(PrintError::InvalidParameterName(ParamId::new(0))),
            "name {invalid:?}"
        );
    }
    assert_eq!(
        print_expression(&arena, param, &["gain".to_owned(), "gain".to_owned()]),
        Err(PrintError::DuplicateParameterName(ParamId::new(1)))
    );

    let sign = arena.sign(x);
    assert_eq!(
        print_expression(&arena, sign, &[]),
        Err(PrintError::UnsupportedNode(sign))
    );

    let mut foreign = Arena::new();
    let _ = foreign.constant(0.0);
    let _ = foreign.constant(1.0);
    let _ = foreign.constant(2.0);
    let _ = foreign.constant(3.0);
    let foreign_node = foreign.constant(4.0);
    let mut broken = Arena::new();
    let broken_x = broken.var(Axis::X);
    let broken_root = broken.add(broken_x, foreign_node);
    assert_eq!(
        print_expression(&broken, broken_root, &[]),
        Err(PrintError::UnknownExpr(foreign_node))
    );

    let mut next_id_source = Arena::new();
    let _ = next_id_source.constant(0.0);
    let next_id = next_id_source.constant(1.0);
    let mut aliased = Arena::new();
    let aliased_x = aliased.var(Axis::X);
    let cyclic_root = aliased.add(aliased_x, next_id);
    assert_eq!(
        print_expression(&aliased, cyclic_root, &[]),
        Err(PrintError::MalformedGraph(cyclic_root))
    );

    for error in [
        PrintError::UnknownExpr(x),
        PrintError::NonFiniteConstant(infinity),
        PrintError::NegativeConstant(negative),
        PrintError::MissingParameter(ParamId::new(1)),
        PrintError::InvalidParameterName(ParamId::new(0)),
        PrintError::DuplicateParameterName(ParamId::new(1)),
        PrintError::UnsupportedNode(sign),
        PrintError::MalformedGraph(cyclic_root),
    ] {
        assert_ne!(error.to_string(), "");
        let _: &dyn std::error::Error = &error;
    }
}

#[test]
fn printer_round_trips_constants_bit_for_bit() {
    let values = [
        0.0,
        1.0,
        2.0,
        3.5,
        0.1,
        1e-7,
        1e-300,
        1e15,
        1e16,
        1e20,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ];
    for value in values {
        let mut arena = Arena::new();
        let root = arena.constant(value);
        let printed = print_ok(&arena, root, &[]);
        let length = arena.len();
        let reparsed = parse_ok(&mut arena, &printed);
        assert_eq!(
            reparsed.root(),
            root,
            "value {value:?} printed as {printed:?}"
        );
        assert_eq!(arena.len(), length, "value {value:?} added nodes");
    }
}

#[test]
fn printer_can_print_every_supported_operator_and_function() {
    let src = "sin(x) + cos(y) + exp(z) + abs(x) + min(x, y) + max(y, z) + x^3";
    let mut arena = Arena::new();
    let parsed = parse_ok(&mut arena, src);
    let printed = print_ok(&arena, parsed.root(), parsed.parameters());
    let reparsed = parse_ok(&mut arena, &printed);
    assert_eq!(reparsed.root(), parsed.root());
}

#[test]
fn parser_rejects_sign_because_it_has_no_grammar_spelling() {
    let mut arena = Arena::new();
    let error: ParseError = match parse(&mut arena, "sign(x)") {
        Ok(_) => panic!("sign is not in the parser grammar"),
        Err(error) => error,
    };
    assert!(error.message().contains("unknown function `sign`"));
}
