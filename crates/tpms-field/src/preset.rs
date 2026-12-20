// SPDX-License-Identifier: Apache-2.0

//! Built-in triply periodic minimal surface presets in phase coordinates.
//!
//! Each preset builds the nodal approximation from guide section 18.3 in a
//! caller-supplied [`Arena`]. Coordinates are phase coordinates `X`, `Y`, `Z`;
//! for a cubic cell of size `L` millimetres they are `X = 2*pi*x/L`, and the
//! surface is `f(X, Y, Z) = c` for the caller's level constant `c`. The level is
//! not baked into the expression so the same root serves both `c + t` and
//! `c - t` shells.

use std::fmt;

use crate::arena::{Arena, Axis, ExprId};

/// The four built-in surface families of the geometry spike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    /// Schoen's gyroid: `sin X cos Y + sin Y cos Z + sin Z cos X`.
    Gyroid,
    /// Schwarz P (primitive): `cos X + cos Y + cos Z`.
    SchwarzP,
    /// Schwarz D (diamond):
    /// `sin X sin Y sin Z + sin X cos Y cos Z + cos X sin Y cos Z + cos X cos Y sin Z`.
    SchwarzD,
    /// Neovius: `3 (cos X + cos Y + cos Z) + 4 cos X cos Y cos Z`.
    Neovius,
}

impl Preset {
    /// All built-in presets in the order used by the guide: gyroid, Schwarz P,
    /// Schwarz D, then Neovius.
    pub const ALL: [Self; 4] = [Self::Gyroid, Self::SchwarzP, Self::SchwarzD, Self::Neovius];

    /// Returns the display name of the preset, for example `"Schwarz P"`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gyroid => "Gyroid",
            Self::SchwarzP => "Schwarz P",
            Self::SchwarzD => "Schwarz D",
            Self::Neovius => "Neovius",
        }
    }

    /// Returns the canonical formula in parser syntax using phase variables
    /// `x`, `y` and `z`.
    pub const fn formula(self) -> &'static str {
        match self {
            Self::Gyroid => "sin(x) * cos(y) + sin(y) * cos(z) + sin(z) * cos(x)",
            Self::SchwarzP => "cos(x) + cos(y) + cos(z)",
            Self::SchwarzD => {
                "sin(x) * sin(y) * sin(z) + sin(x) * cos(y) * cos(z) \
                 + cos(x) * sin(y) * cos(z) + cos(x) * cos(y) * sin(z)"
            }
            Self::Neovius => "3 * (cos(x) + cos(y) + cos(z)) + 4 * cos(x) * cos(y) * cos(z)",
        }
    }

    /// Interns the preset field in `arena` and returns its root expression id.
    ///
    /// Building the same preset twice returns the same id and leaves the arena
    /// unchanged after the first build. The returned root is a field in phase
    /// coordinates; compare it with the level constant `c` to obtain the level
    /// set `f = c`.
    pub fn build(self, arena: &mut Arena) -> ExprId {
        match self {
            Self::Gyroid => build_gyroid(arena),
            Self::SchwarzP => build_schwarz_p(arena),
            Self::SchwarzD => build_schwarz_d(arena),
            Self::Neovius => build_neovius(arena),
        }
    }
}

impl fmt::Display for Preset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Builds `sin X cos Y + sin Y cos Z + sin Z cos X` in left-to-right order.
fn build_gyroid(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let sin_x = arena.sin(x);
    let cos_y = arena.cos(y);
    let term_1 = arena.mul(sin_x, cos_y);
    let sin_y = arena.sin(y);
    let cos_z = arena.cos(z);
    let term_2 = arena.mul(sin_y, cos_z);
    let sin_z = arena.sin(z);
    let cos_x = arena.cos(x);
    let term_3 = arena.mul(sin_z, cos_x);
    let sum_12 = arena.add(term_1, term_2);
    arena.add(sum_12, term_3)
}

/// Builds `cos X + cos Y + cos Z` in left-to-right order.
fn build_schwarz_p(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let cos_x = arena.cos(x);
    let cos_y = arena.cos(y);
    let cos_z = arena.cos(z);
    let sum_xy = arena.add(cos_x, cos_y);
    arena.add(sum_xy, cos_z)
}

/// Builds the four-term Schwarz D nodal approximation in left-to-right order.
fn build_schwarz_d(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let sin_x = arena.sin(x);
    let cos_x = arena.cos(x);
    let sin_y = arena.sin(y);
    let cos_y = arena.cos(y);
    let sin_z = arena.sin(z);
    let cos_z = arena.cos(z);

    let first_xy = arena.mul(sin_x, sin_y);
    let term_1 = arena.mul(first_xy, sin_z);
    let second_xy = arena.mul(sin_x, cos_y);
    let term_2 = arena.mul(second_xy, cos_z);
    let third_xy = arena.mul(cos_x, sin_y);
    let term_3 = arena.mul(third_xy, cos_z);
    let fourth_xy = arena.mul(cos_x, cos_y);
    let term_4 = arena.mul(fourth_xy, sin_z);

    let sum_12 = arena.add(term_1, term_2);
    let sum_123 = arena.add(sum_12, term_3);
    arena.add(sum_123, term_4)
}

/// Builds `3 (cos X + cos Y + cos Z) + 4 cos X cos Y cos Z` in left-to-right order.
fn build_neovius(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let cos_x = arena.cos(x);
    let cos_y = arena.cos(y);
    let cos_z = arena.cos(z);
    let sum_xy = arena.add(cos_x, cos_y);
    let sum = arena.add(sum_xy, cos_z);
    let three = arena.constant(3.0);
    let scaled_sum = arena.mul(three, sum);

    let four = arena.constant(4.0);
    let first = arena.mul(four, cos_x);
    let second = arena.mul(first, cos_y);
    let product = arena.mul(second, cos_z);
    arena.add(scaled_sum, product)
}
