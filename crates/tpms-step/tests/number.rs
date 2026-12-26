// SPDX-License-Identifier: Apache-2.0

//! N7: STEP real-number formatter tests (D-028).

use std::error::Error;

use tpms_step::{StepError, format_real};

/// Deterministic `SplitMix64` generator for seeded finite-value properties.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[test]
fn pinned_decimal_and_scientific_forms() -> Result<(), Box<dyn Error>> {
    let cases: &[(f64, &str)] = &[
        (0.0, "0.0"),
        (-0.0, "0.0"),
        (1.0, "1.0"),
        (-42.0, "-42.0"),
        (1000.0, "1000.0"),
        (1250.0, "1250.0"),
        (1234.5, "1234.5"),
        (0.5, "0.5"),
        (-0.125, "-0.125"),
        (0.1, "0.1"),
        (0.001, "0.001"),
        (0.0001, "0.0001"),
        (0.00001, "1.0E-5"),
        (1e-7, "1.0E-7"),
        (-2.5e-9, "-2.5E-9"),
        (1e12, "1000000000000.0"),
        (1e13, "1.0E+13"),
        (1.25e20, "1.25E+20"),
        (-3e100, "-3.0E+100"),
        (f64::MIN_POSITIVE, "2.2250738585072014E-308"),
        (f64::MAX, "1.7976931348623157E+308"),
        (f64::MIN, "-1.7976931348623157E+308"),
        (f64::from_bits(1), "5.0E-324"),
    ];
    for &(value, expected) in cases {
        assert_eq!(format_real(value)?, expected, "value {value:?}");
        let parsed: f64 = expected.parse()?;
        if value == 0.0 {
            assert_eq!(parsed.to_bits(), 0);
        } else {
            assert_eq!(parsed.to_bits(), value.to_bits(), "round trip {expected}");
        }
    }
    Ok(())
}

#[test]
fn non_finite_reals_are_rejected() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(
            matches!(format_real(value), Err(StepError::NonFiniteReal { .. })),
            "{value:?} should be rejected"
        );
    }
}

#[test]
fn seeded_finite_reals_round_trip_with_decimal_point() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(0x5EED_1901);
    let mut checked = 0_u32;
    while checked < 1000 {
        let value = f64::from_bits(rng.next_u64());
        if !value.is_finite() {
            continue;
        }
        let text = format_real(value)?;
        assert!(text.contains('.'), "{value:?} -> {text}");
        assert!(!text.contains('e'), "{value:?} -> {text}");
        assert!(!text.contains(' '), "{value:?} -> {text}");
        assert_eq!(text, format_real(value)?, "unstable for {value:?}");
        let parsed: f64 = text.parse()?;
        if value == 0.0 {
            assert_eq!(text, "0.0");
            assert_eq!(parsed.to_bits(), 0);
        } else {
            assert_eq!(parsed.to_bits(), value.to_bits(), "{value:?} -> {text}");
        }
        checked = checked.saturating_add(1);
    }
    assert_eq!(checked, 1000);
    Ok(())
}
