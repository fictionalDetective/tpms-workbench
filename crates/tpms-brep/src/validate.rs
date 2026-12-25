// SPDX-License-Identifier: Apache-2.0

//! Euclidean and periodic topology validation for assembled B-reps (D-026).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tpms_fit::{FitError, SplineError};
use tpms_trace::{Cell, LayoutValidationError, PatchError};

use crate::brep::{
    Brep, EdgeClass, EdgeUse, Face, FaceGeometry, Plane, SkinAssembly, SkinSide, VertexClass,
};
use crate::planar;

const LATTICE_TOLERANCE_FACTOR: f64 = 1e-6;

/// Which endpoint of an edge a message or failure refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeEndpoint {
    /// The edge's stored `start` vertex and first B-spline control point.
    Start,
    /// The edge's stored `end` vertex and last B-spline control point.
    End,
}

impl EdgeEndpoint {
    fn label(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }
}

/// One finite boundary edge copy in an assembled skin.
///
/// Boundary copies are the open edges of the finite-cell skin that P1-18 caps
/// attach to; a shared midplane edge with two finite uses is not listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryEdge {
    /// Index of the finite edge in [`Brep::edges`].
    pub edge: usize,
    /// Index of the edge's start vertex in [`Brep::vertices`].
    pub start: usize,
    /// Index of the edge's end vertex in [`Brep::vertices`].
    pub end: usize,
    /// Index of the single face that uses this boundary copy.
    pub face: usize,
    /// `true` when that face traverses the edge `start -> end`.
    pub forward: bool,
}

/// Euclidean topology counts for one shell of a validated [`Brep`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrepShellReport {
    /// Index of the shell in [`Brep::shells`].
    pub shell: usize,
    /// Number of distinct vertices referenced by the shell's faces.
    pub vertices: usize,
    /// Number of distinct edges used by the shell's faces.
    pub edges: usize,
    /// Number of faces in the shell.
    pub faces: usize,
    /// Euler characteristic `V - E + F` of the shell.
    pub euler_characteristic: i64,
    /// Orientable genus `(2 - chi) / 2` of the shell.
    pub genus: usize,
}

/// Topology summary returned by [`validate_brep`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrepReport {
    /// Total number of vertices in [`Brep::vertices`].
    pub vertices: usize,
    /// Total number of edges in [`Brep::edges`].
    pub edges: usize,
    /// Total number of faces in [`Brep::faces`].
    pub faces: usize,
    /// Per-shell counts in shell order.
    pub shells: Vec<BrepShellReport>,
    /// Sum of the shell Euler characteristics.
    pub euler_characteristic: i64,
    /// Sum of the shell genera.
    pub genus: usize,
}

/// Periodic topology counts for one connected skin component on the cell torus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinComponentReport {
    /// Number of finite faces in the component.
    pub faces: usize,
    /// Number of periodic vertex classes in the component.
    pub vertices: usize,
    /// Number of periodic edge classes in the component.
    pub edges: usize,
    /// Periodic Euler characteristic `V - E + F` of the component.
    pub euler_characteristic: i64,
    /// Orientable genus `(2 - chi) / 2` of the periodic component.
    pub genus: usize,
    /// Number of finite boundary edge copies belonging to the component.
    pub boundary_edges: usize,
}

/// Topology summary returned by [`validate_skin_assembly`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinReport {
    /// Total number of finite vertices in [`Brep::vertices`].
    pub vertices: usize,
    /// Total number of finite edges in [`Brep::edges`].
    pub edges: usize,
    /// Total number of faces in [`Brep::faces`].
    pub faces: usize,
    /// Number of finite Euclidean shells in [`Brep::shells`].
    pub shells: usize,
    /// Finite boundary edge ledger sorted by edge index; empty for a capped
    /// closed skin.
    pub boundary_edges: Vec<BoundaryEdge>,
    /// Periodic components in ascending lowest-face order.
    pub components: Vec<SkinComponentReport>,
    /// Number of distinct periodic vertex classes.
    pub vertex_classes: usize,
    /// Number of distinct periodic edge classes.
    pub edge_classes: usize,
    /// Sum of the periodic component Euler characteristics.
    pub euler_characteristic: i64,
    /// Sum of the periodic component genera.
    pub genus: usize,
}

/// Typed failures of skin assembly and both topology validators.
#[derive(Debug, Clone, PartialEq)]
pub enum BrepError {
    /// The layout cell bounds are not a finite non-empty periodic cell.
    InvalidCell,
    /// A checked size or index calculation overflowed.
    IndexOverflow,
    /// A lattice shift is outside the supported signed 32-bit range.
    LatticeOverflow,
    /// The traced layout failed [`tpms_trace::validate_layout`].
    Layout(LayoutValidationError),
    /// A stored layout edge curve is non-finite, degenerate, or detached from
    /// its endpoint vertices modulo the cell period.
    InvalidLayoutEdge {
        /// Index of the rejected layout edge.
        edge: usize,
    },
    /// A split face cannot be shifted into its layout sub-box on an axis.
    SubBoxMismatch {
        /// Index of the split face.
        face: usize,
        /// Zero-based axis index (`0 = x`, `1 = y`, `2 = z`).
        axis: usize,
    },
    /// A [`tpms_trace::SplitLayout`] array has the wrong length or face side
    /// count.
    InvalidSplit {
        /// Name of the rejected structural part.
        part: &'static str,
        /// Expected count.
        expected: usize,
        /// Supplied count.
        actual: usize,
    },
    /// A split face's centre, midpoints, or side arrays are invalid.
    SplitFaceMismatch {
        /// Index of the rejected split face.
        face: usize,
    },
    /// A split interior curve is invalid, duplicated, or mismatched with its
    /// face and side.
    SplitInteriorMismatch {
        /// Index of the rejected interior curve.
        interior: usize,
    },
    /// A split quad is invalid, duplicated, or mismatched with its face and
    /// side.
    SplitQuadMismatch {
        /// Index of the rejected quad.
        quad: usize,
    },
    /// Patch sampling failed for one canonical quad.
    PatchSample {
        /// Index of the owning split face.
        face: usize,
        /// Side index of the owning face.
        side: usize,
        /// Underlying sampler failure.
        source: PatchError,
    },
    /// Fixed-knot fitting failed for one canonical edge.
    EdgeFit {
        /// Index of the canonical edge.
        edge: usize,
        /// Underlying fitting failure.
        source: FitError,
    },
    /// Fixed-boundary patch fitting failed for one canonical quad.
    PatchFit {
        /// Index of the owning split face.
        face: usize,
        /// Side index of the owning face.
        side: usize,
        /// Underlying fitting failure.
        source: FitError,
    },
    /// Dense geometric error estimation failed for one canonical quad.
    PatchEstimate {
        /// Index of the owning split face.
        face: usize,
        /// Side index of the owning face.
        side: usize,
        /// Underlying estimator failure.
        source: FitError,
    },
    /// Fit options were rejected by the fitting crate.
    Fit(FitError),
    /// The control-point budget was exhausted before every face reached the
    /// requested tolerance.
    ToleranceNotMet {
        /// Last control-point count attempted on every edge direction.
        control_points: usize,
        /// Largest dense geometric error over all faces at that count.
        max_error: f64,
        /// Face with that largest error.
        face: usize,
        /// Requested tolerance.
        tolerance: f64,
    },
    /// Internal canonical topology invariants disagree.
    TopologyMismatch,
    /// Canonical edges of one quad do not meet at the expected corner IDs.
    InconsistentFaceLoop {
        /// Index of the split face.
        face: usize,
    },
    /// Consecutive darts of a split face do not join within lattice
    /// tolerance.
    FaceFrameMismatch {
        /// Index of the split face.
        face: usize,
    },
    /// The requested sheet half-thickness is non-finite, non-positive, or
    /// pushes an offset level out of finite range.
    InvalidThickness,
    /// The sheet centre level is not finite.
    InvalidLevel,
    /// The two skin splits do not use the same layout cell.
    CellMismatch,
    /// A finite boundary edge lies on zero or more than one box-face plane.
    CapBoundaryNotOnPlane {
        /// Merged edge index in the sheet B-rep.
        edge: usize,
    },
    /// A finite boundary vertex lies on no box-face plane or is ambiguous.
    CapBoundaryVertex {
        /// Merged vertex index in the sheet B-rep.
        vertex: usize,
    },
    /// Two distinct box-edge events are coincident within tolerance.
    CapEventCollision,
    /// Field evaluation failed while classifying a box-edge solid interval.
    CapFieldEval,
    /// Construction of a straight box-edge segment B-spline failed.
    CapCurveBuild {
        /// Underlying B-spline construction failure.
        source: SplineError,
    },
    /// A planar cap edge curve failed evaluation during loop sampling.
    CapCurveEval {
        /// Merged edge index whose curve failed.
        edge: usize,
        /// Underlying B-spline evaluation failure.
        source: SplineError,
    },
    /// A box-face cap graph has a node whose incoming/outgoing count is not 1.
    CapLoopInconsistent {
        /// Zero-based box-face axis.
        axis: usize,
        /// Zero-based box-face side (`0 = min`, `1 = max`).
        side: usize,
        /// Merged vertex index of the inconsistent node.
        node: usize,
    },
    /// A cap loop has non-finite or degenerate sampled area.
    CapLoopDegenerate {
        /// Zero-based box-face axis.
        axis: usize,
        /// Zero-based box-face side.
        side: usize,
    },
    /// No outer cap loop contains a hole loop.
    CapHoleUncontained {
        /// Zero-based box-face axis.
        axis: usize,
        /// Zero-based box-face side.
        side: usize,
    },
    /// The B-rep has no vertices, edges, or faces.
    EmptyBrep,
    /// A vertex coordinate is not finite.
    NonFiniteVertex {
        /// Index of the rejected vertex.
        vertex: usize,
    },
    /// A vertex is not referenced by any edge.
    UnusedVertex {
        /// Index of the unused vertex.
        vertex: usize,
    },
    /// An edge endpoint references a missing vertex.
    EdgeEndpointOutOfRange {
        /// Index of the rejected edge.
        edge: usize,
        /// Which endpoint is invalid.
        endpoint: EdgeEndpoint,
        /// Missing vertex index.
        vertex: usize,
    },
    /// An edge starts and ends at the same vertex.
    EdgeSelfLoop {
        /// Index of the rejected edge.
        edge: usize,
    },
    /// An edge B-spline endpoint disagrees bitwise with its vertex.
    EdgeEndpointMismatch {
        /// Index of the rejected edge.
        edge: usize,
        /// Which endpoint disagrees.
        endpoint: EdgeEndpoint,
    },
    /// An edge B-spline has a non-finite control point.
    NonFiniteEdgeCurve {
        /// Index of the rejected edge.
        edge: usize,
    },
    /// A face geometry has non-finite data (B-spline control point or plane
    /// origin/normal).
    NonFiniteFaceGeometry {
        /// Index of the rejected face.
        face: usize,
    },
    /// A planar face normal is zero, non-finite, or not unit length within
    /// `1e-9`.
    InvalidPlaneNormal {
        /// Index of the rejected face.
        face: usize,
    },
    /// A vertex referenced by a planar face is off the face plane.
    FaceVertexOffPlane {
        /// Index of the rejected face.
        face: usize,
        /// Index of the off-plane vertex.
        vertex: usize,
    },
    /// An edge control point used by a planar face is off the face plane.
    FaceEdgeOffPlane {
        /// Index of the rejected face.
        face: usize,
        /// Index of the off-plane edge.
        edge: usize,
    },
    /// A planar face loop has non-finite or degenerate sampled area.
    DegeneratePlanarLoop {
        /// Index of the rejected face.
        face: usize,
        /// Loop index: `0` is the outer loop, `1..` are inner loops.
        loop_index: usize,
    },
    /// A planar face outer loop is not positive or an inner loop is not
    /// negative around the outward normal.
    PlanarLoopOrientation {
        /// Index of the rejected face.
        face: usize,
        /// Loop index: `0` is the outer loop, `1..` are inner loops.
        loop_index: usize,
    },
    /// A planar inner loop does not lie inside the outer loop.
    PlanarHoleNotContained {
        /// Index of the rejected face.
        face: usize,
        /// Loop index of the uncontained inner loop (`1..`).
        loop_index: usize,
    },
    /// A B-spline face has one or more inner loops.
    InnerLoopsOnSplineFace {
        /// Index of the rejected face.
        face: usize,
    },
    /// A face loop references an edge outside the edge list.
    InvalidFaceEdge {
        /// Index of the rejected face.
        face: usize,
        /// Zero-based position in the face loop.
        position: usize,
        /// Missing edge index.
        edge: usize,
    },
    /// A face loop has fewer than the minimum edge uses (3 for B-spline faces,
    /// 2 for planar faces).
    DegenerateFaceLoop {
        /// Index of the rejected face.
        face: usize,
        /// Number of edge uses in the loop.
        uses: usize,
    },
    /// Consecutive edge uses of a face loop do not connect head to tail.
    OpenFaceLoop {
        /// Index of the rejected face.
        face: usize,
        /// Position of the edge use whose start differs from its predecessor's
        /// end.
        position: usize,
    },
    /// A face loop uses the same edge more than once.
    DuplicateFaceEdge {
        /// Index of the rejected face.
        face: usize,
        /// Repeated edge index.
        edge: usize,
    },
    /// A face loop visits the same vertex more than once.
    RepeatedFaceVertex {
        /// Index of the rejected face.
        face: usize,
        /// Repeated vertex index.
        vertex: usize,
    },
    /// A shell contains no faces.
    EmptyShell {
        /// Index of the rejected shell.
        shell: usize,
    },
    /// A shell references a face outside the face list.
    ShellFaceOutOfRange {
        /// Index of the rejected shell.
        shell: usize,
        /// Missing face index.
        face: usize,
    },
    /// A shell's face indices are not strictly ascending.
    ShellFaceOrder {
        /// Index of the rejected shell.
        shell: usize,
    },
    /// A face does not belong to exactly one shell.
    FaceShellCount {
        /// Index of the face.
        face: usize,
        /// Number of shells that contain it.
        count: usize,
    },
    /// The faces of a shell are not connected through shared edges.
    ShellDisconnected {
        /// Index of the rejected shell.
        shell: usize,
    },
    /// An edge has an invalid number of face uses.
    EdgeUseCount {
        /// Index of the edge.
        edge: usize,
        /// Observed number of uses.
        uses: usize,
    },
    /// An edge with two uses has both in the same direction.
    EdgeOrientation {
        /// Index of the edge.
        edge: usize,
    },
    /// The two uses of an edge belong to faces in different shells.
    EdgeSpansShells {
        /// Index of the edge.
        edge: usize,
    },
    /// A shell has an odd or greater-than-two Euler characteristic.
    ShellEulerCharacteristic {
        /// Index of the shell.
        shell: usize,
        /// Computed Euler characteristic.
        euler_characteristic: i64,
    },
    /// A periodic class array has the wrong length.
    ClassLengthMismatch {
        /// Name of the rejected class array.
        part: &'static str,
        /// Expected length.
        expected: usize,
        /// Supplied length.
        actual: usize,
    },
    /// A face orientation tag disagrees with the assembly side.
    OrientationMismatch {
        /// Index of the rejected face.
        face: usize,
    },
    /// Two finite vertices of one periodic class are not lattice images.
    PeriodicVertexMismatch {
        /// Index of the rejected vertex.
        vertex: usize,
    },
    /// A finite edge disagrees with the endpoint classes of its periodic edge
    /// class.
    PeriodicEdgeMismatch {
        /// Index of the rejected edge.
        edge: usize,
    },
    /// A periodic edge class does not have exactly two face uses.
    PeriodicEdgeUseCount {
        /// Representative (lowest-index) finite edge of the class.
        edge: usize,
        /// Observed use count across all finite copies.
        uses: usize,
    },
    /// A periodic edge class's two uses are in the same direction.
    PeriodicEdgeOrientation {
        /// Representative (lowest-index) finite edge of the class.
        edge: usize,
    },
    /// A periodic component has an odd or greater-than-two Euler
    /// characteristic.
    ComponentEulerCharacteristic {
        /// Index of the periodic component.
        component: usize,
        /// Computed Euler characteristic.
        euler_characteristic: i64,
    },
}

impl fmt::Display for BrepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(result) = fmt_assembly(self, f) {
            return result;
        }
        if let Some(result) = fmt_topology(self, f) {
            return result;
        }
        if let Some(result) = fmt_cap(self, f) {
            return result;
        }
        if let Some(result) = fmt_planar(self, f) {
            return result;
        }
        fmt_skin(self, f).unwrap_or_else(|| f.write_str("unclassified B-rep error"))
    }
}

fn fmt_assembly(error: &BrepError, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
    Some(match error {
        BrepError::InvalidCell => f.write_str("invalid layout cell"),
        BrepError::IndexOverflow => f.write_str("index or count overflow"),
        BrepError::LatticeOverflow => f.write_str("lattice shift overflow"),
        BrepError::Layout(source) => write!(f, "invalid layout: {source}"),
        BrepError::InvalidLayoutEdge { edge } => {
            write!(
                f,
                "invalid layout edge {edge}: non-finite, degenerate, or detached"
            )
        }
        BrepError::SubBoxMismatch { face, axis } => {
            write!(
                f,
                "split face {face} does not lie in its sub-box on axis {axis}"
            )
        }
        BrepError::InvalidSplit {
            part,
            expected,
            actual,
        } => write!(f, "invalid split {part}: expected {expected}, got {actual}"),
        BrepError::SplitFaceMismatch { face } => {
            write!(f, "split face {face} does not match its layout face")
        }
        BrepError::SplitInteriorMismatch { interior } => {
            write!(
                f,
                "split interior curve {interior} is invalid or duplicated"
            )
        }
        BrepError::SplitQuadMismatch { quad } => {
            write!(f, "split quad {quad} is invalid or duplicated")
        }
        BrepError::PatchSample { face, side, source } => {
            write!(
                f,
                "patch sampling failed for face {face} side {side}: {source}"
            )
        }
        BrepError::EdgeFit { edge, source } => {
            write!(
                f,
                "edge curve fit failed for canonical edge {edge}: {source}"
            )
        }
        BrepError::PatchFit { face, side, source } => {
            write!(f, "patch fit failed for face {face} side {side}: {source}")
        }
        BrepError::PatchEstimate { face, side, source } => {
            write!(
                f,
                "patch error estimation failed for face {face} side {side}: {source}"
            )
        }
        BrepError::Fit(source) => write!(f, "invalid fit options or fit failure: {source}"),
        BrepError::ToleranceNotMet {
            control_points,
            max_error,
            face,
            tolerance,
        } => write!(
            f,
            "skin fit tolerance {tolerance:e} not met: max error {max_error:e} at face {face} with {control_points} control points"
        ),
        BrepError::TopologyMismatch => f.write_str("inconsistent canonical topology"),
        BrepError::InconsistentFaceLoop { face } => {
            write!(
                f,
                "inconsistent canonical corner cycle on split face {face}"
            )
        }
        BrepError::FaceFrameMismatch { face } => {
            write!(
                f,
                "split face {face} darts do not join within lattice tolerance"
            )
        }
        _ => return None,
    })
}

fn fmt_cap(error: &BrepError, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
    Some(match error {
        BrepError::InvalidThickness => {
            f.write_str("sheet thickness must be finite, positive and have finite offsets")
        }
        BrepError::InvalidLevel => f.write_str("sheet centre level must be finite"),
        BrepError::CellMismatch => f.write_str("skin splits use different layout cells"),
        BrepError::CapBoundaryNotOnPlane { edge } => {
            write!(
                f,
                "boundary edge {edge} does not lie on exactly one box face"
            )
        }
        BrepError::CapBoundaryVertex { vertex } => {
            write!(f, "boundary vertex {vertex} does not lie on a box face")
        }
        BrepError::CapEventCollision => {
            f.write_str("two distinct box-edge events coincide within tolerance")
        }
        BrepError::CapFieldEval => {
            f.write_str("field evaluation failed while classifying a box-edge interval")
        }
        BrepError::CapCurveBuild { source } => {
            write!(f, "box-edge segment B-spline construction failed: {source}")
        }
        BrepError::CapCurveEval { edge, source } => {
            write!(f, "cap curve {edge} evaluation failed: {source}")
        }
        BrepError::CapLoopInconsistent { axis, side, node } => {
            write!(
                f,
                "cap graph on axis {axis} side {side} is inconsistent at node {node}"
            )
        }
        BrepError::CapLoopDegenerate { axis, side } => {
            write!(f, "cap loop on axis {axis} side {side} is degenerate")
        }
        BrepError::CapHoleUncontained { axis, side } => {
            write!(
                f,
                "cap hole on axis {axis} side {side} lies in no outer loop"
            )
        }
        _ => return None,
    })
}

fn fmt_topology(error: &BrepError, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
    Some(match error {
        BrepError::EmptyBrep => f.write_str("B-rep has no vertices, edges, or faces"),
        BrepError::NonFiniteVertex { vertex } => {
            write!(f, "vertex {vertex} has a non-finite coordinate")
        }
        BrepError::UnusedVertex { vertex } => write!(f, "vertex {vertex} is not used by any edge"),
        BrepError::EdgeEndpointOutOfRange {
            edge,
            endpoint,
            vertex,
        } => write!(
            f,
            "edge {edge} {} endpoint vertex {vertex} is out of range",
            endpoint.label()
        ),
        BrepError::EdgeSelfLoop { edge } => {
            write!(f, "edge {edge} starts and ends at the same vertex")
        }
        BrepError::EdgeEndpointMismatch { edge, endpoint } => write!(
            f,
            "edge {edge} B-spline does not match its {} vertex bitwise",
            endpoint.label()
        ),
        BrepError::NonFiniteEdgeCurve { edge } => {
            write!(f, "edge {edge} curve has a non-finite control point")
        }
        BrepError::InvalidFaceEdge {
            face,
            position,
            edge,
        } => write!(
            f,
            "face {face} edge use {position} references edge {edge} out of range"
        ),
        BrepError::DegenerateFaceLoop { face, uses } => write!(
            f,
            "face {face} loop has {uses} edge uses; fewer than the required minimum"
        ),
        BrepError::OpenFaceLoop { face, position } => {
            write!(f, "face {face} loop is open at edge use {position}")
        }
        BrepError::DuplicateFaceEdge { face, edge } => {
            write!(f, "face {face} loop uses edge {edge} more than once")
        }
        BrepError::RepeatedFaceVertex { face, vertex } => {
            write!(f, "face {face} loop visits vertex {vertex} more than once")
        }
        BrepError::EmptyShell { shell } => write!(f, "shell {shell} contains no faces"),
        BrepError::ShellFaceOutOfRange { shell, face } => {
            write!(f, "shell {shell} references face {face} out of range")
        }
        BrepError::ShellFaceOrder { shell } => {
            write!(f, "shell {shell} face indices are not strictly ascending")
        }
        BrepError::FaceShellCount { face, count } => {
            write!(
                f,
                "face {face} belongs to {count} shells; exactly 1 is required"
            )
        }
        BrepError::ShellDisconnected { shell } => {
            write!(
                f,
                "shell {shell} faces are not connected through shared edges"
            )
        }
        BrepError::EdgeUseCount { edge, uses } => write!(
            f,
            "edge {edge} has {uses} face uses; expected 2 for a closed shell or 1 or 2 for a skin"
        ),
        BrepError::EdgeOrientation { edge } => {
            write!(f, "edge {edge} is not used once in each direction")
        }
        BrepError::EdgeSpansShells { edge } => {
            write!(f, "edge {edge} is shared by faces in different shells")
        }
        BrepError::ShellEulerCharacteristic {
            shell,
            euler_characteristic,
        } => write!(
            f,
            "shell {shell} has invalid Euler characteristic {euler_characteristic}"
        ),
        _ => return None,
    })
}

fn fmt_planar(error: &BrepError, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
    Some(match error {
        BrepError::NonFiniteFaceGeometry { face } => {
            write!(f, "face {face} geometry has non-finite data")
        }
        BrepError::InvalidPlaneNormal { face } => {
            write!(f, "face {face} plane normal is not a finite unit vector")
        }
        BrepError::FaceVertexOffPlane { face, vertex } => {
            write!(f, "face {face} vertex {vertex} is off the face plane")
        }
        BrepError::FaceEdgeOffPlane { face, edge } => {
            write!(
                f,
                "face {face} edge {edge} has a control point off the face plane"
            )
        }
        BrepError::DegeneratePlanarLoop { face, loop_index } => {
            write!(
                f,
                "face {face} loop {loop_index} has zero or degenerate area"
            )
        }
        BrepError::PlanarLoopOrientation { face, loop_index } => {
            write!(
                f,
                "face {face} loop {loop_index} has the wrong planar orientation"
            )
        }
        BrepError::PlanarHoleNotContained { face, loop_index } => {
            write!(
                f,
                "face {face} inner loop {loop_index} is not contained in the outer loop"
            )
        }
        BrepError::InnerLoopsOnSplineFace { face } => {
            write!(f, "face {face} is a B-spline face with inner loops")
        }
        _ => return None,
    })
}

fn fmt_skin(error: &BrepError, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
    Some(match error {
        BrepError::ClassLengthMismatch {
            part,
            expected,
            actual,
        } => write!(f, "assembly {part}: expected {expected}, got {actual}"),
        BrepError::OrientationMismatch { face } => {
            write!(
                f,
                "face {face} orientation tag disagrees with the assembly side"
            )
        }
        BrepError::PeriodicVertexMismatch { vertex } => write!(
            f,
            "vertex {vertex} is not a lattice image of its periodic class representative"
        ),
        BrepError::PeriodicEdgeMismatch { edge } => {
            write!(
                f,
                "edge {edge} endpoints disagree with its periodic edge class"
            )
        }
        BrepError::PeriodicEdgeUseCount { edge, uses } => write!(
            f,
            "periodic edge class of edge {edge} has {uses} uses; expected 2"
        ),
        BrepError::PeriodicEdgeOrientation { edge } => write!(
            f,
            "periodic edge class of edge {edge} is not used once in each direction"
        ),
        BrepError::ComponentEulerCharacteristic {
            component,
            euler_characteristic,
        } => write!(
            f,
            "periodic component {component} has invalid Euler characteristic {euler_characteristic}"
        ),
        _ => return None,
    })
}
impl std::error::Error for BrepError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Layout(source) => Some(source),
            Self::PatchSample { source, .. } => Some(source),
            Self::EdgeFit { source, .. }
            | Self::PatchFit { source, .. }
            | Self::PatchEstimate { source, .. }
            | Self::Fit(source) => Some(source),
            Self::CapCurveBuild { source } | Self::CapCurveEval { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FaceUse {
    edge: usize,
    forward: bool,
    start: usize,
    end: usize,
}

/// Validates one Euclidean closed B-rep and reports per-shell topology.
///
/// Checks in order: non-empty arrays, finite vertices, valid edge endpoints
/// with bitwise B-spline endpoint agreement, every vertex used, finite face
/// geometry, closed simple face loops (outer and inner), planar face
/// planarity/orientation/containment, shell ordering/coverage/connectedness,
/// exactly two opposite edge uses within one shell, and per-shell even Euler
/// characteristic `<= 2` with genus `(2 - chi) / 2`.
///
/// # Errors
///
/// Returns the first typed [`BrepError`] encountered. This validator checks
/// topology and endpoint geometry only; it does not verify that B-spline
/// interiors lie on a level set.
pub fn validate_brep(brep: &Brep) -> Result<BrepReport, BrepError> {
    let face_uses = validate_structure(brep)?;
    let face_shell = validate_shells(brep, &face_uses)?;
    let mut edge_uses: Vec<Vec<(usize, bool)>> = vec![Vec::new(); brep.edges.len()];
    for (face, uses) in face_uses.iter().enumerate() {
        for used in uses {
            edge_uses
                .get_mut(used.edge)
                .ok_or(BrepError::TopologyMismatch)?
                .push((face, used.forward));
        }
    }
    for (edge, uses) in edge_uses.iter().enumerate() {
        if uses.len() != 2 {
            return Err(BrepError::EdgeUseCount {
                edge,
                uses: uses.len(),
            });
        }
        let Some(&(first_face, first_forward)) = uses.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let Some(&(second_face, second_forward)) = uses.get(1) else {
            return Err(BrepError::TopologyMismatch);
        };
        if first_forward == second_forward {
            return Err(BrepError::EdgeOrientation { edge });
        }
        let first_shell = face_shell
            .get(first_face)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let second_shell = face_shell
            .get(second_face)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        if first_shell != second_shell {
            return Err(BrepError::EdgeSpansShells { edge });
        }
    }
    let mut shells = Vec::with_capacity(brep.shells.len());
    let mut total_chi = 0_i64;
    let mut total_genus = 0_usize;
    for (shell_index, shell) in brep.shells.iter().enumerate() {
        let mut vertices = BTreeSet::new();
        let mut edges = BTreeSet::new();
        for &face in &shell.faces {
            let uses = face_uses.get(face).ok_or(BrepError::TopologyMismatch)?;
            for used in uses {
                edges.insert(used.edge);
                vertices.insert(used.start);
                vertices.insert(used.end);
            }
        }
        let chi = euler(
            count_i64(vertices.len())?,
            count_i64(edges.len())?,
            count_i64(shell.faces.len())?,
        )?;
        let genus = shell_genus(shell_index, chi)?;
        shells.push(BrepShellReport {
            shell: shell_index,
            vertices: vertices.len(),
            edges: edges.len(),
            faces: shell.faces.len(),
            euler_characteristic: chi,
            genus,
        });
        total_chi = total_chi.checked_add(chi).ok_or(BrepError::IndexOverflow)?;
        total_genus = total_genus
            .checked_add(genus)
            .ok_or(BrepError::IndexOverflow)?;
    }
    Ok(BrepReport {
        vertices: brep.vertices.len(),
        edges: brep.edges.len(),
        faces: brep.faces.len(),
        shells,
        euler_characteristic: total_chi,
        genus: total_genus,
    })
}

/// Validates one assembled skin as a closed oriented surface modulo the cell
/// torus and reports its finite boundary ledger and periodic topology.
///
/// Finite structural integrity uses the same checks as [`validate_brep`]
/// except that a finite edge may have one face use (a boundary copy) or two
/// opposite uses. Every periodic edge class must have exactly two uses across
/// all its finite copies in opposite directions; periodic components are
/// obtained by gluing faces through periodic edge classes, and each must have
/// even Euler characteristic `<= 2` with genus `(2 - chi) / 2`.
///
/// # Errors
///
/// Returns the first typed [`BrepError`] encountered, including
/// [`BrepError::OrientationMismatch`], periodic class inconsistencies, and
/// [`BrepError::ComponentEulerCharacteristic`].
pub fn validate_skin_assembly(assembly: &SkinAssembly) -> Result<SkinReport, BrepError> {
    let brep = &assembly.brep;
    let face_uses = validate_structure(brep)?;
    validate_shells(brep, &face_uses)?;
    let period = cell_period(assembly.cell)?;
    validate_orientation(assembly)?;
    let vertex_groups = validate_vertex_classes(assembly, period)?;
    let edge_groups = validate_edge_classes(assembly)?;
    let (edge_uses, boundary_edges) = finite_edge_ledger(assembly, &face_uses)?;
    let uses_by_group = periodic_edge_uses(&edge_groups, &edge_uses)?;
    let (components, total_chi, total_genus) =
        periodic_components(assembly, &edge_groups, &uses_by_group, &boundary_edges)?;
    Ok(SkinReport {
        vertices: brep.vertices.len(),
        edges: brep.edges.len(),
        faces: brep.faces.len(),
        shells: brep.shells.len(),
        boundary_edges,
        components,
        vertex_classes: vertex_groups.len(),
        edge_classes: edge_groups.len(),
        euler_characteristic: total_chi,
        genus: total_genus,
    })
}

fn validate_structure(brep: &Brep) -> Result<Vec<Vec<FaceUse>>, BrepError> {
    if brep.vertices.is_empty() || brep.edges.is_empty() || brep.faces.is_empty() {
        return Err(BrepError::EmptyBrep);
    }
    validate_vertices_and_edges(brep)?;
    let mut face_uses = Vec::with_capacity(brep.faces.len());
    for (face_index, face) in brep.faces.iter().enumerate() {
        face_uses.push(face_loop(brep, face_index, face)?);
    }
    Ok(face_uses)
}

fn validate_vertices_and_edges(brep: &Brep) -> Result<(), BrepError> {
    for (vertex, record) in brep.vertices.iter().enumerate() {
        if !record.point.iter().all(|value| value.is_finite()) {
            return Err(BrepError::NonFiniteVertex { vertex });
        }
    }
    let mut used = vec![false; brep.vertices.len()];
    for (edge_index, edge) in brep.edges.iter().enumerate() {
        if !edge
            .curve
            .ctrl()
            .iter()
            .all(|point| point.iter().all(|value| value.is_finite()))
        {
            return Err(BrepError::NonFiniteEdgeCurve { edge: edge_index });
        }
        for endpoint in [EdgeEndpoint::Start, EdgeEndpoint::End] {
            let vertex = match endpoint {
                EdgeEndpoint::Start => edge.start,
                EdgeEndpoint::End => edge.end,
            };
            let Some(record) = brep.vertices.get(vertex) else {
                return Err(BrepError::EdgeEndpointOutOfRange {
                    edge: edge_index,
                    endpoint,
                    vertex,
                });
            };
            let control = match endpoint {
                EdgeEndpoint::Start => edge.curve.ctrl().first(),
                EdgeEndpoint::End => edge.curve.ctrl().last(),
            };
            let Some(&point) = control else {
                return Err(BrepError::EdgeEndpointMismatch {
                    edge: edge_index,
                    endpoint,
                });
            };
            if !same_point_bits(point, record.point) {
                return Err(BrepError::EdgeEndpointMismatch {
                    edge: edge_index,
                    endpoint,
                });
            }
            if let Some(slot) = used.get_mut(vertex) {
                *slot = true;
            }
        }
        if edge.start == edge.end {
            return Err(BrepError::EdgeSelfLoop { edge: edge_index });
        }
    }
    for (vertex, &is_used) in used.iter().enumerate() {
        if !is_used {
            return Err(BrepError::UnusedVertex { vertex });
        }
    }
    Ok(())
}

fn face_loop(brep: &Brep, face_index: usize, face: &Face) -> Result<Vec<FaceUse>, BrepError> {
    let minimum_uses = match &face.geometry {
        FaceGeometry::BSpline(surface) => {
            if !surface
                .ctrl()
                .points()
                .iter()
                .all(|point| point.iter().all(|value| value.is_finite()))
            {
                return Err(BrepError::NonFiniteFaceGeometry { face: face_index });
            }
            if !face.inner.is_empty() {
                return Err(BrepError::InnerLoopsOnSplineFace { face: face_index });
            }
            3
        }
        FaceGeometry::Plane(plane) => {
            if !plane.origin.iter().all(|value| value.is_finite())
                || !plane.normal.iter().all(|value| value.is_finite())
            {
                return Err(BrepError::NonFiniteFaceGeometry { face: face_index });
            }
            let norm_squared = planar::dot(plane.normal, plane.normal);
            let norm = norm_squared.sqrt();
            if !norm.is_finite() || (norm - 1.0).abs() > planar::PLANE_TOLERANCE_FACTOR {
                return Err(BrepError::InvalidPlaneNormal { face: face_index });
            }
            2
        }
    };
    let mut seen_edges = BTreeSet::new();
    let mut seen_vertices = BTreeSet::new();
    let mut loops_uses = Vec::with_capacity(face.inner.len().saturating_add(1));
    loops_uses.push(build_loop(
        brep,
        face_index,
        &face.outer,
        minimum_uses,
        &mut seen_edges,
        &mut seen_vertices,
    )?);
    for inner in &face.inner {
        loops_uses.push(build_loop(
            brep,
            face_index,
            inner,
            minimum_uses,
            &mut seen_edges,
            &mut seen_vertices,
        )?);
    }
    if let FaceGeometry::Plane(plane) = &face.geometry {
        validate_planar_face(brep, face_index, face.same_sense, plane, &loops_uses)?;
    }
    let mut flattened = Vec::new();
    for uses in &loops_uses {
        flattened.extend_from_slice(uses);
    }
    Ok(flattened)
}

fn build_loop(
    brep: &Brep,
    face_index: usize,
    loop_uses: &[EdgeUse],
    minimum_uses: usize,
    seen_edges: &mut BTreeSet<usize>,
    seen_vertices: &mut BTreeSet<usize>,
) -> Result<Vec<FaceUse>, BrepError> {
    let use_count = loop_uses.len();
    if use_count < minimum_uses {
        return Err(BrepError::DegenerateFaceLoop {
            face: face_index,
            uses: use_count,
        });
    }
    let mut uses = Vec::with_capacity(use_count);
    for (position, used) in loop_uses.iter().enumerate() {
        let Some(edge) = brep.edges.get(used.edge) else {
            return Err(BrepError::InvalidFaceEdge {
                face: face_index,
                position,
                edge: used.edge,
            });
        };
        let (start, end) = if used.forward {
            (edge.start, edge.end)
        } else {
            (edge.end, edge.start)
        };
        uses.push(FaceUse {
            edge: used.edge,
            forward: used.forward,
            start,
            end,
        });
    }
    for position in 0..use_count {
        let next = (position + 1) % use_count;
        let current = uses.get(position).ok_or(BrepError::TopologyMismatch)?;
        let following = uses.get(next).ok_or(BrepError::TopologyMismatch)?;
        if current.end != following.start {
            return Err(BrepError::OpenFaceLoop {
                face: face_index,
                position: next,
            });
        }
    }
    for used in &uses {
        if !seen_edges.insert(used.edge) {
            return Err(BrepError::DuplicateFaceEdge {
                face: face_index,
                edge: used.edge,
            });
        }
    }
    for used in &uses {
        if !seen_vertices.insert(used.start) {
            return Err(BrepError::RepeatedFaceVertex {
                face: face_index,
                vertex: used.start,
            });
        }
    }
    Ok(uses)
}

fn validate_planar_face(
    brep: &Brep,
    face_index: usize,
    same_sense: bool,
    plane: &Plane,
    loops: &[Vec<FaceUse>],
) -> Result<(), BrepError> {
    for uses in loops {
        for used in uses {
            let point = brep
                .vertices
                .get(used.start)
                .map(|record| record.point)
                .ok_or(BrepError::TopologyMismatch)?;
            if planar::plane_distance(plane.origin, plane.normal, point)
                > planar::plane_tolerance(plane.origin, point)
            {
                return Err(BrepError::FaceVertexOffPlane {
                    face: face_index,
                    vertex: used.start,
                });
            }
        }
    }
    for uses in loops {
        for used in uses {
            let edge = brep
                .edges
                .get(used.edge)
                .ok_or(BrepError::TopologyMismatch)?;
            for &point in edge.curve.ctrl() {
                if planar::plane_distance(plane.origin, plane.normal, point)
                    > planar::plane_tolerance(plane.origin, point)
                {
                    return Err(BrepError::FaceEdgeOffPlane {
                        face: face_index,
                        edge: used.edge,
                    });
                }
            }
        }
    }
    let outward = if same_sense {
        plane.normal
    } else {
        [-plane.normal[0], -plane.normal[1], -plane.normal[2]]
    };
    let mut sampled = Vec::with_capacity(loops.len());
    for (loop_index, uses) in loops.iter().enumerate() {
        let edge_uses: Vec<EdgeUse> = uses
            .iter()
            .map(|used| EdgeUse {
                edge: used.edge,
                forward: used.forward,
            })
            .collect();
        let points = planar::sample_loop(&brep.edges, &brep.vertices, &edge_uses)?;
        let area = planar::signed_area(&points, outward);
        if !area.is_finite() || area.abs() <= planar::area_tolerance(&points) {
            return Err(BrepError::DegeneratePlanarLoop {
                face: face_index,
                loop_index,
            });
        }
        let orientation_ok = if loop_index == 0 {
            area > 0.0
        } else {
            area < 0.0
        };
        if !orientation_ok {
            return Err(BrepError::PlanarLoopOrientation {
                face: face_index,
                loop_index,
            });
        }
        sampled.push(points);
    }
    let axes = planar::projection_axes(outward);
    let Some(outer_points) = sampled.first() else {
        return Err(BrepError::TopologyMismatch);
    };
    let outer_polygon = planar::project_points(outer_points, axes);
    for (loop_index, points) in sampled.iter().enumerate().skip(1) {
        let Some(&first_point) = points.first() else {
            return Err(BrepError::DegeneratePlanarLoop {
                face: face_index,
                loop_index,
            });
        };
        let projected = [first_point[axes.0], first_point[axes.1]];
        if !planar::point_in_polygon(projected, &outer_polygon) {
            return Err(BrepError::PlanarHoleNotContained {
                face: face_index,
                loop_index,
            });
        }
    }
    Ok(())
}

fn validate_shells(brep: &Brep, face_uses: &[Vec<FaceUse>]) -> Result<Vec<usize>, BrepError> {
    let face_count = brep.faces.len();
    let mut face_shell = vec![usize::MAX; face_count];
    let mut counts = vec![0_usize; face_count];
    for (shell_index, shell) in brep.shells.iter().enumerate() {
        if shell.faces.is_empty() {
            return Err(BrepError::EmptyShell { shell: shell_index });
        }
        let mut previous: Option<usize> = None;
        for &face in &shell.faces {
            if face >= face_count {
                return Err(BrepError::ShellFaceOutOfRange {
                    shell: shell_index,
                    face,
                });
            }
            if previous.is_some_and(|value| face <= value) {
                return Err(BrepError::ShellFaceOrder { shell: shell_index });
            }
            previous = Some(face);
            *counts.get_mut(face).ok_or(BrepError::TopologyMismatch)? += 1;
            *face_shell
                .get_mut(face)
                .ok_or(BrepError::TopologyMismatch)? = shell_index;
        }
    }
    for (face, &count) in counts.iter().enumerate() {
        if count != 1 {
            return Err(BrepError::FaceShellCount { face, count });
        }
    }
    let mut edge_faces: Vec<Vec<usize>> = vec![Vec::new(); brep.edges.len()];
    for (face, uses) in face_uses.iter().enumerate() {
        for used in uses {
            edge_faces
                .get_mut(used.edge)
                .ok_or(BrepError::TopologyMismatch)?
                .push(face);
        }
    }
    for (shell_index, shell) in brep.shells.iter().enumerate() {
        let Some(&first) = shell.faces.first() else {
            return Err(BrepError::EmptyShell { shell: shell_index });
        };
        let mut visited = vec![false; face_count];
        let mut stack = vec![first];
        if let Some(slot) = visited.get_mut(first) {
            *slot = true;
        }
        let mut reached = 0_usize;
        while let Some(face) = stack.pop() {
            reached += 1;
            let Some(uses) = face_uses.get(face) else {
                continue;
            };
            for used in uses {
                let Some(others) = edge_faces.get(used.edge) else {
                    continue;
                };
                for &other in others {
                    let same_shell = face_shell.get(other).copied() == Some(shell_index);
                    let unseen = visited.get(other).copied() == Some(false);
                    if same_shell && unseen {
                        if let Some(slot) = visited.get_mut(other) {
                            *slot = true;
                        }
                        stack.push(other);
                    }
                }
            }
        }
        if reached != shell.faces.len() {
            return Err(BrepError::ShellDisconnected { shell: shell_index });
        }
    }
    Ok(face_shell)
}

fn validate_orientation(assembly: &SkinAssembly) -> Result<(), BrepError> {
    let expected = matches!(assembly.side, SkinSide::Minus);
    for (face, record) in assembly.brep.faces.iter().enumerate() {
        if record.same_sense != expected {
            return Err(BrepError::OrientationMismatch { face });
        }
    }
    Ok(())
}

fn validate_vertex_classes(
    assembly: &SkinAssembly,
    period: [f64; 3],
) -> Result<BTreeMap<VertexClass, Vec<usize>>, BrepError> {
    let brep = &assembly.brep;
    if assembly.vertex_classes.len() != brep.vertices.len() {
        return Err(BrepError::ClassLengthMismatch {
            part: "vertex classes",
            expected: brep.vertices.len(),
            actual: assembly.vertex_classes.len(),
        });
    }
    let mut groups: BTreeMap<VertexClass, Vec<usize>> = BTreeMap::new();
    for (vertex, class) in assembly.vertex_classes.iter().enumerate() {
        groups.entry(*class).or_default().push(vertex);
    }
    for members in groups.values() {
        let Some(&representative) = members.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let representative_point = brep
            .vertices
            .get(representative)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)?;
        for &vertex in members.iter().skip(1) {
            let point = brep
                .vertices
                .get(vertex)
                .map(|record| record.point)
                .ok_or(BrepError::TopologyMismatch)?;
            if !lattice_congruent(point, representative_point, period) {
                return Err(BrepError::PeriodicVertexMismatch { vertex });
            }
        }
    }
    Ok(groups)
}

fn validate_edge_classes(
    assembly: &SkinAssembly,
) -> Result<BTreeMap<EdgeClass, Vec<usize>>, BrepError> {
    let brep = &assembly.brep;
    if assembly.edge_classes.len() != brep.edges.len() {
        return Err(BrepError::ClassLengthMismatch {
            part: "edge classes",
            expected: brep.edges.len(),
            actual: assembly.edge_classes.len(),
        });
    }
    let mut groups: BTreeMap<EdgeClass, Vec<usize>> = BTreeMap::new();
    for (edge, class) in assembly.edge_classes.iter().enumerate() {
        groups.entry(*class).or_default().push(edge);
    }
    for members in groups.values() {
        let Some(&representative) = members.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let record = brep
            .edges
            .get(representative)
            .ok_or(BrepError::TopologyMismatch)?;
        let start_class = assembly
            .vertex_classes
            .get(record.start)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let end_class = assembly
            .vertex_classes
            .get(record.end)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        for &edge in members {
            let member = brep.edges.get(edge).ok_or(BrepError::TopologyMismatch)?;
            let member_start = assembly
                .vertex_classes
                .get(member.start)
                .copied()
                .ok_or(BrepError::TopologyMismatch)?;
            let member_end = assembly
                .vertex_classes
                .get(member.end)
                .copied()
                .ok_or(BrepError::TopologyMismatch)?;
            if member_start != start_class || member_end != end_class {
                return Err(BrepError::PeriodicEdgeMismatch { edge });
            }
        }
    }
    Ok(groups)
}

type EdgeUses = Vec<Vec<(usize, bool)>>;

fn finite_edge_ledger(
    assembly: &SkinAssembly,
    face_uses: &[Vec<FaceUse>],
) -> Result<(EdgeUses, Vec<BoundaryEdge>), BrepError> {
    let brep = &assembly.brep;
    let mut edge_uses: EdgeUses = vec![Vec::new(); brep.edges.len()];
    for (face, uses) in face_uses.iter().enumerate() {
        for used in uses {
            edge_uses
                .get_mut(used.edge)
                .ok_or(BrepError::TopologyMismatch)?
                .push((face, used.forward));
        }
    }
    let mut boundary_edges = Vec::new();
    for (edge, uses) in edge_uses.iter().enumerate() {
        match uses.len() {
            1 => {
                let Some(&(face, forward)) = uses.first() else {
                    return Err(BrepError::TopologyMismatch);
                };
                let record = brep.edges.get(edge).ok_or(BrepError::TopologyMismatch)?;
                boundary_edges.push(BoundaryEdge {
                    edge,
                    start: record.start,
                    end: record.end,
                    face,
                    forward,
                });
            }
            2 => {
                let Some(&(_, first)) = uses.first() else {
                    return Err(BrepError::TopologyMismatch);
                };
                let Some(&(_, second)) = uses.get(1) else {
                    return Err(BrepError::TopologyMismatch);
                };
                if first == second {
                    return Err(BrepError::EdgeOrientation { edge });
                }
            }
            other => {
                return Err(BrepError::EdgeUseCount { edge, uses: other });
            }
        }
    }
    Ok((edge_uses, boundary_edges))
}

fn periodic_edge_uses(
    edge_groups: &BTreeMap<EdgeClass, Vec<usize>>,
    edge_uses: &EdgeUses,
) -> Result<EdgeUses, BrepError> {
    let mut by_group = Vec::with_capacity(edge_groups.len());
    for members in edge_groups.values() {
        let Some(&representative) = members.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let mut uses = Vec::new();
        for &edge in members {
            let list = edge_uses.get(edge).ok_or(BrepError::TopologyMismatch)?;
            uses.extend(list.iter().copied());
        }
        if uses.len() != 2 {
            return Err(BrepError::PeriodicEdgeUseCount {
                edge: representative,
                uses: uses.len(),
            });
        }
        let Some(&(_, first)) = uses.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let Some(&(_, second)) = uses.get(1) else {
            return Err(BrepError::TopologyMismatch);
        };
        if first == second {
            return Err(BrepError::PeriodicEdgeOrientation {
                edge: representative,
            });
        }
        by_group.push(uses);
    }
    Ok(by_group)
}

fn periodic_components(
    assembly: &SkinAssembly,
    edge_groups: &BTreeMap<EdgeClass, Vec<usize>>,
    uses_by_group: &[Vec<(usize, bool)>],
    boundary_edges: &[BoundaryEdge],
) -> Result<(Vec<SkinComponentReport>, i64, usize), BrepError> {
    let face_components = face_components(assembly.brep.faces.len(), uses_by_group)?;
    let count = component_count(&face_components);
    let (component_edges, component_vertices) =
        component_edges_and_vertices(assembly, edge_groups, uses_by_group, &face_components)?;
    let face_counts = component_face_counts(&face_components, count)?;
    let boundary_counts = component_boundary_counts(&face_components, boundary_edges, count)?;
    let mut reports = Vec::with_capacity(count);
    let mut total_chi = 0_i64;
    let mut total_genus = 0_usize;
    for component in 0..count {
        let faces = face_counts
            .get(component)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let edges = component_edges
            .get(component)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let vertices = component_vertices.get(component).map_or(0, BTreeSet::len);
        let chi = euler(count_i64(vertices)?, count_i64(edges)?, count_i64(faces)?)?;
        let genus = component_genus(component, chi)?;
        let boundary = boundary_counts
            .get(component)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        reports.push(SkinComponentReport {
            faces,
            vertices,
            edges,
            euler_characteristic: chi,
            genus,
            boundary_edges: boundary,
        });
        total_chi = total_chi.checked_add(chi).ok_or(BrepError::IndexOverflow)?;
        total_genus = total_genus
            .checked_add(genus)
            .ok_or(BrepError::IndexOverflow)?;
    }
    Ok((reports, total_chi, total_genus))
}

fn component_count(face_components: &[Option<usize>]) -> usize {
    face_components
        .iter()
        .flatten()
        .copied()
        .max()
        .map_or(0, |value| value.saturating_add(1))
}

fn component_edges_and_vertices(
    assembly: &SkinAssembly,
    edge_groups: &BTreeMap<EdgeClass, Vec<usize>>,
    uses_by_group: &[Vec<(usize, bool)>],
    face_components: &[Option<usize>],
) -> Result<(Vec<usize>, Vec<BTreeSet<VertexClass>>), BrepError> {
    let count = component_count(face_components);
    let mut component_edges = vec![0_usize; count];
    let mut component_vertices: Vec<BTreeSet<VertexClass>> = vec![BTreeSet::new(); count];
    for (group_index, members) in edge_groups.values().enumerate() {
        let uses = uses_by_group
            .get(group_index)
            .ok_or(BrepError::TopologyMismatch)?;
        let Some(&(face, _)) = uses.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let component = face_components
            .get(face)
            .copied()
            .flatten()
            .ok_or(BrepError::TopologyMismatch)?;
        let edge_slot = component_edges
            .get_mut(component)
            .ok_or(BrepError::TopologyMismatch)?;
        *edge_slot = edge_slot.checked_add(1).ok_or(BrepError::IndexOverflow)?;
        let Some(&representative) = members.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let record = assembly
            .brep
            .edges
            .get(representative)
            .ok_or(BrepError::TopologyMismatch)?;
        let start_class = assembly
            .vertex_classes
            .get(record.start)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let end_class = assembly
            .vertex_classes
            .get(record.end)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let vertex_set = component_vertices
            .get_mut(component)
            .ok_or(BrepError::TopologyMismatch)?;
        vertex_set.insert(start_class);
        vertex_set.insert(end_class);
    }
    Ok((component_edges, component_vertices))
}

fn component_face_counts(
    face_components: &[Option<usize>],
    count: usize,
) -> Result<Vec<usize>, BrepError> {
    let mut counts = vec![0_usize; count];
    for component in face_components.iter().copied().flatten() {
        let slot = counts
            .get_mut(component)
            .ok_or(BrepError::TopologyMismatch)?;
        *slot = slot.checked_add(1).ok_or(BrepError::IndexOverflow)?;
    }
    Ok(counts)
}

fn component_boundary_counts(
    face_components: &[Option<usize>],
    boundary_edges: &[BoundaryEdge],
    count: usize,
) -> Result<Vec<usize>, BrepError> {
    let mut counts = vec![0_usize; count];
    for entry in boundary_edges {
        let component = face_components
            .get(entry.face)
            .copied()
            .flatten()
            .ok_or(BrepError::TopologyMismatch)?;
        let slot = counts
            .get_mut(component)
            .ok_or(BrepError::TopologyMismatch)?;
        *slot = slot.checked_add(1).ok_or(BrepError::IndexOverflow)?;
    }
    Ok(counts)
}
fn face_components(
    face_count: usize,
    uses_by_group: &[Vec<(usize, bool)>],
) -> Result<Vec<Option<usize>>, BrepError> {
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); face_count];
    for uses in uses_by_group {
        let Some(&(first_face, _)) = uses.first() else {
            return Err(BrepError::TopologyMismatch);
        };
        let Some(&(second_face, _)) = uses.get(1) else {
            return Err(BrepError::TopologyMismatch);
        };
        if first_face != second_face {
            adjacency
                .get_mut(first_face)
                .ok_or(BrepError::TopologyMismatch)?
                .push(second_face);
            adjacency
                .get_mut(second_face)
                .ok_or(BrepError::TopologyMismatch)?
                .push(first_face);
        }
    }
    let mut component_of: Vec<Option<usize>> = vec![None; face_count];
    let mut next_component = 0_usize;
    for start in 0..face_count {
        if component_of.get(start).copied().flatten().is_some() {
            continue;
        }
        let component = next_component;
        next_component = next_component
            .checked_add(1)
            .ok_or(BrepError::IndexOverflow)?;
        let mut stack = vec![start];
        if let Some(slot) = component_of.get_mut(start) {
            *slot = Some(component);
        }
        while let Some(face) = stack.pop() {
            let neighbors = adjacency.get(face).ok_or(BrepError::TopologyMismatch)?;
            for &neighbor in neighbors {
                if component_of.get(neighbor).copied().flatten().is_none() {
                    if let Some(slot) = component_of.get_mut(neighbor) {
                        *slot = Some(component);
                    }
                    stack.push(neighbor);
                }
            }
        }
    }
    Ok(component_of)
}

fn cell_period(cell: Cell) -> Result<[f64; 3], BrepError> {
    let mut period = [0.0; 3];
    for (axis, slot) in period.iter_mut().enumerate() {
        let min = cell.min.get(axis).copied().ok_or(BrepError::InvalidCell)?;
        let max = cell.max.get(axis).copied().ok_or(BrepError::InvalidCell)?;
        let value = max - min;
        if !min.is_finite() || !max.is_finite() || !value.is_finite() || value <= 0.0 {
            return Err(BrepError::InvalidCell);
        }
        *slot = value;
    }
    Ok(period)
}

fn lattice_congruent(point: [f64; 3], reference: [f64; 3], period: [f64; 3]) -> bool {
    for axis in 0..3 {
        let Some(period_axis) = period.get(axis).copied() else {
            return false;
        };
        let Some(value) = point.get(axis).copied() else {
            return false;
        };
        let Some(base) = reference.get(axis).copied() else {
            return false;
        };
        let difference = value - base;
        if !difference.is_finite() {
            return false;
        }
        let turns = (difference / period_axis).round();
        let residual = difference - turns * period_axis;
        let tolerance = LATTICE_TOLERANCE_FACTOR * period_axis.abs().max(1.0);
        if !turns.is_finite() || !residual.is_finite() || residual.abs() > tolerance {
            return false;
        }
    }
    true
}

fn same_point_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn count_i64(value: usize) -> Result<i64, BrepError> {
    i64::try_from(value).map_err(|_| BrepError::IndexOverflow)
}

fn euler(vertices: i64, edges: i64, faces: i64) -> Result<i64, BrepError> {
    vertices
        .checked_sub(edges)
        .and_then(|value| value.checked_add(faces))
        .ok_or(BrepError::IndexOverflow)
}

fn orientable_genus(chi: i64) -> Result<usize, BrepError> {
    if chi > 2 || chi % 2 != 0 {
        return Err(BrepError::TopologyMismatch);
    }
    let twice_genus = 2_i64.checked_sub(chi).ok_or(BrepError::IndexOverflow)?;
    let genus = twice_genus / 2;
    usize::try_from(genus).map_err(|_| BrepError::IndexOverflow)
}

fn shell_genus(shell: usize, chi: i64) -> Result<usize, BrepError> {
    orientable_genus(chi).map_err(|_| BrepError::ShellEulerCharacteristic {
        shell,
        euler_characteristic: chi,
    })
}

fn component_genus(component: usize, chi: i64) -> Result<usize, BrepError> {
    orientable_genus(chi).map_err(|_| BrepError::ComponentEulerCharacteristic {
        component,
        euler_characteristic: chi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Brep, Edge, EdgeUse, Half, Shell, Vertex};
    use tpms_fit::{BSplineCurve, BSplineSurface, ControlGrid};

    const CELL: Cell = Cell {
        min: [0.0; 3],
        max: [1.0; 3],
    };

    fn linear_curve(a: [f64; 3], b: [f64; 3]) -> Result<BSplineCurve, Box<dyn std::error::Error>> {
        Ok(BSplineCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b])?)
    }

    fn bilinear_surface() -> Result<BSplineSurface, Box<dyn std::error::Error>> {
        let grid = ControlGrid::new(2, 2, vec![[0.0; 3]; 4])?;
        Ok(BSplineSurface::new(
            1,
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            grid,
        )?)
    }

    fn triangle_face(uses: &[(usize, bool)]) -> Result<Face, Box<dyn std::error::Error>> {
        Ok(Face {
            geometry: FaceGeometry::BSpline(bilinear_surface()?),
            same_sense: true,
            outer: uses
                .iter()
                .map(|&(edge, forward)| EdgeUse { edge, forward })
                .collect(),
            inner: Vec::new(),
        })
    }

    fn edge_class(edge: usize) -> EdgeClass {
        EdgeClass::BoundaryHalf {
            edge,
            half: Half::Start,
        }
    }

    fn distinct_classes() -> Vec<VertexClass> {
        vec![
            VertexClass::FaceCentre { face: 0 },
            VertexClass::FaceCentre { face: 1 },
            VertexClass::EdgeMidpoint { edge: 0 },
        ]
    }

    fn base_assembly(
        points: [[f64; 3]; 3],
        vertex_classes: Vec<VertexClass>,
    ) -> Result<SkinAssembly, Box<dyn std::error::Error>> {
        let vertices = points
            .iter()
            .map(|&point| Vertex { point })
            .collect::<Vec<_>>();
        let pairs = [(0, 1), (1, 2), (2, 0), (0, 1), (1, 2), (2, 0)];
        let mut edges = Vec::new();
        for (start, end) in pairs {
            edges.push(Edge {
                start,
                end,
                curve: linear_curve(
                    points.get(start).copied().unwrap_or([0.0; 3]),
                    points.get(end).copied().unwrap_or([0.0; 3]),
                )?,
            });
        }
        let faces = vec![
            triangle_face(&[(0, true), (1, true), (2, true)])?,
            triangle_face(&[(3, false), (5, false), (4, false)])?,
        ];
        let brep = Brep {
            vertices,
            edges,
            faces,
            shells: vec![Shell { faces: vec![0] }, Shell { faces: vec![1] }],
        };
        let edge_classes = vec![
            edge_class(0),
            edge_class(1),
            edge_class(2),
            edge_class(0),
            edge_class(1),
            edge_class(2),
        ];
        Ok(SkinAssembly {
            brep,
            side: SkinSide::Minus,
            cell: CELL,
            degree: 1,
            control_points: 2,
            max_error: 0.0,
            vertex_classes,
            edge_classes,
        })
    }

    #[test]
    fn minimal_skin_validates_with_boundary_ledger() -> Result<(), Box<dyn std::error::Error>> {
        let assembly = base_assembly(
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]],
            distinct_classes(),
        )?;
        let report = validate_skin_assembly(&assembly)?;
        assert_eq!(report.vertices, 3);
        assert_eq!(report.edges, 6);
        assert_eq!(report.faces, 2);
        assert_eq!(report.shells, 2);
        assert_eq!(report.vertex_classes, 3);
        assert_eq!(report.edge_classes, 3);
        assert_eq!(report.euler_characteristic, 2);
        assert_eq!(report.genus, 0);
        assert_eq!(
            report.boundary_edges,
            vec![
                BoundaryEdge {
                    edge: 0,
                    start: 0,
                    end: 1,
                    face: 0,
                    forward: true,
                },
                BoundaryEdge {
                    edge: 1,
                    start: 1,
                    end: 2,
                    face: 0,
                    forward: true,
                },
                BoundaryEdge {
                    edge: 2,
                    start: 2,
                    end: 0,
                    face: 0,
                    forward: true,
                },
                BoundaryEdge {
                    edge: 3,
                    start: 0,
                    end: 1,
                    face: 1,
                    forward: false,
                },
                BoundaryEdge {
                    edge: 4,
                    start: 1,
                    end: 2,
                    face: 1,
                    forward: false,
                },
                BoundaryEdge {
                    edge: 5,
                    start: 2,
                    end: 0,
                    face: 1,
                    forward: false,
                },
            ]
        );
        assert_eq!(
            report.components,
            vec![SkinComponentReport {
                faces: 2,
                vertices: 3,
                edges: 3,
                euler_characteristic: 2,
                genus: 0,
                boundary_edges: 6,
            }]
        );
        assert_eq!(
            validate_brep(&assembly.brep),
            Err(BrepError::EdgeUseCount { edge: 0, uses: 1 })
        );
        Ok(())
    }

    #[test]
    fn orientation_and_class_lengths_fail_typed() -> Result<(), Box<dyn std::error::Error>> {
        let mut assembly = base_assembly([[0.0; 3]; 3], distinct_classes())?;
        assembly.brep.faces[0].same_sense = false;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::OrientationMismatch { face: 0 })
        );

        let mut assembly = base_assembly([[0.0; 3]; 3], distinct_classes())?;
        assembly.vertex_classes.pop();
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::ClassLengthMismatch {
                part: "vertex classes",
                expected: 3,
                actual: 2,
            })
        );

        let mut assembly = base_assembly([[0.0; 3]; 3], distinct_classes())?;
        assembly.edge_classes.pop();
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::ClassLengthMismatch {
                part: "edge classes",
                expected: 6,
                actual: 5,
            })
        );
        Ok(())
    }

    #[test]
    fn periodic_vertex_and_edge_failures_are_typed() -> Result<(), Box<dyn std::error::Error>> {
        let mut classes = distinct_classes();
        classes[1] = classes[0];
        let assembly = base_assembly(
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]],
            classes,
        )?;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::PeriodicVertexMismatch { vertex: 1 })
        );

        let mut assembly = base_assembly(
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]],
            distinct_classes(),
        )?;
        let class_b = assembly.edge_classes[1];
        assembly.edge_classes[3] = class_b;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::PeriodicEdgeMismatch { edge: 3 })
        );

        let mut assembly = base_assembly(
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]],
            distinct_classes(),
        )?;
        assembly.edge_classes[3] = EdgeClass::BoundaryHalf {
            edge: 9,
            half: Half::End,
        };
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::PeriodicEdgeUseCount { edge: 0, uses: 1 })
        );

        let mut assembly = base_assembly(
            [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]],
            distinct_classes(),
        )?;
        assembly.brep.faces[1] = triangle_face(&[(3, true), (4, true), (5, true)])?;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::PeriodicEdgeOrientation { edge: 0 })
        );
        Ok(())
    }

    #[test]
    fn component_euler_and_torus_vertex_classes() -> Result<(), Box<dyn std::error::Error>> {
        let lattice_points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let class0 = VertexClass::FaceCentre { face: 0 };
        let class1 = VertexClass::FaceCentre { face: 1 };
        let assembly = base_assembly(lattice_points, vec![class0, class0, class1])?;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::ComponentEulerCharacteristic {
                component: 0,
                euler_characteristic: 1,
            })
        );

        let assembly = base_assembly(lattice_points, vec![class0, class0, class0])?;
        let report = validate_skin_assembly(&assembly)?;
        assert_eq!(report.vertex_classes, 1);
        assert_eq!(report.edge_classes, 3);
        assert_eq!(report.euler_characteristic, 0);
        assert_eq!(report.genus, 1);
        assert_eq!(
            report.components,
            vec![SkinComponentReport {
                faces: 2,
                vertices: 1,
                edges: 3,
                euler_characteristic: 0,
                genus: 1,
                boundary_edges: 6,
            }]
        );
        Ok(())
    }

    #[test]
    fn skin_finite_incidence_failures_are_typed() -> Result<(), Box<dyn std::error::Error>> {
        let points = [[0.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.25, 0.0]];
        let mut assembly = base_assembly(points, distinct_classes())?;
        assembly.brep.faces[1] = triangle_face(&[(0, true), (1, true), (2, true)])?;
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::EdgeOrientation { edge: 0 })
        );

        let mut assembly = base_assembly(points, distinct_classes())?;
        assembly.brep.faces[1] = triangle_face(&[(0, true), (1, true), (2, true)])?;
        let extra_face = triangle_face(&[(0, true), (1, true), (2, true)])?;
        assembly.brep.faces.push(extra_face);
        assembly.brep.shells.push(Shell { faces: vec![2] });
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::EdgeUseCount { edge: 0, uses: 3 })
        );

        let mut assembly = base_assembly(points, distinct_classes())?;
        assembly.brep.shells = vec![Shell { faces: vec![0, 1] }];
        assert_eq!(
            validate_skin_assembly(&assembly),
            Err(BrepError::ShellDisconnected { shell: 0 })
        );
        Ok(())
    }
}
