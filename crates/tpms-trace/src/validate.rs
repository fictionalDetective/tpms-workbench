// SPDX-License-Identifier: Apache-2.0

//! Pure combinatorial topology validation for layout graphs.
//!
//! P1-10 checks a [`Layout`] without evaluating the field: cell bounds,
//! vertex finiteness, edge and dart references, face cycles and sub-box bits,
//! one use of every edge in each direction by closed simple faces, and a
//! closed orientable-surface Euler characteristic per connected component.
//! The result is a [`LayoutReport`] with vertex, edge, face, dart, component,
//! genus and Euler counts; every failure is a typed
//! [`LayoutValidationError`].

use std::collections::BTreeSet;
use std::fmt;

use crate::layout::{Dart, Layout, LayoutEdge, LayoutFace, validate_cell};

/// Topology counts for one connected component of a validated layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutComponentReport {
    /// Number of graph vertices in the component.
    pub vertices: usize,
    /// Number of graph edges in the component.
    pub edges: usize,
    /// Number of face cycles in the component.
    pub faces: usize,
    /// Euler characteristic `V - E + F` of the component.
    pub euler_characteristic: i64,
    /// Orientable genus `(2 - chi) / 2` of the component.
    pub genus: usize,
}

/// Topology summary returned by [`validate_layout`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutReport {
    /// Total number of graph vertices.
    pub vertices: usize,
    /// Total number of graph edges.
    pub edges: usize,
    /// Total number of face cycles.
    pub faces: usize,
    /// Total number of directed dart uses across all faces.
    pub darts: usize,
    /// Per-component counts in deterministic first-vertex order.
    pub components: Vec<LayoutComponentReport>,
}

impl LayoutReport {
    /// Returns the sum of the Euler characteristics of all components.
    pub fn euler_characteristic(&self) -> i64 {
        self.components
            .iter()
            .map(|component| component.euler_characteristic)
            .fold(0_i64, i64::saturating_add)
    }

    /// Returns the sum of the genera of all components.
    pub fn genus(&self) -> usize {
        self.components
            .iter()
            .map(|component| component.genus)
            .fold(0_usize, usize::saturating_add)
    }
}

/// Explicit failure modes of [`validate_layout`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutValidationError {
    /// The layout cell bounds are not a valid periodic cell.
    InvalidCell,
    /// The layout has no vertices, edges or faces.
    EmptyLayout,
    /// A vertex coordinate is not finite.
    InvalidVertex {
        /// Index of the rejected vertex.
        vertex: usize,
    },
    /// An edge endpoint references a vertex outside `Layout::vertices`.
    MissingVertex {
        /// Index of the edge with the bad endpoint.
        edge: usize,
        /// Out-of-range vertex index.
        vertex: usize,
    },
    /// A vertex is not incident to any edge.
    IsolatedVertex {
        /// Index of the isolated vertex.
        vertex: usize,
    },
    /// A face has a sub-box bit outside `0..=1`.
    InvalidSubBox {
        /// Index of the face with the invalid bit.
        face: usize,
    },
    /// A face has fewer than three darts or repeats a dart or start vertex.
    DegenerateFace {
        /// Index of the degenerate face.
        face: usize,
    },
    /// A face dart references an edge outside `Layout::edges`.
    MissingEdge {
        /// Index of the face with the bad dart.
        face: usize,
        /// Out-of-range edge index.
        edge: usize,
    },
    /// Consecutive darts in a face do not join end-to-start.
    FaceNotClosed {
        /// Index of the unclosed face.
        face: usize,
        /// Zero-based position of the dart whose end misses the next start.
        dart: usize,
    },
    /// An edge is not used exactly twice across all faces.
    EdgeUse {
        /// Index of the misused edge.
        edge: usize,
        /// Total forward and backward uses observed.
        uses: usize,
    },
    /// An edge used twice is not used once in each direction.
    EdgeOrientation {
        /// Index of the inconsistently oriented edge.
        edge: usize,
        /// Number of forward dart uses.
        forward: usize,
        /// Number of backward dart uses.
        backward: usize,
    },
    /// A connected component has an impossible closed-surface Euler
    /// characteristic (not even or greater than `2`).
    EulerCharacteristic {
        /// Zero-based component index in first-vertex order.
        component: usize,
        /// Component vertex count.
        vertices: usize,
        /// Component edge count.
        edges: usize,
        /// Component face count.
        faces: usize,
        /// Computed `V - E + F`.
        chi: i64,
    },
}

impl fmt::Display for LayoutValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCell => write!(
                f,
                "layout cell must have finite, strictly increasing bounds with a representable midpoint"
            ),
            Self::EmptyLayout => write!(f, "layout graph is empty"),
            Self::InvalidVertex { vertex } => {
                write!(f, "layout vertex {vertex} has a non-finite coordinate")
            }
            Self::MissingVertex { edge, vertex } => {
                write!(f, "layout edge {edge} references missing vertex {vertex}")
            }
            Self::IsolatedVertex { vertex } => {
                write!(f, "layout vertex {vertex} is not incident to any edge")
            }
            Self::InvalidSubBox { face } => {
                write!(f, "layout face {face} has a sub-box bit outside 0..=1")
            }
            Self::DegenerateFace { face } => write!(
                f,
                "layout face {face} is degenerate or repeats a dart or start vertex"
            ),
            Self::MissingEdge { face, edge } => {
                write!(f, "layout face {face} references missing edge {edge}")
            }
            Self::FaceNotClosed { face, dart } => {
                write!(f, "layout face {face} is not closed at dart {dart}")
            }
            Self::EdgeUse { edge, uses } => {
                write!(
                    f,
                    "layout edge {edge} must be used twice across faces, got {uses}"
                )
            }
            Self::EdgeOrientation {
                edge,
                forward,
                backward,
            } => write!(
                f,
                "layout edge {edge} must be used once in each direction, got {forward} forward and {backward} backward"
            ),
            Self::EulerCharacteristic {
                component,
                vertices,
                edges,
                faces,
                chi,
            } => write!(
                f,
                "layout component {component} has invalid Euler characteristic {chi} (V {vertices}, E {edges}, F {faces}); expected an even value at most 2"
            ),
        }
    }
}

impl std::error::Error for LayoutValidationError {}

/// One edge's directed face-use counts.
#[derive(Debug, Clone, Copy, Default)]
struct EdgeUseCount {
    /// Number of faces that traverse the stored edge from start to end.
    forward: usize,
    /// Number of faces that traverse the stored edge from end to start.
    backward: usize,
}

/// Validates the combinatorial topology of a cut-plane layout graph.
///
/// The check is pure and deterministic: it never evaluates the field. In
/// order, it validates the cell bounds; rejects an empty graph; requires
/// finite vertex coordinates; checks that every edge endpoint exists and no
/// vertex is isolated; checks every face's sub-box bits, at least three
/// darts, existing edges, distinct darts and start vertices, and end-to-start
/// closure; requires every edge to be used exactly twice, once forward and
/// once backward; groups vertices and edges into connected components; and
/// requires each component to have an even Euler characteristic
/// `chi = V - E + F <= 2`, reporting its genus `(2 - chi) / 2`.
///
/// Geometry, cut-plane containment, curve sampling, orientation relative to
/// `+grad f`, and independent genus verification belong to the builder and
/// later shell assembly, not this topology pass.
pub fn validate_layout(layout: &Layout) -> Result<LayoutReport, LayoutValidationError> {
    validate_cell(layout.cell).map_err(|_| LayoutValidationError::InvalidCell)?;
    if layout.vertices.is_empty() || layout.edges.is_empty() || layout.faces.is_empty() {
        return Err(LayoutValidationError::EmptyLayout);
    }
    validate_vertices(layout)?;
    validate_incidence(layout)?;
    validate_faces(layout)?;
    let uses = count_edge_uses(layout)?;
    validate_edge_uses(&uses)?;
    build_report(layout)
}

/// Checks that every vertex coordinate is finite.
fn validate_vertices(layout: &Layout) -> Result<(), LayoutValidationError> {
    for (vertex, value) in layout.vertices.iter().enumerate() {
        if !value.point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(LayoutValidationError::InvalidVertex { vertex });
        }
    }
    Ok(())
}

/// Checks edge endpoints exist and every vertex is incident to an edge.
fn validate_incidence(layout: &Layout) -> Result<(), LayoutValidationError> {
    let mut incident = vec![false; layout.vertices.len()];
    for (edge_index, edge) in layout.edges.iter().enumerate() {
        for vertex in [edge.start, edge.end] {
            if vertex >= layout.vertices.len() {
                return Err(LayoutValidationError::MissingVertex {
                    edge: edge_index,
                    vertex,
                });
            }
            if let Some(flag) = incident.get_mut(vertex) {
                *flag = true;
            }
        }
    }
    for (vertex, used) in incident.iter().enumerate() {
        if !used {
            return Err(LayoutValidationError::IsolatedVertex { vertex });
        }
    }
    Ok(())
}

/// Checks every face's sub-box bits and dart cycle.
fn validate_faces(layout: &Layout) -> Result<(), LayoutValidationError> {
    for (face_index, face) in layout.faces.iter().enumerate() {
        if face.sub_box.iter().any(|&bit| bit > 1) {
            return Err(LayoutValidationError::InvalidSubBox { face: face_index });
        }
        validate_face_darts(layout, face_index, face)?;
    }
    Ok(())
}

/// Checks one face's dart count, references, simplicity and closure.
fn validate_face_darts(
    layout: &Layout,
    face_index: usize,
    face: &LayoutFace,
) -> Result<(), LayoutValidationError> {
    let count = face.darts.len();
    if count < 3 {
        return Err(LayoutValidationError::DegenerateFace { face: face_index });
    }
    let mut seen_darts = BTreeSet::new();
    let mut seen_vertices = BTreeSet::new();
    for dart in &face.darts {
        let Some(edge) = layout.edges.get(dart.edge) else {
            return Err(LayoutValidationError::MissingEdge {
                face: face_index,
                edge: dart.edge,
            });
        };
        if !seen_darts.insert((dart.edge, dart.forward)) {
            return Err(LayoutValidationError::DegenerateFace { face: face_index });
        }
        let start = dart_start(edge, *dart);
        if !seen_vertices.insert(start) {
            return Err(LayoutValidationError::DegenerateFace { face: face_index });
        }
    }
    for (position, dart) in face.darts.iter().enumerate() {
        let next_position = (position + 1) % count;
        let Some(next_dart) = face.darts.get(next_position) else {
            return Err(LayoutValidationError::DegenerateFace { face: face_index });
        };
        let Some(edge) = layout.edges.get(dart.edge) else {
            return Err(LayoutValidationError::MissingEdge {
                face: face_index,
                edge: dart.edge,
            });
        };
        let Some(next_edge) = layout.edges.get(next_dart.edge) else {
            return Err(LayoutValidationError::MissingEdge {
                face: face_index,
                edge: next_dart.edge,
            });
        };
        if dart_end(edge, *dart) != dart_start(next_edge, *next_dart) {
            return Err(LayoutValidationError::FaceNotClosed {
                face: face_index,
                dart: position,
            });
        }
    }
    Ok(())
}

/// Returns the vertex from which a dart leaves.
fn dart_start(edge: &LayoutEdge, dart: Dart) -> usize {
    if dart.forward { edge.start } else { edge.end }
}

/// Returns the vertex at which a dart arrives.
fn dart_end(edge: &LayoutEdge, dart: Dart) -> usize {
    if dart.forward { edge.end } else { edge.start }
}

/// Counts forward and backward face uses of every edge.
fn count_edge_uses(layout: &Layout) -> Result<Vec<EdgeUseCount>, LayoutValidationError> {
    let mut uses = vec![EdgeUseCount::default(); layout.edges.len()];
    for (face_index, face) in layout.faces.iter().enumerate() {
        for dart in &face.darts {
            let Some(edge_use) = uses.get_mut(dart.edge) else {
                return Err(LayoutValidationError::MissingEdge {
                    face: face_index,
                    edge: dart.edge,
                });
            };
            if dart.forward {
                edge_use.forward = edge_use.forward.saturating_add(1);
            } else {
                edge_use.backward = edge_use.backward.saturating_add(1);
            }
        }
    }
    Ok(uses)
}

/// Checks that every edge is used once in each direction.
fn validate_edge_uses(uses: &[EdgeUseCount]) -> Result<(), LayoutValidationError> {
    for (edge, count) in uses.iter().enumerate() {
        let total = count.forward.saturating_add(count.backward);
        if total != 2 {
            return Err(LayoutValidationError::EdgeUse { edge, uses: total });
        }
        if count.forward != 1 || count.backward != 1 {
            return Err(LayoutValidationError::EdgeOrientation {
                edge,
                forward: count.forward,
                backward: count.backward,
            });
        }
    }
    Ok(())
}

/// Returns vertex component indices in deterministic first-vertex order,
/// together with the number of components.
fn vertex_components(layout: &Layout) -> (Vec<usize>, usize) {
    let mut adjacency = vec![Vec::new(); layout.vertices.len()];
    for edge in &layout.edges {
        if let Some(neighbors) = adjacency.get_mut(edge.start) {
            neighbors.push(edge.end);
        }
        if let Some(neighbors) = adjacency.get_mut(edge.end) {
            neighbors.push(edge.start);
        }
    }
    let mut component_of_vertex = vec![usize::MAX; layout.vertices.len()];
    let mut next_component = 0_usize;
    for start in 0..layout.vertices.len() {
        let visited = component_of_vertex.get(start).copied() != Some(usize::MAX);
        if visited {
            continue;
        }
        if let Some(slot) = component_of_vertex.get_mut(start) {
            *slot = next_component;
        }
        let mut stack = vec![start];
        while let Some(vertex) = stack.pop() {
            if let Some(neighbors) = adjacency.get(vertex) {
                for &neighbor in neighbors {
                    if component_of_vertex.get(neighbor).copied() == Some(usize::MAX) {
                        if let Some(slot) = component_of_vertex.get_mut(neighbor) {
                            *slot = next_component;
                        }
                        stack.push(neighbor);
                    }
                }
            }
        }
        next_component = next_component.saturating_add(1);
    }
    (component_of_vertex, next_component)
}

/// Builds per-component counts and enforces closed-surface Euler values.
fn build_report(layout: &Layout) -> Result<LayoutReport, LayoutValidationError> {
    let (component_of_vertex, component_count) = vertex_components(layout);
    let mut vertex_counts = vec![0_usize; component_count];
    let mut edge_counts = vec![0_usize; component_count];
    let mut face_counts = vec![0_usize; component_count];
    for component in &component_of_vertex {
        if let Some(count) = vertex_counts.get_mut(*component) {
            *count = count.saturating_add(1);
        }
    }
    for (edge_index, edge) in layout.edges.iter().enumerate() {
        let Some(&component) = component_of_vertex.get(edge.start) else {
            return Err(LayoutValidationError::MissingVertex {
                edge: edge_index,
                vertex: edge.start,
            });
        };
        if let Some(count) = edge_counts.get_mut(component) {
            *count = count.saturating_add(1);
        }
    }
    for (face_index, face) in layout.faces.iter().enumerate() {
        let Some(dart) = face.darts.first() else {
            return Err(LayoutValidationError::DegenerateFace { face: face_index });
        };
        let Some(edge) = layout.edges.get(dart.edge) else {
            return Err(LayoutValidationError::MissingEdge {
                face: face_index,
                edge: dart.edge,
            });
        };
        let Some(&component) = component_of_vertex.get(edge.start) else {
            return Err(LayoutValidationError::MissingVertex {
                edge: dart.edge,
                vertex: edge.start,
            });
        };
        if let Some(count) = face_counts.get_mut(component) {
            *count = count.saturating_add(1);
        }
    }
    let mut components = Vec::with_capacity(component_count);
    for component in 0..component_count {
        let vertices = vertex_counts.get(component).copied().unwrap_or(0);
        let edges = edge_counts.get(component).copied().unwrap_or(0);
        let faces = face_counts.get(component).copied().unwrap_or(0);
        let v_signed = i64::try_from(vertices).unwrap_or(i64::MAX);
        let e_signed = i64::try_from(edges).unwrap_or(i64::MAX);
        let f_signed = i64::try_from(faces).unwrap_or(i64::MAX);
        let chi = v_signed.saturating_sub(e_signed).saturating_add(f_signed);
        if chi > 2 || chi.rem_euclid(2) != 0 {
            return Err(LayoutValidationError::EulerCharacteristic {
                component,
                vertices,
                edges,
                faces,
                chi,
            });
        }
        let genus_signed = 2_i64.saturating_sub(chi) / 2;
        let genus = usize::try_from(genus_signed).unwrap_or(usize::MAX);
        components.push(LayoutComponentReport {
            vertices,
            edges,
            faces,
            euler_characteristic: chi,
            genus,
        });
    }
    let darts = layout
        .faces
        .iter()
        .map(|face| face.darts.len())
        .fold(0_usize, usize::saturating_add);
    Ok(LayoutReport {
        vertices: layout.vertices.len(),
        edges: layout.edges.len(),
        faces: layout.faces.len(),
        darts,
        components,
    })
}
