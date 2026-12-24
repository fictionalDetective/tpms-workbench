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

/// Geometry attached to a [`Face`].
#[derive(Debug, Clone, PartialEq)]
pub enum FaceGeometry {
    /// Tensor-product B-spline surface approximating the level set.
    BSpline(BSplineSurface),
}

/// A topological face bounded by one closed simple edge loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Underlying surface geometry.
    pub geometry: FaceGeometry,
    /// `true` keeps the natural loop orientation, `false` reverses it.
    pub same_sense: bool,
    /// Closed boundary loop in traversal order.
    pub edges: Vec<EdgeUse>,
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
