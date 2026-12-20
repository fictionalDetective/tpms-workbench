// SPDX-License-Identifier: Apache-2.0

//! Parser fuzz target: seeded generation and mutation of formula source plus
//! invariant checks on parsed trees, spans and printed round trips.

use std::fmt::Write as _;

use tpms_field::{Arena, Preset, parse, print_expression};

use super::{MAX_INPUT_LEN, Rng, Stats};

/// Parser target counters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParserStats {
    /// Inputs parsed successfully.
    pub parse_ok: u64,
    /// Inputs rejected with a typed parse error.
    pub parse_err: u64,
    /// Parsed inputs whose printed form reparsed to the same root and table.
    pub roundtrip_ok: u64,
}

const INTERESTING: &[char] = &[
    'x', 'y', 'z', 'a', 'b', 'X', 'p', 'i', '0', '1', '2', '9', '.', '+', '-', '*', '/', '^', '(',
    ')', ',', ' ', '\t', '\n', '\r', 'e', 'E', '_', ';', '!', '=', '%', '[', ']', '{', '}', '\\',
    '"', '\'',
];

const UNICODE: &[char] = &[
    'π', 'é', '中', '文', '🙂', '\0', '\u{7f}', '\u{2028}', 'ß', 'Ω', '\u{feff}', '\u{0301}',
];

const TOKENS: &[&str] = &[
    "sin(",
    "cos(",
    "exp(",
    "abs(",
    "min(",
    "max(",
    ",",
    ")",
    "(",
    " ^ ",
    "^-",
    "^(-2)^31",
    "2147483648",
    "-2147483648",
    "999999999999999999999999",
    "1e309",
    "1e-400",
    "--",
    "**",
    "//",
    " + ",
    " - ",
    " * ",
    " / ",
    "x",
    "y",
    "z",
    "gain",
    "offset",
    "_p1",
    "pi",
    "1.5",
    ".5",
    "1e20",
    "\n",
    "\t",
    " ",
    "sign(x)",
    "sin",
    "x(2)",
    "x y",
    "x2",
];

const NUMBER_LITERALS: &[&str] = &[
    "0",
    "1",
    "2",
    "3.5",
    ".25",
    "42",
    "1e-7",
    "1e15",
    "1e20",
    "1e-300",
    "9007199254740992",
];

const PARAM_NAMES: &[&str] = &["a", "b", "gain", "offset", "p_1", "_x1", "X", "pi", "theta"];

const EXPONENTS: &[&str] = &[
    "0",
    "1",
    "2",
    "3",
    "-1",
    "-2",
    "7",
    "31",
    "-2147483647",
    "(-2)^31",
];

const CORPUS: &[&str] = &[
    "x + y * z",
    "(x + y) * z",
    "x - y - z",
    "x - (y - z)",
    "x + (y + z)",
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
    "x / y / z",
    "x * (y * z)",
    "(x * y) * z",
    "x^(-2147483647) * 1e-300",
    "",
];

/// Runs one parser fuzz iteration.
pub fn step(rng: &mut Rng, stats: &mut Stats, context: &mut String) -> Result<(), String> {
    let source = generate_input(rng);
    *context = format!("source={source:?}");
    let mut arena = Arena::new();
    match parse(&mut arena, &source) {
        Ok(parsed) => {
            stats.parser.parse_ok += 1;
            check_parsed(&mut arena, &parsed, &source)?;
            stats.parser.roundtrip_ok += 1;
        }
        Err(error) => {
            stats.parser.parse_err += 1;
            check_parse_error(&error, &source)?;
        }
    }
    Ok(())
}

fn check_parsed(
    arena: &mut Arena,
    parsed: &tpms_field::ParsedExpression,
    source: &str,
) -> Result<(), String> {
    if arena.node(parsed.root()).is_none() {
        return Err(format!(
            "root {} is outside the arena (source {source:?})",
            parsed.root().index()
        ));
    }
    for (index, name) in parsed.parameters().iter().enumerate() {
        let mut chars = name.chars();
        let valid_start =
            matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_');
        let valid_rest = chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
        if !valid_start || !valid_rest {
            return Err(format!("invalid parameter name {name:?} at {index}"));
        }
        if parsed.parameters()[..index].contains(name) {
            return Err(format!("duplicate parameter name {name:?} at {index}"));
        }
    }

    let printed = print_expression(arena, parsed.root(), parsed.parameters())
        .map_err(|error| format!("printed failed for parsed tree: {error}"))?;
    let before = arena.len();
    match parse(arena, &printed) {
        Ok(reparsed) => {
            if reparsed.root() != parsed.root() {
                return Err(format!(
                    "printed tree reparsed to root {} instead of {} (printed {printed:?})",
                    reparsed.root().index(),
                    parsed.root().index()
                ));
            }
            if reparsed.parameters() != parsed.parameters() {
                return Err(format!(
                    "printed tree reparsed to parameters {:?} instead of {:?}",
                    reparsed.parameters(),
                    parsed.parameters()
                ));
            }
            if arena.len() != before {
                return Err(format!(
                    "reparsing printed tree added {} nodes",
                    arena.len() - before
                ));
            }
            let printed_again = print_expression(arena, reparsed.root(), reparsed.parameters())
                .map_err(|error| format!("second print failed: {error}"))?;
            if printed_again != printed {
                return Err(format!(
                    "printer is not idempotent: {printed:?} then {printed_again:?}"
                ));
            }
        }
        Err(error) => {
            return Err(format!(
                "printed tree failed to parse: {error}; printed={:?}",
                super::preview(&printed, 400)
            ));
        }
    }
    Ok(())
}

fn check_parse_error(error: &tpms_field::ParseError, source: &str) -> Result<(), String> {
    let span = error.span();
    if span.start() > span.end() || span.end() > source.len() {
        return Err(format!(
            "span {}..{} is outside source length {}",
            span.start(),
            span.end(),
            source.len()
        ));
    }
    if !source.is_char_boundary(span.start()) || !source.is_char_boundary(span.end()) {
        return Err(format!(
            "span {}..{} splits a UTF-8 character",
            span.start(),
            span.end()
        ));
    }
    let (line, column) = line_column(source, span.start());
    if error.line() != line || error.column() != column {
        return Err(format!(
            "line/column {}:{} disagrees with independent {line}:{column} at byte {}",
            error.line(),
            error.column(),
            span.start()
        ));
    }
    if error.message().is_empty() {
        return Err(String::from("parse error has an empty message"));
    }
    let expected = format!(
        "line {}, column {}: {}",
        error.line(),
        error.column(),
        error.message()
    );
    if error.to_string() != expected {
        return Err(format!("Display {error:?} disagrees with {expected:?}"));
    }
    Ok(())
}

fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 1_usize;
    let mut column = 1_usize;
    for (index, ch) in source.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

fn generate_input(rng: &mut Rng) -> String {
    let mut text = match rng.below(12) {
        0..=2 => {
            let mut out = String::new();
            let depth = 1 + rng.below(6);
            grammar_expr(rng, depth, &mut out);
            out
        }
        3..=6 => {
            let base = pick_corpus(rng);
            mutate(rng, base)
        }
        7..=8 => {
            let count = rng.below(96);
            random_chars(rng, count)
        }
        9 => {
            let count = rng.below(40);
            tokens_sequence(rng, count)
        }
        10 => {
            let count = rng.below(96);
            random_ascii(rng, count)
        }
        11 => {
            let count = rng.below(48);
            random_unicode(rng, count)
        }
        _ => {
            let count = rng.below(64);
            random_ascii(rng, count)
        }
    };
    if text.len() > MAX_INPUT_LEN {
        let mut end = MAX_INPUT_LEN;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

fn pick_corpus(rng: &mut Rng) -> &'static str {
    let preset_index = rng.below(CORPUS.len() + Preset::ALL.len());
    if preset_index < CORPUS.len() {
        CORPUS[preset_index]
    } else {
        Preset::ALL[preset_index - CORPUS.len()].formula()
    }
}

fn grammar_expr(rng: &mut Rng, depth: usize, out: &mut String) {
    if depth == 0 || rng.chance(60) {
        grammar_leaf(rng, out);
        return;
    }
    match rng.below(12) {
        0..=2 => {
            grammar_expr(rng, depth - 1, out);
            out.push_str(if rng.chance(128) { " + " } else { " - " });
            grammar_expr(rng, depth - 1, out);
        }
        3..=4 => {
            grammar_expr(rng, depth - 1, out);
            out.push_str(if rng.chance(160) { " * " } else { " / " });
            grammar_expr(rng, depth - 1, out);
        }
        5 => {
            out.push('-');
            grammar_expr(rng, depth - 1, out);
        }
        6 => {
            if rng.chance(128) {
                out.push('(');
                grammar_expr(rng, depth - 1, out);
                out.push(')');
            } else {
                grammar_expr(rng, depth - 1, out);
            }
            out.push('^');
            out.push_str(rng.pick(EXPONENTS));
        }
        7 | 8 => {
            let name = *rng.pick(&["sin", "cos", "exp", "abs"]);
            let _ = write!(out, "{name}(");
            grammar_expr(rng, depth - 1, out);
            out.push(')');
        }
        9 => {
            let name = *rng.pick(&["min", "max"]);
            let _ = write!(out, "{name}(");
            grammar_expr(rng, depth - 1, out);
            out.push_str(", ");
            grammar_expr(rng, depth - 1, out);
            out.push(')');
        }
        _ => {
            out.push('(');
            grammar_expr(rng, depth - 1, out);
            out.push(')');
        }
    }
}

fn grammar_leaf(rng: &mut Rng, out: &mut String) {
    match rng.below(6) {
        0 | 1 => out.push_str(rng.pick(&["x", "y", "z"])),
        2 => out.push_str(rng.pick(PARAM_NAMES)),
        3 => out.push_str(rng.pick(NUMBER_LITERALS)),
        4 => {
            out.push('(');
            out.push_str(rng.pick(&["x", "y", "z"]));
            out.push(')');
        }
        _ => out.push('0'),
    }
}

fn mutate(rng: &mut Rng, source: &str) -> String {
    let mut text = source.to_owned();
    let rounds = 1 + rng.below(4);
    for _ in 0..rounds {
        if text.len() >= MAX_INPUT_LEN {
            break;
        }
        apply_mutation(rng, &mut text);
    }
    text
}

fn apply_mutation(rng: &mut Rng, text: &mut String) {
    let boundaries = char_boundaries(text);
    match rng.below(12) {
        0 => {
            let pos = *rng.pick(&boundaries);
            text.insert(pos, random_char(rng));
        }
        1 => delete_random_range(rng, text, &boundaries),
        2 => replace_random_char(rng, text, &boundaries),
        3 => {
            let pos = *rng.pick(&boundaries);
            text.insert_str(pos, rng.pick(TOKENS));
        }
        4 => duplicate_random_range(rng, text, &boundaries),
        5 => {
            let base = rng.pick(CORPUS);
            let pos = *rng.pick(&boundaries);
            text.insert_str(pos, base);
        }
        6 => wrap_nesting(rng, text),
        7 => insert_whitespace(rng, text, &boundaries),
        8 => flip_random_case(rng, text),
        9 => truncate_tail(rng, text),
        10 => {
            let pos = *rng.pick(&boundaries);
            text.insert(pos, *rng.pick(UNICODE));
        }
        _ => insert_capped_token(rng, text, &boundaries),
    }
}

fn random_range(rng: &mut Rng, boundaries: &[usize]) -> Option<(usize, usize)> {
    if boundaries.len() <= 1 {
        return None;
    }
    let first = rng.below(boundaries.len() - 1);
    let second = first + 1 + rng.below(boundaries.len() - 1 - first);
    Some((boundaries[first], boundaries[second]))
}

fn delete_random_range(rng: &mut Rng, text: &mut String, boundaries: &[usize]) {
    if let Some((start, end)) = random_range(rng, boundaries) {
        text.replace_range(start..end, "");
    } else {
        text.push(random_char(rng));
    }
}

fn replace_random_char(rng: &mut Rng, text: &mut String, boundaries: &[usize]) {
    if boundaries.len() > 1 {
        let index = rng.below(boundaries.len() - 1);
        let start = boundaries[index];
        let end = boundaries[index + 1];
        let replacement = random_char(rng);
        text.replace_range(start..end, &replacement.to_string());
    } else {
        text.push(random_char(rng));
    }
}

fn duplicate_random_range(rng: &mut Rng, text: &mut String, boundaries: &[usize]) {
    if let Some((start, end)) = random_range(rng, boundaries) {
        let slice = text[start..end].to_owned();
        let pos = *rng.pick(boundaries);
        text.insert_str(pos, &slice);
    }
}

fn wrap_nesting(rng: &mut Rng, text: &mut String) {
    let depth = 1 + rng.below(300);
    let extra = depth * 2;
    if text.len() + extra <= MAX_INPUT_LEN {
        let open = "(".repeat(depth);
        let close = ")".repeat(depth);
        *text = format!("{open}{text}{close}");
    }
}

fn insert_whitespace(rng: &mut Rng, text: &mut String, boundaries: &[usize]) {
    if rng.chance(128) {
        let pos = *rng.pick(boundaries);
        text.insert(pos, '\n');
    } else {
        text.insert_str(0, "  ");
    }
}

fn flip_random_case(rng: &mut Rng, text: &mut String) {
    let position = text
        .char_indices()
        .filter(|(_, ch)| ch.is_ascii_alphabetic())
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if let Some(index) = position.get(rng.below(position.len().max(1))).copied() {
        let original = text.as_bytes()[index];
        let flipped = if original.is_ascii_uppercase() {
            original.to_ascii_lowercase()
        } else {
            original.to_ascii_uppercase()
        };
        text.replace_range(index..=index, &(flipped as char).to_string());
    }
}

fn truncate_tail(rng: &mut Rng, text: &mut String) {
    let bytes = text.len();
    let take = if bytes == 0 { 0 } else { rng.below(bytes) };
    let mut end = text.len() - take;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

fn insert_capped_token(rng: &mut Rng, text: &mut String, boundaries: &[usize]) {
    let pos = *rng.pick(boundaries);
    let token = rng.pick(TOKENS);
    text.insert_str(pos, token);
    if text.len() > MAX_INPUT_LEN {
        let mut end = MAX_INPUT_LEN;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
}

fn char_boundaries(text: &str) -> Vec<usize> {
    text.char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .collect()
}

fn random_char(rng: &mut Rng) -> char {
    match rng.below(10) {
        0..=2 => *rng.pick(INTERESTING),
        3..=4 => random_ascii_char(rng),
        5..=6 => *rng.pick(UNICODE),
        7 => char::from(32_u8 + u8::try_from(rng.below(95)).unwrap_or(0)),
        8 => {
            let value = u32::try_from(rng.below(0x20_0000)).unwrap_or(0);
            match char::from_u32(value) {
                Some('\n' | '\r' | '\t') => ' ',
                Some(ch) => ch,
                None => 'x',
            }
        }
        _ => {
            let value = u32::try_from(rng.below(128)).unwrap_or(0);
            char::from_u32(value).unwrap_or('x')
        }
    }
}

fn random_ascii_char(rng: &mut Rng) -> char {
    let value = u8::try_from(rng.below(95)).unwrap_or(0);
    char::from(32_u8 + value)
}

fn random_chars(rng: &mut Rng, count: usize) -> String {
    (0..count).map(|_| random_char(rng)).collect()
}

fn random_ascii(rng: &mut Rng, count: usize) -> String {
    (0..count).map(|_| random_ascii_char(rng)).collect()
}

fn random_unicode(rng: &mut Rng, count: usize) -> String {
    let mut out = String::new();
    while out.chars().count() < count {
        out.push(*rng.pick(UNICODE));
        if rng.chance(64) {
            let value = u32::try_from(rng.below(0x20_0000)).unwrap_or(0);
            if let Some(ch) = char::from_u32(value) {
                out.push(ch);
            }
        }
    }
    out
}

fn tokens_sequence(rng: &mut Rng, count: usize) -> String {
    let mut out = String::new();
    for _ in 0..count {
        out.push_str(rng.pick(TOKENS));
        if rng.chance(64) {
            out.push(' ');
        }
    }
    out
}
