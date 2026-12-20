// SPDX-License-Identifier: Apache-2.0

//! Printer fuzz target: seeded printable round trips, arbitrary arena graphs
//! (including negative/non-finite constants, `Sign`, missing/invalid parameter
//! names and cross-arena ids) and forced cases for every [`PrintError`] variant.

use tpms_field::{Arena, Axis, ExprId, ParamId, PrintError, parse, print_expression};

use super::{Rng, Stats};

/// Printer target counters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrinterStats {
    /// Calls that returned printed source.
    pub print_ok: u64,
    /// Calls that returned a typed print error.
    pub print_err: u64,
    /// Printable grammar trees whose printed output reparsed to the same root.
    pub roundtrip_ok: u64,
    /// `PrintError::UnknownExpr` outcomes.
    pub unknown: u64,
    /// `PrintError::NonFiniteConstant` outcomes.
    pub non_finite: u64,
    /// `PrintError::NegativeConstant` outcomes.
    pub negative: u64,
    /// `PrintError::MissingParameter` outcomes.
    pub missing_param: u64,
    /// `PrintError::InvalidParameterName` outcomes.
    pub invalid_param: u64,
    /// `PrintError::DuplicateParameterName` outcomes.
    pub duplicate_param: u64,
    /// `PrintError::UnsupportedNode` outcomes.
    pub unsupported_node: u64,
    /// `PrintError::MalformedGraph` outcomes.
    pub malformed_graph: u64,
}

const VALID_PARAM_NAMES: &[&str] = &[
    "a", "b", "gain", "offset", "p_1", "_x1", "X", "pi", "theta", "u", "z2",
];

const INVALID_PARAM_NAMES: &[&str] = &[
    "", "x", "y", "z", "sin", "cos", "exp", "abs", "min", "max", "1bad", "a b", "a-b", "π", "a.b",
    "A!",
];

const PRINTABLE_EXPONENTS: &[i32] = &[i32::MIN, i32::MAX, 0, 1, 2, 3, 7, 31, -1, -2, -31];

const SPECIAL_BITS: &[u64] = &[
    0x0000_0000_0000_0000,
    0x8000_0000_0000_0000,
    0x3ff0_0000_0000_0000,
    0xbff0_0000_0000_0000,
    0x7ff0_0000_0000_0000,
    0xfff0_0000_0000_0000,
    0x7ff8_0000_0000_0000,
    0x7ff0_0000_0000_0001,
    0x0000_0000_0000_0001,
    0x000f_ffff_ffff_ffff,
    0x7fef_ffff_ffff_ffff,
    0x4340_0000_0000_0000,
];

type ForcedCase = fn(&mut Rng, &mut Stats) -> Result<(), String>;

const FORCED_CASES: [ForcedCase; 10] = [
    forced_subtract,
    forced_sign,
    forced_negative_constant,
    forced_non_finite_constant,
    forced_missing_parameter,
    forced_invalid_parameter_name,
    forced_duplicate_parameter_name,
    forced_malformed_graph,
    forced_unknown_expr,
    forced_edge_tree,
];

/// Runs one printer fuzz iteration.
pub fn step(rng: &mut Rng, stats: &mut Stats, context: &mut String) -> Result<(), String> {
    match rng.below(10) {
        0..=2 => roundtrip_case(rng, stats, context),
        3..=5 => arbitrary_case(rng, stats, context),
        _ => forced_case(rng, stats, context),
    }
}

fn roundtrip_case(rng: &mut Rng, stats: &mut Stats, context: &mut String) -> Result<(), String> {
    let mut arena = Arena::new();
    let mut names = Vec::new();
    let depth = rng.below(6);
    let root = build_printable(rng, &mut arena, &mut names, depth);
    *context = format!(
        "mode=roundtrip root={} nodes={} names={names:?}",
        root.index(),
        arena.len()
    );
    let outcome = record_result(&arena, root, &names, &mut stats.printer)?;
    let printed = match outcome {
        Ok(text) => text,
        Err(error) => {
            return Err(format!(
                "printable tree returned {error} ({error:?}); names={names:?}"
            ));
        }
    };
    let before = arena.len();
    let parsed = parse(&mut arena, &printed).map_err(|error| {
        format!("printed tree failed to parse: {error}; printed={printed:?}; names={names:?}")
    })?;
    if parsed.root() != root {
        return Err(format!(
            "reparsed root {} differs from {}; printed={printed:?}",
            parsed.root().index(),
            root.index()
        ));
    }
    if parsed.parameters() != names.as_slice() {
        return Err(format!(
            "reparsed parameters {:?} differ from {names:?}; printed={printed:?}",
            parsed.parameters()
        ));
    }
    if arena.len() != before {
        return Err(format!(
            "reparsing added {} nodes; printed={printed:?}",
            arena.len() - before
        ));
    }
    let printed_again = print_expression(&arena, parsed.root(), parsed.parameters())
        .map_err(|error| format!("second print failed: {error}"))?;
    if printed_again != printed {
        return Err(format!(
            "printer is not idempotent: {printed:?} then {printed_again:?}"
        ));
    }
    stats.printer.roundtrip_ok += 1;
    Ok(())
}

fn arbitrary_case(rng: &mut Rng, stats: &mut Stats, context: &mut String) -> Result<(), String> {
    let (arena, root) = build_arbitrary(rng);
    let names = random_param_table(rng);
    *context = format!(
        "mode=arbitrary root={} nodes={} names={names:?}",
        root.index(),
        arena.len()
    );
    let outcome = record_result(&arena, root, &names, &mut stats.printer)?;
    if let Ok(printed) = outcome {
        verify_printed_parses(&printed, &names)?;
    }
    Ok(())
}

fn forced_case(rng: &mut Rng, stats: &mut Stats, context: &mut String) -> Result<(), String> {
    let case = rng.below(FORCED_CASES.len());
    *context = format!("mode=forced case={case}");
    FORCED_CASES[case](rng, stats)
}

fn forced_subtract(_rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let ny = arena.neg(y);
    let root = arena.add(x, ny);
    let outcome = record_result(&arena, root, &[], &mut stats.printer)?;
    let printed = outcome.map_err(|error| format!("simple subtraction failed: {error}"))?;
    verify_printed_parses(&printed, &[])
}

fn forced_sign(_rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.sign(x);
    expect_variant(
        record_result(&arena, root, &[], &mut stats.printer)?,
        |error| matches!(error, PrintError::UnsupportedNode(_)),
        "Sign",
    )
}

fn forced_negative_constant(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let value = match rng.below(4) {
        0 => -0.0,
        1 => -1.5,
        2 => -f64::MAX,
        _ => -f64::MIN_POSITIVE,
    };
    let root = arena.constant(value);
    expect_variant(
        record_result(&arena, root, &[], &mut stats.printer)?,
        |error| matches!(error, PrintError::NegativeConstant(_)),
        "negative constant",
    )
}

fn forced_non_finite_constant(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let value = match rng.below(4) {
        0 => f64::NAN,
        1 => f64::INFINITY,
        2 => f64::NEG_INFINITY,
        _ => f64::from_bits(0x7ff8_0000_0000_0042),
    };
    let root = arena.constant(value);
    expect_variant(
        record_result(&arena, root, &[], &mut stats.printer)?,
        |error| matches!(error, PrintError::NonFiniteConstant(_)),
        "non-finite constant",
    )
}

fn forced_missing_parameter(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let id = u32::try_from(1 + rng.below(8)).unwrap_or(1);
    let root = arena.param(ParamId::new(id));
    let names = vec![String::from("a")];
    expect_variant(
        record_result(&arena, root, &names, &mut stats.printer)?,
        |error| matches!(error, PrintError::MissingParameter(_)),
        "missing parameter",
    )
}

fn forced_invalid_parameter_name(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let root = arena.param(ParamId::new(0));
    let names = vec![(*rng.pick(INVALID_PARAM_NAMES)).to_owned()];
    expect_variant(
        record_result(&arena, root, &names, &mut stats.printer)?,
        |error| matches!(error, PrintError::InvalidParameterName(_)),
        "invalid parameter name",
    )
}

fn forced_duplicate_parameter_name(_rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let first = arena.param(ParamId::new(0));
    let second = arena.param(ParamId::new(1));
    let root = arena.add(first, second);
    let names = vec![String::from("a"), String::from("a")];
    expect_variant(
        record_result(&arena, root, &names, &mut stats.printer)?,
        |error| matches!(error, PrintError::DuplicateParameterName(_)),
        "duplicate parameter name",
    )
}

fn forced_malformed_graph(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let index = 1 + rng.below(8);
    let (_other, foreign) = arena_with_count(index + 1);
    debug_assert_eq!(foreign.index(), index);
    let (mut current, _) = arena_with_count(index);
    let x = current.var(Axis::X);
    let root = current.add(foreign, x);
    let names: Vec<String> = (0..index).map(|slot| format!("p{slot}")).collect();
    expect_variant(
        record_result(&current, root, &names, &mut stats.printer)?,
        |error| matches!(error, PrintError::MalformedGraph(_)),
        "self-referential alias",
    )
}

fn forced_unknown_expr(rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let current_len = 1 + rng.below(4);
    let (current, _) = arena_with_count(current_len);
    let foreign_len = current_len + 1 + rng.below(16);
    let (_other, foreign) = arena_with_count(foreign_len);
    debug_assert!(foreign.index() >= current.len());
    let names: Vec<String> = (0..current_len).map(|slot| format!("p{slot}")).collect();
    expect_variant(
        record_result(&current, foreign, &names, &mut stats.printer)?,
        |error| matches!(error, PrintError::UnknownExpr(_)),
        "foreign root",
    )
}

fn forced_edge_tree(_rng: &mut Rng, stats: &mut Stats) -> Result<(), String> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let subnormal = arena.constant(f64::from_bits(1));
    let power = arena.powi(x, i32::MIN);
    let root = arena.add(power, subnormal);
    let outcome = record_result(&arena, root, &[], &mut stats.printer)?;
    let printed = outcome.map_err(|error| format!("edge tree failed: {error}"))?;
    verify_printed_parses(&printed, &[])
}

fn expect_variant(
    outcome: Result<String, PrintError>,
    predicate: impl FnOnce(&PrintError) -> bool,
    label: &str,
) -> Result<(), String> {
    match outcome {
        Err(error) if predicate(&error) => Ok(()),
        Err(error) => Err(format!(
            "forced {label} case returned unexpected error {error:?}"
        )),
        Ok(text) => Err(format!(
            "forced {label} case printed {text:?} instead of an error"
        )),
    }
}

fn record_result(
    arena: &Arena,
    root: ExprId,
    names: &[String],
    stats: &mut PrinterStats,
) -> Result<Result<String, PrintError>, String> {
    match print_expression(arena, root, names) {
        Ok(text) => {
            if text.is_empty() {
                return Err(format!(
                    "printer returned empty text for root {}",
                    root.index()
                ));
            }
            stats.print_ok += 1;
            Ok(Ok(text))
        }
        Err(error) => {
            if error.to_string().is_empty() {
                return Err(format!("print error Display is empty: {error:?}"));
            }
            let _: &dyn std::error::Error = &error;
            match &error {
                PrintError::UnknownExpr(_) => stats.unknown += 1,
                PrintError::NonFiniteConstant(_) => stats.non_finite += 1,
                PrintError::NegativeConstant(_) => stats.negative += 1,
                PrintError::MissingParameter(_) => stats.missing_param += 1,
                PrintError::InvalidParameterName(_) => stats.invalid_param += 1,
                PrintError::DuplicateParameterName(_) => stats.duplicate_param += 1,
                PrintError::UnsupportedNode(_) => stats.unsupported_node += 1,
                PrintError::MalformedGraph(_) => stats.malformed_graph += 1,
            }
            stats.print_err += 1;
            Ok(Err(error))
        }
    }
}

fn verify_printed_parses(printed: &str, names: &[String]) -> Result<(), String> {
    let mut fresh = Arena::new();
    match parse(&mut fresh, printed) {
        Ok(parsed) => {
            if fresh.node(parsed.root()).is_none() {
                return Err(format!(
                    "parsed root {} missing from fresh arena",
                    parsed.root().index()
                ));
            }
            Ok(())
        }
        Err(error) => Err(format!(
            "printer Ok output failed to parse: {error}; printed={:?}; names={names:?}",
            super::preview(printed, 400)
        )),
    }
}

fn build_printable(
    rng: &mut Rng,
    arena: &mut Arena,
    names: &mut Vec<String>,
    depth: usize,
) -> ExprId {
    if depth == 0 || rng.chance(70) {
        return printable_leaf(rng, arena, names);
    }
    match rng.below(12) {
        0 => {
            let lhs = build_printable(rng, arena, names, depth - 1);
            let rhs = build_printable(rng, arena, names, depth - 1);
            arena.add(lhs, rhs)
        }
        1 => {
            let lhs = build_printable(rng, arena, names, depth - 1);
            let rhs = build_printable(rng, arena, names, depth - 1);
            arena.mul(lhs, rhs)
        }
        2 => {
            let inner = build_printable(rng, arena, names, depth - 1);
            arena.neg(inner)
        }
        3 => {
            let lhs = build_printable(rng, arena, names, depth - 1);
            let rhs = build_printable(rng, arena, names, depth - 1);
            let negated = arena.neg(rhs);
            arena.add(lhs, negated)
        }
        4 => {
            let base = build_printable(rng, arena, names, depth - 1);
            arena.powi(base, *rng.pick(PRINTABLE_EXPONENTS))
        }
        5 => {
            let arg = build_printable(rng, arena, names, depth - 1);
            arena.sin(arg)
        }
        6 => {
            let arg = build_printable(rng, arena, names, depth - 1);
            arena.cos(arg)
        }
        7 => {
            let arg = build_printable(rng, arena, names, depth - 1);
            arena.exp(arg)
        }
        8 => {
            let arg = build_printable(rng, arena, names, depth - 1);
            arena.abs(arg)
        }
        9 => {
            let lhs = build_printable(rng, arena, names, depth - 1);
            let rhs = build_printable(rng, arena, names, depth - 1);
            arena.min(lhs, rhs)
        }
        10 => {
            let lhs = build_printable(rng, arena, names, depth - 1);
            let rhs = build_printable(rng, arena, names, depth - 1);
            arena.max(lhs, rhs)
        }
        _ => {
            let rhs = build_printable(rng, arena, names, depth - 1);
            let lhs = build_printable(rng, arena, names, depth - 1);
            let negated = arena.neg(rhs);
            arena.add(negated, lhs)
        }
    }
}

fn printable_leaf(rng: &mut Rng, arena: &mut Arena, names: &mut Vec<String>) -> ExprId {
    match rng.below(7) {
        0 => arena.constant(printable_constant(rng)),
        1 | 2 => {
            let axis = *rng.pick(&[Axis::X, Axis::Y, Axis::Z]);
            arena.var(axis)
        }
        3..=5 => {
            let name = *rng.pick(VALID_PARAM_NAMES);
            let slot = if let Some(index) = names.iter().position(|entry| entry == name) {
                index
            } else {
                names.push(name.to_owned());
                names.len() - 1
            };
            let id = u32::try_from(slot).unwrap_or(0);
            arena.param(ParamId::new(id))
        }
        _ => {
            let x = arena.var(Axis::X);
            let y = arena.var(Axis::Y);
            arena.add(x, y)
        }
    }
}

fn printable_constant(rng: &mut Rng) -> f64 {
    match rng.below(16) {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 0.5,
        4 => 3.5,
        5 => 1e-7,
        6 => 1e15,
        7 => 1e16,
        8 => 1e20,
        9 => f64::MAX,
        10 => f64::from_bits(1),
        11 => f64::MIN_POSITIVE,
        12 => 123_456.789,
        13 => 9_007_199_254_740_992.0,
        14 => f64::EPSILON,
        _ => 42.0,
    }
}

fn build_arbitrary(rng: &mut Rng) -> (Arena, ExprId) {
    let mut arena = Arena::new();
    let mut ids: Vec<ExprId> = Vec::new();
    let x = arena.var(Axis::X);
    ids.push(x);
    let extra_seeds = rng.below(5);
    for _ in 0..extra_seeds {
        let id = match rng.below(4) {
            0 | 1 => arena.constant(random_constant(rng)),
            2 => arena.var(*rng.pick(&[Axis::X, Axis::Y, Axis::Z])),
            _ => {
                let slot = u32::try_from(rng.below(5)).unwrap_or(0);
                arena.param(ParamId::new(slot))
            }
        };
        ids.push(id);
    }
    if rng.chance(96) {
        let arg = *rng.pick(&ids);
        ids.push(arena.sign(arg));
    }
    let operations = 1 + rng.below(16);
    for _ in 0..operations {
        let id = match rng.below(14) {
            0 => arena.constant(random_constant(rng)),
            1 => arena.var(*rng.pick(&[Axis::X, Axis::Y, Axis::Z])),
            2 => {
                let slot = u32::try_from(rng.below(6)).unwrap_or(0);
                arena.param(ParamId::new(slot))
            }
            3 => {
                let lhs = *rng.pick(&ids);
                let rhs = *rng.pick(&ids);
                arena.add(lhs, rhs)
            }
            4 => {
                let lhs = *rng.pick(&ids);
                let rhs = *rng.pick(&ids);
                arena.mul(lhs, rhs)
            }
            5 => {
                let inner = *rng.pick(&ids);
                arena.neg(inner)
            }
            6 => {
                let base = *rng.pick(&ids);
                let exponent = match rng.below(6) {
                    0 => i32::MIN,
                    1 => i32::MAX,
                    2 => -1,
                    3 => 0,
                    4 => rng.range_i32(-64, 64),
                    _ => 2,
                };
                arena.powi(base, exponent)
            }
            7 => {
                let arg = *rng.pick(&ids);
                arena.sin(arg)
            }
            8 => {
                let arg = *rng.pick(&ids);
                arena.cos(arg)
            }
            9 => {
                let arg = *rng.pick(&ids);
                arena.exp(arg)
            }
            10 => {
                let arg = *rng.pick(&ids);
                arena.abs(arg)
            }
            11 => {
                let arg = *rng.pick(&ids);
                arena.sign(arg)
            }
            12 => {
                let lhs = *rng.pick(&ids);
                let rhs = *rng.pick(&ids);
                arena.min(lhs, rhs)
            }
            _ => {
                let lhs = *rng.pick(&ids);
                let rhs = *rng.pick(&ids);
                arena.max(lhs, rhs)
            }
        };
        ids.push(id);
    }
    let root = *rng.pick(&ids);
    (arena, root)
}

fn random_constant(rng: &mut Rng) -> f64 {
    if rng.chance(192) {
        f64::from_bits(*rng.pick(SPECIAL_BITS))
    } else {
        f64::from_bits(rng.next_u64())
    }
}

fn random_param_table(rng: &mut Rng) -> Vec<String> {
    let len = rng.below(5);
    (0..len)
        .map(|_| {
            let name = if rng.chance(160) {
                *rng.pick(VALID_PARAM_NAMES)
            } else {
                *rng.pick(INVALID_PARAM_NAMES)
            };
            name.to_owned()
        })
        .collect()
}

/// Builds an arena with `count` distinct nodes and returns the arena plus its
/// last node id (index `count - 1`). `count` must be at least 1.
fn arena_with_count(count: usize) -> (Arena, ExprId) {
    let mut arena = Arena::new();
    let mut last = arena.var(Axis::X);
    for slot in 1..count {
        let value = f64::from(u32::try_from(slot).unwrap_or(0));
        last = arena.constant(value);
    }
    (arena, last)
}
