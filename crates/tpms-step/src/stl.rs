// SPDX-License-Identifier: Apache-2.0

//! Binary STL writer fed by `tpms_brep::tessellate_brep` (D-009, D-039).
//!
//! [`write_stl`] tessellates a validated B-rep at a user-visible chordal
//! tolerance and serializes the result as binary STL: an 80-byte deterministic
//! header, a little-endian `u32` triangle count and one 50-byte little-endian
//! record per triangle (normal, three vertices, zero attribute word). STL has
//! no unit metadata; coordinates are millimetres by convention. The preview
//! mesh is never an input.

use std::fmt;

use tpms_brep::{Brep, TessError, TessOptions, tessellate_brep};

/// Default chordal tolerance in millimetres (guide 41.4).
pub const DEFAULT_STL_TOLERANCE_MM: f64 = tpms_brep::DEFAULT_CHORDAL_TOLERANCE_MM;
/// Fixed 80-byte binary STL header text, space padded.
pub const STL_HEADER: &str = "TPMS Workbench binary STL (mm)";
/// Bytes in a binary STL header.
const HEADER_BYTES: usize = 80;
/// Bytes in the triangle count word.
const COUNT_BYTES: usize = 4;
/// Bytes in one binary STL triangle record.
const TRIANGLE_BYTES: usize = 50;

/// STL writing options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StlOptions {
    /// Maximum chordal deviation between the B-rep and its triangles, in
    /// millimetres; must be finite and positive.
    pub chordal_tolerance_mm: f64,
}

impl Default for StlOptions {
    fn default() -> Self {
        Self {
            chordal_tolerance_mm: DEFAULT_STL_TOLERANCE_MM,
        }
    }
}

/// Deterministic binary STL bytes and the tessellation statistics behind them.
#[derive(Debug, Clone, PartialEq)]
pub struct StlOutput {
    /// Complete binary STL file bytes.
    pub bytes: Vec<u8>,
    /// Number of triangles written.
    pub triangle_count: usize,
    /// Number of watertight shell meshes in the tessellation.
    pub shell_count: usize,
    /// Common edge subdivision count used by the tessellator.
    pub segments_per_edge: usize,
    /// Sampled chordal deviation the tessellator accepted, in millimetres.
    pub max_sampled_deviation_mm: f64,
    /// Requested chordal tolerance, in millimetres.
    pub chordal_tolerance_mm: f64,
    /// Signed volume enclosed by the outward-oriented shell meshes, in mm^3.
    pub signed_volume_mm3: f64,
}

/// Typed failures of the binary STL writer.
#[derive(Debug)]
pub enum StlError {
    /// The B-rep could not be tessellated.
    Tessellation(TessError),
    /// The triangle count does not fit the binary STL `u32` field.
    TooManyTriangles {
        /// Triangle count that overflowed.
        triangles: usize,
    },
    /// A tessellated vertex does not fit a finite `f32` coordinate.
    CoordinateOutOfRange {
        /// Global triangle index.
        triangle: usize,
        /// Rejected millimetre coordinate.
        vertex: [f64; 3],
    },
    /// A triangle has no usable normal (zero or non-finite length).
    DegenerateTriangle {
        /// Global triangle index.
        triangle: usize,
    },
}

impl fmt::Display for StlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tessellation(source) => write!(formatter, "tessellate B-rep for STL: {source}"),
            Self::TooManyTriangles { triangles } => write!(
                formatter,
                "STL triangle count {triangles} does not fit a 32-bit count"
            ),
            Self::CoordinateOutOfRange { triangle, vertex } => write!(
                formatter,
                "STL triangle {triangle} vertex [{}, {}, {}] does not fit a finite f32",
                vertex[0], vertex[1], vertex[2]
            ),
            Self::DegenerateTriangle { triangle } => {
                write!(formatter, "STL triangle {triangle} has no usable normal")
            }
        }
    }
}

impl std::error::Error for StlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tessellation(source) => Some(source),
            _ => None,
        }
    }
}

impl From<TessError> for StlError {
    fn from(error: TessError) -> Self {
        Self::Tessellation(error)
    }
}

/// Writes a validated B-rep as binary STL at the requested chordal tolerance.
///
/// Every shell mesh is watertight and outward oriented as verified by
/// [`tessellate_brep`]; facets are written in shell and triangle order with
/// unit normals and zero attribute words.
///
/// # Errors
///
/// Returns [`StlError::Tessellation`] for invalid tolerances or tessellation
/// failures, [`StlError::TooManyTriangles`] when the count exceeds `u32::MAX`,
/// [`StlError::CoordinateOutOfRange`] when a vertex is not a finite `f32` and
/// [`StlError::DegenerateTriangle`] when a triangle normal has no usable
/// direction.
pub fn write_stl(brep: &Brep, options: &StlOptions) -> Result<StlOutput, StlError> {
    let tess_options = TessOptions {
        chordal_tolerance_mm: options.chordal_tolerance_mm,
    };
    let tessellation = tessellate_brep(brep, &tess_options)?;
    let triangle_count = tessellation.triangle_count();
    let count = u32::try_from(triangle_count).map_err(|_| StlError::TooManyTriangles {
        triangles: triangle_count,
    })?;
    let capacity = HEADER_BYTES
        .saturating_add(COUNT_BYTES)
        .saturating_add(TRIANGLE_BYTES.saturating_mul(triangle_count));
    let mut bytes = Vec::with_capacity(capacity);
    push_header(&mut bytes);
    bytes.extend_from_slice(&count.to_le_bytes());
    let mut global_triangle = 0_usize;
    for mesh in &tessellation.shells {
        for triangle in &mesh.triangles {
            let mut corners = [[0.0_f32; 3]; 3];
            for (slot, &index) in triangle.iter().enumerate() {
                let point = usize::try_from(index)
                    .ok()
                    .and_then(|local| mesh.vertices.get(local));
                let Some(&point) = point else {
                    // `tessellate_brep` only emits in-range indices.
                    return Err(StlError::DegenerateTriangle {
                        triangle: global_triangle,
                    });
                };
                let rounded = [
                    finite_f32(point[0], global_triangle, point)?,
                    finite_f32(point[1], global_triangle, point)?,
                    finite_f32(point[2], global_triangle, point)?,
                ];
                if let Some(target) = corners.get_mut(slot) {
                    *target = rounded;
                }
            }
            let Some(&a) = corners.first() else {
                continue;
            };
            let Some(&b) = corners.get(1) else {
                continue;
            };
            let Some(&c) = corners.get(2) else {
                continue;
            };
            let normal = triangle_normal(a, b, c).ok_or(StlError::DegenerateTriangle {
                triangle: global_triangle,
            })?;
            for value in normal {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for corner in [a, b, c] {
                for value in corner {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
            bytes.extend_from_slice(&0_u16.to_le_bytes());
            global_triangle += 1;
        }
    }
    Ok(StlOutput {
        bytes,
        triangle_count,
        shell_count: tessellation.shell_count(),
        segments_per_edge: tessellation.segments_per_edge,
        max_sampled_deviation_mm: tessellation.max_sampled_deviation_mm,
        chordal_tolerance_mm: tessellation.chordal_tolerance_mm,
        signed_volume_mm3: tessellation.signed_volume_mm3(),
    })
}

fn push_header(bytes: &mut Vec<u8>) {
    let raw = STL_HEADER.as_bytes();
    let take = raw.len().min(HEADER_BYTES);
    if let Some(prefix) = raw.get(..take) {
        bytes.extend_from_slice(prefix);
    }
    for _ in take..HEADER_BYTES {
        bytes.push(b' ');
    }
}

fn finite_f32(value: f64, triangle: usize, vertex: [f64; 3]) -> Result<f32, StlError> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "binary STL stores IEEE-754 binary32 coordinates; the range is checked below"
    )]
    let rounded = value as f32;
    if rounded.is_finite() {
        Ok(rounded)
    } else {
        Err(StlError::CoordinateOutOfRange { triangle, vertex })
    }
}

fn triangle_normal(first: [f32; 3], second: [f32; 3], third: [f32; 3]) -> Option<[f32; 3]> {
    let edge_a = [
        second[0] - first[0],
        second[1] - first[1],
        second[2] - first[2],
    ];
    let edge_b = [
        third[0] - first[0],
        third[1] - first[1],
        third[2] - first[2],
    ];
    let cross = [
        f64::from(edge_a[1]) * f64::from(edge_b[2]) - f64::from(edge_a[2]) * f64::from(edge_b[1]),
        f64::from(edge_a[2]) * f64::from(edge_b[0]) - f64::from(edge_a[0]) * f64::from(edge_b[2]),
        f64::from(edge_a[0]) * f64::from(edge_b[1]) - f64::from(edge_a[1]) * f64::from(edge_b[0]),
    ];
    let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let normal = [cross[0] / length, cross[1] / length, cross[2] / length];
    let mut rounded = [0.0_f32; 3];
    for (slot, value) in rounded.iter_mut().zip(normal) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "binary STL stores IEEE-754 binary32 normals; non-finite normals are rejected"
        )]
        let cast = value as f32;
        if !cast.is_finite() {
            return None;
        }
        *slot = cast;
    }
    Some(rounded)
}
