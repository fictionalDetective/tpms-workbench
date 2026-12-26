// SPDX-License-Identifier: Apache-2.0

//! Deterministic ISO 10303-21 real-number formatting (D-028, N7).

use crate::error::StepError;

/// Exponents in this inclusive range use plain decimal notation; smaller or
/// larger magnitudes use uppercase-`E` scientific notation.
const PLAIN_EXPONENT_MIN: i32 = -4;
const PLAIN_EXPONENT_MAX: i32 = 12;

/// Formats one finite `f64` as a STEP Part 21 real literal (N7, D-028).
///
/// The result always contains a decimal point and never a lowercase exponent:
/// both zeros become `0.0`; shortest round-trip digits are written in plain
/// decimal for decimal exponents `-4..=12` (integral values get a `.0` suffix)
/// and as uppercase-`E` scientific notation with an explicit exponent sign
/// outside that range (for example `1.0E-5`, `1.0E+13`). Re-parsing the text as
/// `f64` yields the same value, except that the sign of zero is dropped.
///
/// Returns [`StepError::NonFiniteReal`] for NaN and either infinity.
pub fn format_real(value: f64) -> Result<String, StepError> {
    if !value.is_finite() {
        return Err(StepError::NonFiniteReal { value });
    }
    if value == 0.0 {
        return Ok(String::from("0.0"));
    }

    let scientific = format!("{value:e}");
    let mut negative = false;
    let mut exponent_negative = false;
    let mut seen_exponent = false;
    let mut digits = String::new();
    let mut exponent_magnitude: i32 = 0;

    for ch in scientific.chars() {
        match ch {
            '-' if seen_exponent => exponent_negative = true,
            '-' => negative = true,
            '+' | '.' => {}
            'e' | 'E' => seen_exponent = true,
            digit if digit.is_ascii_digit() => {
                if seen_exponent {
                    let digit_value = digit
                        .to_digit(10)
                        .and_then(|d| i32::try_from(d).ok())
                        .ok_or(StepError::UnformattableReal { value })?;
                    exponent_magnitude = exponent_magnitude
                        .checked_mul(10)
                        .and_then(|v| v.checked_add(digit_value))
                        .ok_or(StepError::UnformattableReal { value })?;
                } else {
                    digits.push(digit);
                }
            }
            _ => return Err(StepError::UnformattableReal { value }),
        }
    }
    if digits.is_empty() {
        return Err(StepError::UnformattableReal { value });
    }

    let exponent = if exponent_negative {
        -exponent_magnitude
    } else {
        exponent_magnitude
    };
    let mut out = String::with_capacity(24);
    if negative {
        out.push('-');
    }
    if (PLAIN_EXPONENT_MIN..=PLAIN_EXPONENT_MAX).contains(&exponent) {
        push_plain_decimal(&mut out, &digits, exponent);
    } else {
        push_scientific(&mut out, &digits, exponent);
    }
    Ok(out)
}

/// Appends `digits * 10^exponent` with a decimal point in plain notation.
fn push_plain_decimal(out: &mut String, digits: &str, exponent: i32) {
    let len = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let point = i64::from(exponent) + 1;
    if point <= 0 {
        out.push_str("0.");
        for _ in 0..(-point) {
            out.push('0');
        }
        out.push_str(digits);
    } else if point >= len {
        out.push_str(digits);
        for _ in 0..(point - len) {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        for (index, ch) in (0_i64..).zip(digits.chars()) {
            if index == point {
                out.push('.');
            }
            out.push(ch);
        }
    }
}

/// Appends `digits * 10^exponent` as `d.ddd E sign digits`.
fn push_scientific(out: &mut String, digits: &str, exponent: i32) {
    let mut chars = digits.chars();
    let Some(first) = chars.next() else {
        return;
    };
    out.push(first);
    out.push('.');
    let rest = chars.as_str();
    if rest.is_empty() {
        out.push('0');
    } else {
        out.push_str(rest);
    }
    out.push('E');
    if exponent < 0 {
        out.push('-');
        out.push_str(&(-i64::from(exponent)).to_string());
    } else {
        out.push('+');
        out.push_str(&exponent.to_string());
    }
}
