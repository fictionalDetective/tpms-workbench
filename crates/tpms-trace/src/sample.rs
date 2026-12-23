// SPDX-License-Identifier: Apache-2.0

//! Coons-Newton patch sampling and fold detection (decision D-022).
//!
//! P1-13 samples a [`QuadFace`] on a uniform parameter grid: boundary samples
//! come directly from its four arc-length boundary curves, interior samples
//! are formed by a Coons blend and projected onto the level set with
//! [`project`], and every grid cell is checked for orientation flips using its
//! signed area and the exact field-gradient normal. Every failure is a typed
//! [`PatchError`]; no path panics or loops without a bound.

use std::fmt;

use tpms_field::{EvalError, ScalarEvaluator};

use crate::project::{ProjectError, ProjectOpts, SurfaceSpec, project};
use crate::split::{QuadFace, fraction, point_at, validate_edge_curve};
use crate::trace::Polyline;

/// Default sampling grid `(nu, nv)` matching the P1-00 prototype.
pub const DEFAULT_PATCH_RESOLUTION: (usize, usize) = (17, 17);

/// Upper bound on either grid dimension, keeping allocations bounded.
const MAX_PATCH_SIDE: usize = 1_000_000;

/// Upper bound on the total number of grid points, keeping allocations bounded.
const MAX_PATCH_POINTS: usize = 1_000_000;

/// Names the four boundary curves of a [`QuadFace`] in the D-018 order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryCurve {
    /// `c0`: from corner 0 (centre) to corner 1 (midpoint `k`), `u` direction
    /// at `v = 0`.
    C0,
    /// `c1`: from corner 2 (midpoint `k + 1`) to corner 3 (vertex), `u`
    /// direction at `v = 1`.
    C1,
    /// `d0`: from corner 0 (centre) to corner 2 (midpoint `k + 1`), `v`
    /// direction at `u = 0`.
    D0,
    /// `d1`: from corner 1 (midpoint `k`) to corner 3 (vertex), `v` direction
    /// at `u = 1`.
    D1,
}

impl BoundaryCurve {
    /// Short label used in diagnostics.
    fn label(self) -> &'static str {
        match self {
            Self::C0 => "c0",
            Self::C1 => "c1",
            Self::D0 => "d0",
            Self::D1 => "d1",
        }
    }
}

/// A sampled Coons-Newton patch grid and its quality diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleGrid {
    /// Number of samples along `u` (rows), at least `2`.
    pub nu: usize,
    /// Number of samples along `v` (columns), at least `2`.
    pub nv: usize,
    /// Flat row-major grid points: index `i * nv + j` corresponds to
    /// `u = i / (nu - 1)` and `v = j / (nv - 1)`.
    pub points: Vec<[f64; 3]>,
    /// Minimum scaled Jacobian over all grid cells, oriented by
    /// [`SampleGrid::orientation`].
    pub min_quality: f64,
    /// Zero-based cell `(i, j)` attaining [`SampleGrid::min_quality`], where
    /// `i` indexes `u` intervals and `j` indexes `v` intervals.
    pub min_quality_cell: (usize, usize),
    /// Largest estimated distance returned by [`project`] for an interior
    /// sample; boundary samples are not projected and do not contribute.
    pub max_projection_residual: f64,
    /// Patch orientation relative to `+grad f`: `+1.0` or `-1.0`.
    pub orientation: f64,
    /// Sum of absolute signed cell areas on the sampled grid.
    pub area: f64,
}

impl SampleGrid {
    /// Returns the number of stored grid points (`nu * nv`).
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Returns `true` when the grid contains no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Returns the flat index of grid point `(i, j)`, or `None` when either
    /// index is out of bounds.
    pub fn index(&self, i: usize, j: usize) -> Option<usize> {
        if i >= self.nu || j >= self.nv {
            return None;
        }
        i.checked_mul(self.nv)?.checked_add(j)
    }

    /// Returns grid point `(i, j)`, or `None` when either index is out of
    /// bounds.
    pub fn point(&self, i: usize, j: usize) -> Option<[f64; 3]> {
        self.points.get(self.index(i, j)?).copied()
    }
}

/// Explicit failure modes of [`sample_patch`].
#[derive(Debug, Clone, PartialEq)]
pub enum PatchError {
    /// `SurfaceSpec::level` is not finite.
    InvalidLevel,
    /// `SurfaceSpec::tol` is not finite or not positive.
    InvalidTolerance,
    /// The requested `(nu, nv)` grid is below `2`, above the side cap, or its
    /// product exceeds the point cap.
    InvalidResolution {
        /// Requested number of `u` samples.
        nu: usize,
        /// Requested number of `v` samples.
        nv: usize,
    },
    /// A quad corner has a non-finite coordinate.
    InvalidQuad {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
    },
    /// A boundary polyline is too short, non-finite, or has invalid cumulative
    /// arc lengths.
    InvalidBoundary {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Which boundary curve failed validation.
        curve: BoundaryCurve,
    },
    /// A boundary curve endpoint does not equal its designated corner bitwise.
    CornerMismatch {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Which boundary curve has the mismatched endpoint.
        curve: BoundaryCurve,
        /// Corner index in `QuadFace::corners` (`0..=3`).
        corner: usize,
        /// Exact corner coordinate.
        expected: [f64; 3],
        /// Curve endpoint coordinate.
        actual: [f64; 3],
    },
    /// Field gradient evaluation failed while computing reference normals.
    Eval(EvalError),
    /// A Coons blend or projected point is not finite.
    NonFinitePoint {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Grid sample `(i, j)`.
        sample: (usize, usize),
        /// The non-finite point.
        point: [f64; 3],
    },
    /// A field gradient component or norm is not finite at a grid point.
    NonFiniteNormal {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Grid point where the gradient was evaluated.
        point: [f64; 3],
        /// The non-finite gradient.
        gradient: [f64; 3],
    },
    /// A field gradient norm is strictly below
    /// `ProjectOpts::default().min_gradient` at a grid point.
    GradientTooSmall {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Grid point where the gradient was too small.
        point: [f64; 3],
        /// Computed gradient norm.
        gradient_norm: f64,
    },
    /// Projecting an interior Coons sample failed.
    Projection {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Grid sample `(i, j)`.
        sample: (usize, usize),
        /// Underlying projection failure.
        source: ProjectError,
    },
    /// The patch has no usable orientation (zero/non-finite total area or mean
    /// normal).
    DegeneratePatch {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
    },
    /// A grid cell has a non-finite or zero area vector, cell normal or scaled
    /// Jacobian, or a zero cell edge.
    DegenerateCell {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Zero-based cell `(i, j)`.
        cell: (usize, usize),
    },
    /// A grid cell flips orientation or has non-positive scaled Jacobian.
    Fold {
        /// Owning layout face index.
        face: usize,
        /// Owning face side index.
        side: usize,
        /// Zero-based cell `(i, j)`.
        cell: (usize, usize),
        /// Signed cell area oriented by the patch orientation.
        signed_area: f64,
        /// Oriented minimum scaled Jacobian at the cell's four corners.
        quality: f64,
    },
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLevel => write!(f, "surface level must be finite"),
            Self::InvalidTolerance => {
                write!(f, "surface tolerance must be finite and positive")
            }
            Self::InvalidResolution { nu, nv } => write!(
                f,
                "patch resolution ({nu}, {nv}) must have dimensions in 2..=1_000_000 \
                 and at most 1_000_000 points"
            ),
            Self::InvalidQuad { face, side } => {
                write!(f, "quad face {face} side {side} has non-finite corners")
            }
            Self::InvalidBoundary { face, side, curve } => write!(
                f,
                "quad face {face} side {side} boundary {} is malformed",
                curve.label()
            ),
            Self::CornerMismatch {
                face,
                side,
                curve,
                corner,
                expected,
                actual,
            } => write!(
                f,
                "quad face {face} side {side} boundary {} endpoint {actual:?} does not \
                 match corner {corner} {expected:?}",
                curve.label()
            ),
            Self::Eval(error) => write!(
                f,
                "field gradient evaluation failed while sampling: {error}"
            ),
            Self::NonFinitePoint {
                face,
                side,
                sample,
                point,
            } => write!(
                f,
                "quad face {face} side {side} sample ({}, {}) is non-finite: {point:?}",
                sample.0, sample.1
            ),
            Self::NonFiniteNormal {
                face,
                side,
                point,
                gradient,
            } => write!(
                f,
                "quad face {face} side {side} gradient {gradient:?} at {point:?} is not finite"
            ),
            Self::GradientTooSmall {
                face,
                side,
                point,
                gradient_norm,
            } => write!(
                f,
                "quad face {face} side {side} gradient norm {gradient_norm:e} is below the \
                 minimum at {point:?}"
            ),
            Self::Projection {
                face,
                side,
                sample,
                source,
            } => write!(
                f,
                "quad face {face} side {side} sample ({}, {}) projection failed: {source}",
                sample.0, sample.1
            ),
            Self::DegeneratePatch { face, side } => write!(
                f,
                "quad face {face} side {side} has zero or non-finite patch orientation"
            ),
            Self::DegenerateCell { face, side, cell } => write!(
                f,
                "quad face {face} side {side} cell ({}, {}) is degenerate",
                cell.0, cell.1
            ),
            Self::Fold {
                face,
                side,
                cell,
                signed_area,
                quality,
            } => write!(
                f,
                "quad face {face} side {side} cell ({}, {}) folded \
                 (signed area {signed_area:e}, quality {quality:e})",
                cell.0, cell.1
            ),
        }
    }
}

impl std::error::Error for PatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Eval(error) => Some(error),
            Self::Projection { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Samples one quad by a Coons-Newton grid with fold detection and quality
/// reporting.
///
/// The surface level and tolerance, resolution, corners, boundary curves and
/// bitwise corner endpoints are validated before any field evaluation.
/// Boundary grid samples are resampled directly from `quad.c0`, `c1`, `d0` and
/// `d1` at uniform arc-length fractions and are never projected; corners are
/// bit-identical to `quad.corners`. Interior samples use the Coons blend of
/// the sampled boundaries and corners and are projected with [`project`] using
/// `ProjectOpts::default()`.
///
/// Field gradients at all grid points provide unit normals. Each cell's signed
/// area is taken about the normalized sum of its four corner normals, oriented
/// by the patch total, and its quality is the oriented minimum scaled Jacobian
/// at the four corners. Any cell with non-positive signed area or quality
/// returns [`PatchError::Fold`]; otherwise the minimum quality and its cell,
/// maximum interior projection residual, orientation and area are reported in
/// the returned [`SampleGrid`].
///
/// The resolution dimensions must lie in `2..=1_000_000` and their product must
/// not exceed `1_000_000`. Decisions: D-022 (sampling contract), D-018
/// (`QuadFace` order), D-015 (`project`).
pub fn sample_patch(
    spec: &SurfaceSpec<'_>,
    quad: &QuadFace,
    res: (usize, usize),
) -> Result<SampleGrid, PatchError> {
    let (nu, nv) = validate_inputs(spec, quad, res)?;
    let boundaries = resample_boundaries(quad, nu, nv)?;
    let mut grid = build_boundary_grid(nu, nv, &boundaries)?;
    let max_projection_residual = project_interior(spec, quad, nu, nv, &boundaries, &mut grid)?;
    let normals = compute_normals(spec, quad, &grid)?;
    let report = evaluate_cells(quad, nu, nv, &grid, &normals)?;
    Ok(SampleGrid {
        nu,
        nv,
        points: grid,
        min_quality: report.min_quality,
        min_quality_cell: report.min_quality_cell,
        max_projection_residual,
        orientation: report.orientation,
        area: report.area,
    })
}

/// Validates the surface, resolution and quad corners, returning the grid
/// dimensions.
fn validate_inputs(
    spec: &SurfaceSpec<'_>,
    quad: &QuadFace,
    res: (usize, usize),
) -> Result<(usize, usize), PatchError> {
    if !spec.level.is_finite() {
        return Err(PatchError::InvalidLevel);
    }
    if !spec.tol.is_finite() || spec.tol <= 0.0 {
        return Err(PatchError::InvalidTolerance);
    }
    let (nu, nv) = res;
    let invalid_dimensions = !(2..=MAX_PATCH_SIDE).contains(&nu)
        || !(2..=MAX_PATCH_SIDE).contains(&nv)
        || match nu.checked_mul(nv) {
            Some(points) => points > MAX_PATCH_POINTS,
            None => true,
        };
    if invalid_dimensions {
        return Err(PatchError::InvalidResolution { nu, nv });
    }
    let bad_corner = quad
        .corners
        .iter()
        .any(|corner| corner.iter().any(|coordinate| !coordinate.is_finite()));
    if bad_corner {
        return Err(PatchError::InvalidQuad {
            face: quad.face,
            side: quad.side,
        });
    }
    Ok((nu, nv))
}

/// Resampled boundary samples in the D-018 curve order.
struct Boundaries {
    /// `c0` at `nu` uniform arc-length fractions.
    c0: Vec<[f64; 3]>,
    /// `c1` at `nu` uniform arc-length fractions.
    c1: Vec<[f64; 3]>,
    /// `d0` at `nv` uniform arc-length fractions.
    d0: Vec<[f64; 3]>,
    /// `d1` at `nv` uniform arc-length fractions.
    d1: Vec<[f64; 3]>,
}

/// Validates and resamples all four boundary curves without field evaluation.
fn resample_boundaries(quad: &QuadFace, nu: usize, nv: usize) -> Result<Boundaries, PatchError> {
    validate_curve(quad, BoundaryCurve::C0, &quad.c0)?;
    validate_curve(quad, BoundaryCurve::C1, &quad.c1)?;
    validate_curve(quad, BoundaryCurve::D0, &quad.d0)?;
    validate_curve(quad, BoundaryCurve::D1, &quad.d1)?;

    let corners = quad.corners;
    check_endpoints(
        quad,
        BoundaryCurve::C0,
        &quad.c0,
        corners[0],
        0,
        corners[1],
        1,
    )?;
    check_endpoints(
        quad,
        BoundaryCurve::C1,
        &quad.c1,
        corners[2],
        2,
        corners[3],
        3,
    )?;
    check_endpoints(
        quad,
        BoundaryCurve::D0,
        &quad.d0,
        corners[0],
        0,
        corners[2],
        2,
    )?;
    check_endpoints(
        quad,
        BoundaryCurve::D1,
        &quad.d1,
        corners[1],
        1,
        corners[3],
        3,
    )?;

    Ok(Boundaries {
        c0: resample_curve(quad, BoundaryCurve::C0, &quad.c0, nu)?,
        c1: resample_curve(quad, BoundaryCurve::C1, &quad.c1, nu)?,
        d0: resample_curve(quad, BoundaryCurve::D0, &quad.d0, nv)?,
        d1: resample_curve(quad, BoundaryCurve::D1, &quad.d1, nv)?,
    })
}

/// Validates one boundary polyline with the P1-09 polyline rules.
fn validate_curve(
    quad: &QuadFace,
    curve: BoundaryCurve,
    polyline: &Polyline,
) -> Result<(), PatchError> {
    validate_edge_curve(polyline).map_err(|()| PatchError::InvalidBoundary {
        face: quad.face,
        side: quad.side,
        curve,
    })
}

/// Checks that both endpoints of a boundary curve equal their corners bitwise.
fn check_endpoints(
    quad: &QuadFace,
    curve: BoundaryCurve,
    polyline: &Polyline,
    start: [f64; 3],
    start_corner: usize,
    end: [f64; 3],
    end_corner: usize,
) -> Result<(), PatchError> {
    let invalid = || PatchError::InvalidBoundary {
        face: quad.face,
        side: quad.side,
        curve,
    };
    let actual_start = polyline.points.first().copied().ok_or_else(invalid)?;
    if !same_bits(actual_start, start) {
        return Err(PatchError::CornerMismatch {
            face: quad.face,
            side: quad.side,
            curve,
            corner: start_corner,
            expected: start,
            actual: actual_start,
        });
    }
    let actual_end = polyline.points.last().copied().ok_or_else(invalid)?;
    if !same_bits(actual_end, end) {
        return Err(PatchError::CornerMismatch {
            face: quad.face,
            side: quad.side,
            curve,
            corner: end_corner,
            expected: end,
            actual: actual_end,
        });
    }
    Ok(())
}

/// Returns whether two points agree component by component in their `f64`
/// bit patterns, including the sign of zero.
fn same_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right)
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

/// Resamples one validated boundary curve at uniform arc-length fractions.
fn resample_curve(
    quad: &QuadFace,
    curve: BoundaryCurve,
    polyline: &Polyline,
    count: usize,
) -> Result<Vec<[f64; 3]>, PatchError> {
    let invalid = || PatchError::InvalidBoundary {
        face: quad.face,
        side: quad.side,
        curve,
    };
    let denominator = count.checked_sub(1).ok_or_else(invalid)?;
    let mut output = Vec::with_capacity(count);
    for index in 0..count {
        let fraction_value = fraction(index, denominator).map_err(|()| invalid())?;
        let point = point_at(&polyline.points, &polyline.arc_lengths, fraction_value)
            .map_err(|()| invalid())?;
        output.push(point);
    }
    Ok(output)
}

/// Writes the exact boundary samples into the grid, leaving corners from
/// `c0`/`c1` and `d0`/`d1` interiors to their own curves.
fn build_boundary_grid(
    nu: usize,
    nv: usize,
    boundaries: &Boundaries,
) -> Result<Vec<[f64; 3]>, PatchError> {
    let count = nu
        .checked_mul(nv)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let mut grid = vec![[0.0; 3]; count];
    let last_v = nv
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    for (i, point) in boundaries.c0.iter().enumerate() {
        let index = i
            .checked_mul(nv)
            .ok_or(PatchError::InvalidResolution { nu, nv })?;
        set_grid(&mut grid, index, *point, nu, nv)?;
    }
    for (i, point) in boundaries.c1.iter().enumerate() {
        let index = i
            .checked_mul(nv)
            .and_then(|row| row.checked_add(last_v))
            .ok_or(PatchError::InvalidResolution { nu, nv })?;
        set_grid(&mut grid, index, *point, nu, nv)?;
    }
    let last_u = nu
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    for (j, point) in boundaries.d0.iter().enumerate() {
        if j == 0 || j == last_v {
            continue;
        }
        set_grid(&mut grid, j, *point, nu, nv)?;
    }
    for (j, point) in boundaries.d1.iter().enumerate() {
        if j == 0 || j == last_v {
            continue;
        }
        let index = last_u
            .checked_mul(nv)
            .and_then(|row| row.checked_add(j))
            .ok_or(PatchError::InvalidResolution { nu, nv })?;
        set_grid(&mut grid, index, *point, nu, nv)?;
    }
    Ok(grid)
}

/// Assigns one grid point with checked indexing.
fn set_grid(
    grid: &mut [[f64; 3]],
    index: usize,
    point: [f64; 3],
    nu: usize,
    nv: usize,
) -> Result<(), PatchError> {
    let some = grid
        .get_mut(index)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    *some = point;
    Ok(())
}

/// Projects every interior Coons sample and returns the largest projection
/// residual.
fn project_interior(
    spec: &SurfaceSpec<'_>,
    quad: &QuadFace,
    nu: usize,
    nv: usize,
    boundaries: &Boundaries,
    grid: &mut [[f64; 3]],
) -> Result<f64, PatchError> {
    let opts = ProjectOpts::default();
    let denominator_u = nu
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let denominator_v = nv
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let corners = quad.corners;
    let mut max_residual = 0.0_f64;
    for i in 1..nu.saturating_sub(1) {
        let u =
            fraction(i, denominator_u).map_err(|()| PatchError::InvalidResolution { nu, nv })?;
        let bottom = *boundaries.c0.get(i).ok_or(PatchError::InvalidBoundary {
            face: quad.face,
            side: quad.side,
            curve: BoundaryCurve::C0,
        })?;
        let top = *boundaries.c1.get(i).ok_or(PatchError::InvalidBoundary {
            face: quad.face,
            side: quad.side,
            curve: BoundaryCurve::C1,
        })?;
        for j in 1..nv.saturating_sub(1) {
            let v = fraction(j, denominator_v)
                .map_err(|()| PatchError::InvalidResolution { nu, nv })?;
            let left = *boundaries.d0.get(j).ok_or(PatchError::InvalidBoundary {
                face: quad.face,
                side: quad.side,
                curve: BoundaryCurve::D0,
            })?;
            let right = *boundaries.d1.get(j).ok_or(PatchError::InvalidBoundary {
                face: quad.face,
                side: quad.side,
                curve: BoundaryCurve::D1,
            })?;
            let raw = coons_blend(u, v, bottom, top, left, right, corners);
            if !finite_point(raw) {
                return Err(PatchError::NonFinitePoint {
                    face: quad.face,
                    side: quad.side,
                    sample: (i, j),
                    point: raw,
                });
            }
            let projected = project(spec, raw, &opts).map_err(|source| PatchError::Projection {
                face: quad.face,
                side: quad.side,
                sample: (i, j),
                source,
            })?;
            if !finite_point(projected.point) {
                return Err(PatchError::NonFinitePoint {
                    face: quad.face,
                    side: quad.side,
                    sample: (i, j),
                    point: projected.point,
                });
            }
            let index = i
                .checked_mul(nv)
                .and_then(|row| row.checked_add(j))
                .ok_or(PatchError::InvalidResolution { nu, nv })?;
            let slot = grid
                .get_mut(index)
                .ok_or(PatchError::InvalidResolution { nu, nv })?;
            *slot = projected.point;
            max_residual = max_residual.max(projected.estimated_distance);
        }
    }
    Ok(max_residual)
}

/// Evaluates the Coons blend at `(u, v)` from boundary samples and corners.
fn coons_blend(
    u: f64,
    v: f64,
    bottom: [f64; 3],
    top: [f64; 3],
    left: [f64; 3],
    right: [f64; 3],
    corners: [[f64; 3]; 4],
) -> [f64; 3] {
    let one_minus_u = 1.0 - u;
    let one_minus_v = 1.0 - v;
    let origin = corners[0];
    let bottom_right = corners[1];
    let top_left = corners[2];
    let far = corners[3];
    let mut result = [0.0_f64; 3];
    for axis in 0..3 {
        let blended =
            one_minus_v * bottom[axis] + v * top[axis] + one_minus_u * left[axis] + u * right[axis];
        let bilinear = one_minus_u * one_minus_v * origin[axis]
            + u * one_minus_v * bottom_right[axis]
            + one_minus_u * v * top_left[axis]
            + u * v * far[axis];
        result[axis] = blended - bilinear;
    }
    result
}

/// Computes unit field-gradient normals at every grid point.
fn compute_normals(
    spec: &SurfaceSpec<'_>,
    quad: &QuadFace,
    grid: &[[f64; 3]],
) -> Result<Vec<[f64; 3]>, PatchError> {
    let min_gradient = ProjectOpts::default().min_gradient;
    let mut evaluator = ScalarEvaluator::new();
    let mut normals = Vec::with_capacity(grid.len());
    for point in grid {
        let gradient = spec
            .field
            .grad_with(&mut evaluator, *point)
            .map_err(PatchError::Eval)?;
        if !finite_point(gradient) {
            return Err(PatchError::NonFiniteNormal {
                face: quad.face,
                side: quad.side,
                point: *point,
                gradient,
            });
        }
        let norm = norm3(gradient);
        if !norm.is_finite() {
            return Err(PatchError::NonFiniteNormal {
                face: quad.face,
                side: quad.side,
                point: *point,
                gradient,
            });
        }
        if norm < min_gradient {
            return Err(PatchError::GradientTooSmall {
                face: quad.face,
                side: quad.side,
                point: *point,
                gradient_norm: norm,
            });
        }
        normals.push([gradient[0] / norm, gradient[1] / norm, gradient[2] / norm]);
    }
    Ok(normals)
}

/// Cell-quality report before it is wrapped in [`SampleGrid`].
struct CellReport {
    /// Minimum oriented scaled Jacobian.
    min_quality: f64,
    /// Cell attaining `min_quality`.
    min_quality_cell: (usize, usize),
    /// Patch orientation `+1.0` or `-1.0`.
    orientation: f64,
    /// Total absolute cell area.
    area: f64,
}

/// Cell area vectors, cell normals and patch orientation from one grid pass.
struct CellGeometry {
    /// Number of cells along `u`.
    cells_u: usize,
    /// Number of cells along `v`.
    cells_v: usize,
    /// Cell area vectors in row-major cell order.
    area_vectors: Vec<[f64; 3]>,
    /// Unit cell normals in row-major cell order.
    cell_normals: Vec<[f64; 3]>,
    /// Patch orientation `+1.0` or `-1.0` relative to `+grad f`.
    orientation: f64,
}

/// Evaluates cell areas, orientation, folds and minimum quality.
fn evaluate_cells(
    quad: &QuadFace,
    nu: usize,
    nv: usize,
    grid: &[[f64; 3]],
    normals: &[[f64; 3]],
) -> Result<CellReport, PatchError> {
    let geometry = cell_geometry(quad, nu, nv, grid, normals)?;
    let mut min_quality = f64::INFINITY;
    let mut min_quality_cell = (0_usize, 0_usize);
    let mut area = 0.0_f64;
    let mut cell_index = 0_usize;
    for i in 0..geometry.cells_u {
        for j in 0..geometry.cells_v {
            let cell = (i, j);
            let area_vector =
                *geometry
                    .area_vectors
                    .get(cell_index)
                    .ok_or(PatchError::DegeneratePatch {
                        face: quad.face,
                        side: quad.side,
                    })?;
            let cell_normal =
                *geometry
                    .cell_normals
                    .get(cell_index)
                    .ok_or(PatchError::DegeneratePatch {
                        face: quad.face,
                        side: quad.side,
                    })?;
            let (corner_00, corner_10, corner_01, corner_11) = cell_points(grid, nv, i, j, quad)?;
            let (normal_00, normal_10, normal_01, normal_11) =
                cell_normals_at(normals, nv, i, j, quad)?;
            let signed_area = geometry.orientation * dot(area_vector, cell_normal);
            let quality = geometry.orientation
                * cell_scaled_jacobian(
                    [corner_00, corner_10, corner_01, corner_11],
                    [normal_00, normal_10, normal_01, normal_11],
                )
                .ok_or(PatchError::DegenerateCell {
                    face: quad.face,
                    side: quad.side,
                    cell,
                })?;
            if !signed_area.is_finite() || !quality.is_finite() {
                return Err(PatchError::DegenerateCell {
                    face: quad.face,
                    side: quad.side,
                    cell,
                });
            }
            if signed_area <= 0.0 || quality <= 0.0 {
                return Err(PatchError::Fold {
                    face: quad.face,
                    side: quad.side,
                    cell,
                    signed_area,
                    quality,
                });
            }
            if quality < min_quality {
                min_quality = quality;
                min_quality_cell = cell;
            }
            area += signed_area.abs();
            if !area.is_finite() {
                return Err(PatchError::DegeneratePatch {
                    face: quad.face,
                    side: quad.side,
                });
            }
            cell_index += 1;
        }
    }
    if !min_quality.is_finite() {
        return Err(PatchError::DegeneratePatch {
            face: quad.face,
            side: quad.side,
        });
    }
    Ok(CellReport {
        min_quality,
        min_quality_cell,
        orientation: geometry.orientation,
        area,
    })
}

/// Computes cell area vectors, cell normals and patch orientation.
fn cell_geometry(
    quad: &QuadFace,
    nu: usize,
    nv: usize,
    grid: &[[f64; 3]],
    normals: &[[f64; 3]],
) -> Result<CellGeometry, PatchError> {
    let cells_u = nu
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let cells_v = nv
        .checked_sub(1)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let cell_count = cells_u
        .checked_mul(cells_v)
        .ok_or(PatchError::InvalidResolution { nu, nv })?;
    let mut area_vectors = Vec::with_capacity(cell_count);
    let mut cell_normals = Vec::with_capacity(cell_count);
    let mut total_area = [0.0_f64; 3];
    let mut normal_sum = [0.0_f64; 3];
    for normal in normals {
        for (sum, value) in normal_sum.iter_mut().zip(*normal) {
            *sum += value;
        }
    }
    let mean_normal = normalize(normal_sum).ok_or(PatchError::DegeneratePatch {
        face: quad.face,
        side: quad.side,
    })?;
    for i in 0..cells_u {
        for j in 0..cells_v {
            let cell = (i, j);
            let (corner_00, corner_10, corner_01, corner_11) = cell_points(grid, nv, i, j, quad)?;
            let area_vector = cell_area_vector(corner_00, corner_10, corner_01, corner_11);
            if !finite_point(area_vector) {
                return Err(PatchError::DegenerateCell {
                    face: quad.face,
                    side: quad.side,
                    cell,
                });
            }
            let (normal_00, normal_10, normal_01, normal_11) =
                cell_normals_at(normals, nv, i, j, quad)?;
            let normal_sum_cell = [
                normal_00[0] + normal_10[0] + normal_01[0] + normal_11[0],
                normal_00[1] + normal_10[1] + normal_01[1] + normal_11[1],
                normal_00[2] + normal_10[2] + normal_01[2] + normal_11[2],
            ];
            let cell_normal = normalize(normal_sum_cell).ok_or(PatchError::DegenerateCell {
                face: quad.face,
                side: quad.side,
                cell,
            })?;
            for (total, value) in total_area.iter_mut().zip(area_vector) {
                *total += value;
            }
            area_vectors.push(area_vector);
            cell_normals.push(cell_normal);
        }
    }
    let total_dot = dot(total_area, mean_normal);
    if !total_dot.is_finite() || total_dot == 0.0 {
        return Err(PatchError::DegeneratePatch {
            face: quad.face,
            side: quad.side,
        });
    }
    let orientation = if total_dot >= 0.0 { 1.0_f64 } else { -1.0_f64 };
    Ok(CellGeometry {
        cells_u,
        cells_v,
        area_vectors,
        cell_normals,
        orientation,
    })
}

/// Four points of one cell: `(p00, p10, p01, p11)`.
type CornerQuad = ([f64; 3], [f64; 3], [f64; 3], [f64; 3]);

/// Reads the four corner points of one cell with checked indexing.
fn cell_points(
    grid: &[[f64; 3]],
    nv: usize,
    i: usize,
    j: usize,
    quad: &QuadFace,
) -> Result<CornerQuad, PatchError> {
    let p00 = grid_point(grid, nv, i, j, quad)?;
    let p10 = grid_point(grid, nv, i + 1, j, quad)?;
    let p01 = grid_point(grid, nv, i, j + 1, quad)?;
    let p11 = grid_point(grid, nv, i + 1, j + 1, quad)?;
    Ok((p00, p10, p01, p11))
}

/// Reads one grid point with checked indexing.
fn grid_point(
    grid: &[[f64; 3]],
    nv: usize,
    i: usize,
    j: usize,
    quad: &QuadFace,
) -> Result<[f64; 3], PatchError> {
    let index = i.checked_mul(nv).and_then(|row| row.checked_add(j)).ok_or(
        PatchError::DegeneratePatch {
            face: quad.face,
            side: quad.side,
        },
    )?;
    grid.get(index).copied().ok_or(PatchError::DegeneratePatch {
        face: quad.face,
        side: quad.side,
    })
}

/// Reads the four corner normals of one cell with checked indexing.
fn cell_normals_at(
    normals: &[[f64; 3]],
    nv: usize,
    i: usize,
    j: usize,
    quad: &QuadFace,
) -> Result<CornerQuad, PatchError> {
    let n00 = normal_at(normals, nv, i, j, quad)?;
    let n10 = normal_at(normals, nv, i + 1, j, quad)?;
    let n01 = normal_at(normals, nv, i, j + 1, quad)?;
    let n11 = normal_at(normals, nv, i + 1, j + 1, quad)?;
    Ok((n00, n10, n01, n11))
}

/// Reads one normal with checked indexing.
fn normal_at(
    normals: &[[f64; 3]],
    nv: usize,
    i: usize,
    j: usize,
    quad: &QuadFace,
) -> Result<[f64; 3], PatchError> {
    let index = i.checked_mul(nv).and_then(|row| row.checked_add(j)).ok_or(
        PatchError::DegeneratePatch {
            face: quad.face,
            side: quad.side,
        },
    )?;
    normals
        .get(index)
        .copied()
        .ok_or(PatchError::DegeneratePatch {
            face: quad.face,
            side: quad.side,
        })
}

/// Computes the oriented cell area vector from two triangles.
fn cell_area_vector(
    corner_00: [f64; 3],
    corner_10: [f64; 3],
    corner_01: [f64; 3],
    corner_11: [f64; 3],
) -> [f64; 3] {
    let first = cross(sub(corner_10, corner_00), sub(corner_11, corner_00));
    let second = cross(sub(corner_11, corner_00), sub(corner_01, corner_00));
    [
        f64::midpoint(first[0], second[0]),
        f64::midpoint(first[1], second[1]),
        f64::midpoint(first[2], second[2]),
    ]
}

/// Minimum scaled Jacobian at the four corners of a cell, before applying the
/// patch orientation.
///
/// Each corner uses the two cyclic boundary edges in boundary order
/// `p00 -> p10 -> p11 -> p01 -> p00`, so a regular cell has the same raw sign
/// at all four corners.
fn cell_scaled_jacobian(corners: [[f64; 3]; 4], normals: [[f64; 3]; 4]) -> Option<f64> {
    let [corner_00, corner_10, corner_01, corner_11] = corners;
    let [normal_00, normal_10, normal_01, normal_11] = normals;
    let samples = [
        (corner_00, corner_10, corner_01, normal_00),
        (corner_10, corner_11, corner_00, normal_10),
        (corner_01, corner_00, corner_11, normal_01),
        (corner_11, corner_01, corner_10, normal_11),
    ];
    let mut minimum = f64::INFINITY;
    for (corner, next, previous, normal) in samples {
        let du = sub(next, corner);
        let dv = sub(previous, corner);
        let denominator = norm3(du) * norm3(dv);
        if !denominator.is_finite() || denominator <= 0.0 {
            return None;
        }
        let value = dot(cross(du, dv), normal) / denominator;
        if !value.is_finite() {
            return None;
        }
        minimum = minimum.min(value);
    }
    if minimum.is_finite() {
        Some(minimum)
    } else {
        None
    }
}

/// Returns whether all three coordinates are finite.
fn finite_point(point: [f64; 3]) -> bool {
    point.iter().all(|coordinate| coordinate.is_finite())
}

/// Vector subtraction.
fn sub(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

/// Dot product with a fixed summation order.
fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

/// Cross product.
fn cross(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [
        left[1] * right[2] - left[2] * right[1],
        left[2] * right[0] - left[0] * right[2],
        left[0] * right[1] - left[1] * right[0],
    ]
}

/// Overflow-safe Euclidean norm.
fn norm3(vector: [f64; 3]) -> f64 {
    vector[0].hypot(vector[1]).hypot(vector[2])
}

/// Normalises a finite non-zero vector, or returns `None` when degenerate.
fn normalize(vector: [f64; 3]) -> Option<[f64; 3]> {
    let norm = norm3(vector);
    if !norm.is_finite() || norm <= 0.0 {
        return None;
    }
    let result = [vector[0] / norm, vector[1] / norm, vector[2] / norm];
    if finite_point(result) {
        Some(result)
    } else {
        None
    }
}
