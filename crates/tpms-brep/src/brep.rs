// SPDX-License-Identifier: Apache-2.0

//! B-rep entity records and the assembled skin container.

use tpms_fit::{BSplineCurve, BSplineSurface};
use tpms_trace::Cell;

/// A topological vertex with its exact finite-cell coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// Position in field coordinates; every coordinate must be finite.
    pub point: [f64; 3],
}

/// A directed-topology edge with a fitted B-spline curve.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Index of the start vertex in [`Brep::vertices`].
    pub start: usize,
    /// Index of the end vertex in [`Brep::vertices`].
    pub end: usize,
    /// Clamped unit-domain B-spline whose first and last controls equal the
    /// endpoint vertices bitwise.
    pub curve: BSplineCurve,
}

/// One directed use of an edge in a face boundary loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeUse {
    /// Index of the edge in [`Brep::edges`].
    pub edge: usize,
    /// `true` traverses `start -> end`; `false` traverses `end -> start`.
    pub forward: bool,
}

/// A planar face carrier with an explicit unit normal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// Any point on the plane; cap faces use a box-face corner at cell minima
    /// on the two free axes.
    pub origin: [f64; 3],
    /// Unit plane normal; finite and satisfying `abs(||normal|| - 1) <= 1e-9`
    /// when validated.
    pub normal: [f64; 3],
}

/// Geometry attached to a [`Face`].
#[derive(Debug, Clone, PartialEq)]
pub enum FaceGeometry {
    /// Tensor-product B-spline surface approximating the level set.
    BSpline(BSplineSurface),
    /// Exact planar cap face with an explicit unit normal.
    Plane(Plane),
}

/// A topological face bounded by one closed outer loop and zero or more
/// closed inner (hole) loops.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Underlying surface geometry.
    pub geometry: FaceGeometry,
    /// `true` keeps the natural loop orientation, `false` reverses it.
    pub same_sense: bool,
    /// Closed outer boundary loop in traversal order.
    pub outer: Vec<EdgeUse>,
    /// Closed inner (hole) loops in traversal order; must be empty on
    /// B-spline faces and on every skin face.
    pub inner: Vec<Vec<EdgeUse>>,
}

/// A connected set of face indices forming a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    /// Indices into [`Brep::faces`], in ascending order.
    pub faces: Vec<usize>,
}

/// A boundary representation with finite-cell geometry and explicit topology.
#[derive(Debug, Clone, PartialEq)]
pub struct Brep {
    /// All vertex records.
    pub vertices: Vec<Vertex>,
    /// All edge records.
    pub edges: Vec<Edge>,
    /// All face records.
    pub faces: Vec<Face>,
    /// Shell groupings covering every face exactly once for closed models.
    pub shells: Vec<Shell>,
}

/// Which side of the sheet offset the assembled skin represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinSide {
    /// Lower skin `f = c - t`; the split loop order is kept.
    Minus,
    /// Upper skin `f = c + t`; every face loop is reversed.
    Plus,
}

/// One stored half of a traced layout edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Half {
    /// Half from the stored curve midpoint back to its start vertex.
    Start,
    /// Half from the stored curve midpoint to its end vertex.
    End,
}

/// Periodic vertex class recorded by canonical skin assembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum VertexClass {
    /// Split-face centre, unique to one layout face.
    FaceCentre {
        /// Owning split-face index.
        face: usize,
    },
    /// Midpoint orbit of one layout edge.
    EdgeMidpoint {
        /// Index into the layout edge list.
        edge: usize,
    },
    /// Layout-vertex orbit.
    LayoutVertex {
        /// Index into the layout vertex list.
        vertex: usize,
    },
}

/// Periodic edge class recorded by canonical skin assembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EdgeClass {
    /// Interior curve of one split face, unique on the torus.
    Interior {
        /// Owning split-face index.
        face: usize,
        /// Side index of the owning face.
        side: usize,
    },
    /// Lattice orbit of one stored half of a layout edge.
    BoundaryHalf {
        /// Index into the layout edge list.
        edge: usize,
        /// Which stored half of the edge.
        half: Half,
    },
}

/// A fitted finite-cell skin with periodic-class metadata for validation.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinAssembly {
    /// Finite-cell B-rep; outer boundary edge copies are kept distinct.
    pub brep: Brep,
    /// Offset side used for face orientation.
    pub side: SkinSide,
    /// Periodic cell in which the skin was assembled.
    pub cell: Cell,
    /// Common B-spline degree across every edge and surface.
    pub degree: usize,
    /// Common control-point count per edge direction at the accepted step.
    pub control_points: usize,
    /// Largest accepted dense geometric error estimate over all faces.
    pub max_error: f64,
    /// Periodic vertex class of each finite vertex, aligned with `brep.vertices`.
    pub(crate) vertex_classes: Vec<VertexClass>,
    /// Periodic edge class of each finite edge, aligned with `brep.edges`.
    pub(crate) edge_classes: Vec<EdgeClass>,
}

/// A closed finite-cell sheet solid `abs(f - c) <= t` with both skins and
/// planar box-face caps.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetAssembly {
    /// Closed finite-cell B-rep: Minus skin, Plus skin, box-edge segment edges
    /// and planar cap faces.
    pub brep: Brep,
    /// Periodic cell shared by both skins and every cap plane.
    pub cell: Cell,
    /// Sheet centre level `c` in `f(p) = c`.
    pub level: f64,
    /// Half-thickness `t > 0` of the sheet cell.
    pub thickness: f64,
    /// Common requested B-spline degree of both skins.
    pub degree: usize,
    /// Accepted common control-point count of the Minus skin.
    pub minus_control_points: usize,
    /// Accepted common control-point count of the Plus skin.
    pub plus_control_points: usize,
    /// Largest accepted dense error estimate of the Minus skin.
    pub minus_max_error: f64,
    /// Largest accepted dense error estimate of the Plus skin.
    pub plus_max_error: f64,
    /// Number of planar cap faces appended after the two skins.
    pub cap_faces: usize,
    /// Number of straight box-edge segment edges appended after the skins.
    pub box_edge_segments: usize,
}
