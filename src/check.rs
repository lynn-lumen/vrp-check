use std::{collections::BTreeMap, io::Write};

use crate::{
    diagnostics::{Severity, write_diagnostic_at, write_diagnostic_at_spans},
    parsing::{Loc, SourceLayout2, Span},
    solution::{ParseSolutionError, Route, SolutionState},
    vrp::{EdgeWeightType, NodeCoord, Vrp},
};

#[derive(Debug, Clone, Copy)]
struct IncorrectObjective {
    proposed: Loc<u64>,
    calculated: u64,
}
#[derive(Debug, Clone, Copy)]
struct EmptyRoute {
    indices_span: Span,
}
#[derive(Debug, Clone, Copy)]
struct RouteOverCapacity {
    route_load: u32,
    capacity: u32,
    indices_span: Span,
}
#[derive(Debug, Clone, Copy)]
enum NonMonotoneRouteId {
    StartNotOne(Span),
    IdJump {
        previous_id: Span,
        current_id: Span,
        expected: u32,
        actual: u32,
    },
}
#[derive(Debug, Clone)]
struct RepeatedlyVisitedNode {
    node_id: u32,
    from: Vec<Span>,
}

#[derive(Debug, Clone)]
struct IssuesWithinRoute {
    issue_spans: Vec<Span>,
}
impl IssuesWithinRoute {
    fn new() -> Self {
        Self {
            issue_spans: vec![],
        }
    }
}
#[derive(Debug, Clone, Copy)]
enum NonLoopingRoute {
    Start { span: Span },
    End { span: Span },
    Both { start: Span, end: Span },
}
impl NonLoopingRoute {
    fn new(start: Option<Span>, end: Option<Span>) -> Self {
        match (start, end) {
            (Some(start), Some(end)) => Self::Both { start, end },
            (Some(span), None) => Self::Start { span },
            (None, Some(span)) => Self::End { span },
            (None, None) => unreachable!(),
        }
    }

    fn problems(&self) -> &str {
        match self {
            Self::Start { .. } => "does not start",
            Self::End { .. } => "does not end",
            Self::Both { .. } => "does not start and does not end",
        }
    }
    fn spans(self) -> Vec<Span> {
        match self {
            Self::Start { span } => [span].to_vec(),
            Self::End { span } => [span].to_vec(),
            Self::Both { start, end } => [start, end].to_vec(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SolutionDiagnostics {
    // Errors
    /// If this value is Some, the objective given by the solution is different from the one computed here.
    objective: Option<IncorrectObjective>,
    /// Nodes mentioned by the solution that have not been defined in the instance.
    unknown_nodes: BTreeMap<u32, IssuesWithinRoute>,
    /// Routes that do not start or end at the depot.
    non_looping_routes: BTreeMap<u32, NonLoopingRoute>,
    /// Routes with a 'load' greater than the capacity of the instance.
    routes_over_capacity: BTreeMap<u32, RouteOverCapacity>,

    // Warnings
    /// Routes that do not include any nodes beside the depot are probably unintentional.
    empty_routes: BTreeMap<u32, EmptyRoute>,
    non_monotone_route_ids: Vec<NonMonotoneRouteId>,
    nodes_visited_repeatedly: Vec<RepeatedlyVisitedNode>,
}
impl SolutionDiagnostics {
    pub fn diagnose(objective: &Loc<u64>, routes: &[Loc<Route>], vrp: &Vrp) -> Self {
        Self {
            objective: Self::objective(objective, routes, vrp),
            unknown_nodes: Self::unknown_nodes(routes, vrp),
            non_looping_routes: Self::non_looping_routes(routes, vrp),
            routes_over_capacity: Self::routes_over_capacity(routes, vrp),

            empty_routes: Self::empty_routes(routes, vrp),
            non_monotone_route_ids: Self::non_monotone_route_ids(routes),
            nodes_visited_repeatedly: Self::nodes_visited_repeatedly(routes, vrp),
        }
    }

    fn nodes_visited_repeatedly(routes: &[Loc<Route>], vrp: &Vrp) -> Vec<RepeatedlyVisitedNode> {
        let mut visited_nodes: BTreeMap<u32, Vec<Span>> = BTreeMap::new();
        for r in routes {
            for i in &r.indices {
                if **i != vrp.depot {
                    visited_nodes.entry(**i).or_insert(vec![]).push(i.span());
                }
            }
        }
        visited_nodes
            .into_iter()
            .filter(|(_k, v)| v.len() > 1)
            .map(|(node_id, from)| RepeatedlyVisitedNode { node_id, from })
            .collect()
    }

    fn non_monotone_route_ids(routes: &[Loc<Route>]) -> Vec<NonMonotoneRouteId> {
        let mut non_monotone_route_ids = vec![];
        let mut previous: Option<Loc<u32>> = None;
        for r in routes {
            match previous {
                None => {
                    if *r.id != 1 {
                        non_monotone_route_ids.push(NonMonotoneRouteId::StartNotOne(r.id.span()));
                    }
                }
                Some(previous) => {
                    if *r.id != *previous + 1 {
                        non_monotone_route_ids.push(NonMonotoneRouteId::IdJump {
                            previous_id: previous.span(),
                            current_id: r.id.span(),
                            expected: *previous + 1,
                            actual: *r.id,
                        });
                    }
                }
            }
            previous = Some(r.id);
        }
        non_monotone_route_ids
    }

    fn empty_routes(routes: &[Loc<Route>], vrp: &Vrp) -> BTreeMap<u32, EmptyRoute> {
        let mut empty_routes = BTreeMap::new();
        for r in routes {
            if r.indices.iter().all(|i| **i == vrp.depot) {
                empty_routes.insert(
                    *r.id,
                    EmptyRoute {
                        indices_span: r.indices_span(),
                    },
                );
            }
        }
        empty_routes
    }

    fn routes_over_capacity(routes: &[Loc<Route>], vrp: &Vrp) -> BTreeMap<u32, RouteOverCapacity> {
        let mut routes_over_capacity = BTreeMap::new();
        for r in routes {
            let route_load = r.indices.iter().fold(0, |acc, i| {
                acc + vrp.node_coords.get(i).map(|n| n.demand).unwrap_or_default()
            });
            if route_load > vrp.capacity {
                routes_over_capacity.insert(
                    *r.id,
                    RouteOverCapacity {
                        route_load,
                        capacity: vrp.capacity,
                        indices_span: r.indices_span(),
                    },
                );
            }
        }
        routes_over_capacity
    }

    fn non_looping_routes(routes: &[Loc<Route>], vrp: &Vrp) -> BTreeMap<u32, NonLoopingRoute> {
        let mut non_looping_routes = BTreeMap::new();
        for r in routes {
            if r.indices.is_empty() {
                continue;
            }
            let start = (vrp.depot != *r.indices[0]).then_some(r.indices[0].span());
            let end = (vrp.depot != *r.indices[r.indices.len() - 1])
                .then_some(r.indices[r.indices.len() - 1].span());
            if start.is_some() || end.is_some() {
                non_looping_routes.insert(*r.id, NonLoopingRoute::new(start, end));
            }
        }
        non_looping_routes
    }

    fn unknown_nodes(routes: &[Loc<Route>], vrp: &Vrp) -> BTreeMap<u32, IssuesWithinRoute> {
        let mut unknown_nodes = BTreeMap::new();
        for r in routes {
            for i in &r.indices {
                if !vrp.node_coords.contains_key(i) {
                    unknown_nodes
                        .entry(*r.id)
                        .or_insert_with(IssuesWithinRoute::new)
                        .issue_spans
                        .push(i.span());
                }
            }
        }
        unknown_nodes
    }

    fn objective(
        proposed_objective: &Loc<u64>,
        routes: &[Loc<Route>],
        vrp: &Vrp,
    ) -> Option<IncorrectObjective> {
        let mut objective = 0;
        let dist = match vrp.edge_weight_type {
            EdgeWeightType::Euclidian => dist_euc_2d,
            EdgeWeightType::Ceil => dist_ceil_2d,
            EdgeWeightType::Manhattan => dist_man_2d,
        };
        for r in routes {
            for i in r.indices.windows(2) {
                let Some(a) = vrp.node_coords.get(&*i[0]) else {
                    continue;
                };
                let Some(b) = vrp.node_coords.get(&*i[1]) else {
                    continue;
                };
                objective += dist(a, b);
            }
        }
        (objective != **proposed_objective).then_some(IncorrectObjective {
            proposed: *proposed_objective,
            calculated: objective,
        })
    }
}
impl SolutionDiagnostics {
    pub fn state(&self) -> SolutionState {
        if self.objective.is_none()
            && self.non_looping_routes.is_empty()
            && self.unknown_nodes.is_empty()
        {
            SolutionState::Valid
        } else {
            SolutionState::Invalid
        }
    }

    pub fn iter<'a>(&'a self) -> impl Iterator<Item = Diagnostic<'a>> {
        self.objective
            .iter()
            .map(Diagnostic::from)
            .chain(self.unknown_nodes.iter().map(Diagnostic::from))
            .chain(self.non_looping_routes.iter().map(Diagnostic::from))
            .chain(self.routes_over_capacity.iter().map(Diagnostic::from))
            .chain(self.empty_routes.iter().map(Diagnostic::from))
            .chain(self.non_monotone_route_ids.iter().map(Diagnostic::from))
            .chain(self.nodes_visited_repeatedly.iter().map(Diagnostic::from))
    }

    pub fn iter_batched<'a>(
        &'a self,
        batch_size: Option<usize>,
    ) -> impl Iterator<Item = BatchedDiagnostic<'a>> {
        let batch_size = batch_size.unwrap_or(usize::MAX);
        macro_rules! batch_list {
            ($field:ident, $kind:expr) => {
                let $field = (!self.$field.is_empty()).then(|| BatchedDiagnostic {
                    items: Box::new(
                        self.$field
                            .iter()
                            .take(batch_size)
                            .map(InnerDiagnostic::from),
                    ),
                    kind: $kind,
                    total: self.$field.len(),
                });
            };
        }

        let objective = self.objective.as_ref().map(|o| BatchedDiagnostic {
            items: Box::new(std::iter::once(InnerDiagnostic::from(o))),
            kind: DiagnosticKind::IncorrectObjective,
            total: 1,
        });
        batch_list!(unknown_nodes, DiagnosticKind::UnknownNodesInRoute);
        batch_list!(non_looping_routes, DiagnosticKind::NonLoopingRoute);
        batch_list!(routes_over_capacity, DiagnosticKind::EmptyRoute);
        batch_list!(empty_routes, DiagnosticKind::EmptyRoute);
        batch_list!(non_monotone_route_ids, DiagnosticKind::NonMonotoneRouteId);
        batch_list!(
            nodes_visited_repeatedly,
            DiagnosticKind::RepeatedlyVisitedNode
        );

        objective
            .into_iter()
            .chain(unknown_nodes)
            .chain(non_looping_routes)
            .chain(routes_over_capacity)
            .chain(empty_routes)
            .chain(non_monotone_route_ids)
            .chain(nodes_visited_repeatedly)
    }
}

fn dist_euc_2d(a: &NodeCoord, b: &NodeCoord) -> u64 {
    let dx = a.x.abs_diff(b.x) as f64;
    let dy = a.y.abs_diff(b.y) as f64;
    (dx * dx + dy * dy).sqrt().floor() as u64
}
fn dist_ceil_2d(a: &NodeCoord, b: &NodeCoord) -> u64 {
    let dx = a.x.abs_diff(b.x) as f64;
    let dy = a.y.abs_diff(b.y) as f64;
    (dx * dx + dy * dy).sqrt().ceil() as u64
}
fn dist_man_2d(a: &NodeCoord, b: &NodeCoord) -> u64 {
    let dx = a.x.abs_diff(b.x);
    let dy = a.y.abs_diff(b.y);
    (dx + dy) as u64
}

enum DiagnosticKind {
    ParseError,
    IncorrectObjective,
    UnknownNodesInRoute,
    NonLoopingRoute,
    RouteOverCapacity,
    EmptyRoute,
    NonMonotoneRouteId,
    RepeatedlyVisitedNode,
}
impl DiagnosticKind {
    pub fn summary(&self, count: usize) -> String {
        match self {
            DiagnosticKind::ParseError => {
                format!("The solution could not be parsed due to {count} errors.")
            }
            DiagnosticKind::IncorrectObjective => String::new(),
            DiagnosticKind::UnknownNodesInRoute => format!(
                "{count} routes contain unknown nodes; i.e. nodes that are not defined on the problem instance."
            ),
            DiagnosticKind::NonLoopingRoute => {
                format!("{count} routes do not form a loop starting and ending at the depot.")
            }
            DiagnosticKind::RouteOverCapacity => {
                format!("{count} routes exceed the given capacity.")
            }
            DiagnosticKind::EmptyRoute => {
                format!("{count} routes do not visit any nodes besides the depot.")
            }
            DiagnosticKind::NonMonotoneRouteId => {
                format!("{count} routes have unusual ids.")
            }
            DiagnosticKind::RepeatedlyVisitedNode => {
                format!("{count} nodes are visited more than once.")
            }
        }
    }
    pub fn severity(&self) -> Severity {
        match self {
            Self::ParseError => Severity::Error,

            Self::IncorrectObjective => Severity::Error,
            Self::UnknownNodesInRoute => Severity::Error,
            Self::NonLoopingRoute => Severity::Error,
            Self::RouteOverCapacity => Severity::Error,

            Self::EmptyRoute => Severity::Warning,
            Self::NonMonotoneRouteId => Severity::Warning,
            Self::RepeatedlyVisitedNode => Severity::Warning,
        }
    }
}
pub struct Diagnostic<'a> {
    inner: InnerDiagnostic<'a>,
}
impl<'a, T: Into<InnerDiagnostic<'a>>> From<T> for Diagnostic<'a> {
    fn from(value: T) -> Self {
        Self {
            inner: value.into(),
        }
    }
}
impl Diagnostic<'_> {
    pub fn message(&self) -> String {
        self.inner.message()
    }

    pub fn severity(&self) -> Severity {
        self.inner.severity()
    }
    pub fn write_source(&self, writer: impl Write, source: &SourceLayout2) -> std::io::Result<()> {
        self.inner.write_source(writer, source, self.severity())
    }
}
enum InnerDiagnostic<'a> {
    // Parsing Errors
    ParseError(&'a Loc<ParseSolutionError>),

    // Errors
    IncorrectObjective(&'a IncorrectObjective),
    UnknownNodesInRoute {
        route_id: &'a u32,
        issues: &'a IssuesWithinRoute,
    },
    NonLoopingRoute {
        route_id: &'a u32,
        issues: &'a NonLoopingRoute,
    },
    RouteOverCapacity {
        route_id: &'a u32,
        issue: &'a RouteOverCapacity,
    },

    // Warning
    EmptyRoute {
        route_id: &'a u32,
        issue: &'a EmptyRoute,
    },
    NonMonotoneRouteId {
        issue: &'a NonMonotoneRouteId,
    },
    RepeatedlyVisitedNode {
        issue: &'a RepeatedlyVisitedNode,
    },
}
impl InnerDiagnostic<'_> {
    pub fn kind(&self) -> DiagnosticKind {
        match self {
            InnerDiagnostic::ParseError(_) => DiagnosticKind::ParseError,

            InnerDiagnostic::IncorrectObjective(_) => DiagnosticKind::IncorrectObjective,
            InnerDiagnostic::UnknownNodesInRoute { .. } => DiagnosticKind::UnknownNodesInRoute,
            InnerDiagnostic::NonLoopingRoute { .. } => DiagnosticKind::NonLoopingRoute,
            InnerDiagnostic::RouteOverCapacity { .. } => DiagnosticKind::RouteOverCapacity,

            InnerDiagnostic::EmptyRoute { .. } => DiagnosticKind::EmptyRoute,
            InnerDiagnostic::NonMonotoneRouteId { .. } => DiagnosticKind::NonMonotoneRouteId,
            InnerDiagnostic::RepeatedlyVisitedNode { .. } => DiagnosticKind::RepeatedlyVisitedNode,
        }
    }
    pub fn severity(&self) -> Severity {
        self.kind().severity()
    }
    pub fn message(&self) -> String {
        match self {
            InnerDiagnostic::ParseError(e) => e.to_string(),
            InnerDiagnostic::IncorrectObjective(objective) => format!(
                "The given objective `{}` is incorrect. The objective should be `{}`",
                *objective.proposed, objective.calculated
            ),
            InnerDiagnostic::UnknownNodesInRoute { route_id, issues } => format!(
                "Route `{route_id}` contains {} unknown nodes, i.e. nodes that are not defined on the problem instance.",
                issues.issue_spans.len()
            ),
            InnerDiagnostic::NonLoopingRoute { route_id, issues } => {
                format!("Route `{route_id}` {} at the depot.", issues.problems())
            }
            InnerDiagnostic::RouteOverCapacity { route_id, issue } => {
                format!(
                    "Route `{route_id}` has a load of {}, which is greater than the stated capacity of {}.",
                    issue.route_load, issue.capacity
                )
            }
            InnerDiagnostic::EmptyRoute { route_id, .. } => {
                format!("Route `{route_id}` does not visit any nodes (besides the depot).")
            }
            InnerDiagnostic::NonMonotoneRouteId { issue } => match issue {
                NonMonotoneRouteId::StartNotOne(_) => {
                    "The id of the first route is expected to be 1.".to_string()
                }
                NonMonotoneRouteId::IdJump {
                    expected, actual, ..
                } => {
                    format!("Route `{actual}` does not have the expected id `{expected}`.")
                }
            },
            InnerDiagnostic::RepeatedlyVisitedNode { issue } => format!(
                "Node `{}` is visited more than once ({} times).",
                issue.node_id,
                issue.from.len()
            ),
        }
    }
    pub fn write_source(
        &self,
        writer: impl Write,
        source: &SourceLayout2,
        severity: Severity,
    ) -> std::io::Result<()> {
        match self {
            InnerDiagnostic::ParseError(e) => {
                write_diagnostic_at(writer, source, severity, &self.message(), e.span())
            }
            InnerDiagnostic::IncorrectObjective(objective) => write_diagnostic_at(
                writer,
                source,
                severity,
                &self.message(),
                objective.proposed.span(),
            ),
            InnerDiagnostic::UnknownNodesInRoute { issues, .. } => write_diagnostic_at_spans(
                writer,
                source,
                severity,
                &self.message(),
                &issues.issue_spans,
            ),
            InnerDiagnostic::NonLoopingRoute { issues, .. } => write_diagnostic_at_spans(
                writer,
                source,
                severity,
                &self.message(),
                &issues.spans(),
            ),
            InnerDiagnostic::RouteOverCapacity { issue, .. } => write_diagnostic_at(
                writer,
                source,
                severity,
                &self.message(),
                issue.indices_span,
            ),
            InnerDiagnostic::EmptyRoute { issue, .. } => write_diagnostic_at(
                writer,
                source,
                severity,
                &self.message(),
                issue.indices_span,
            ),
            InnerDiagnostic::NonMonotoneRouteId {
                issue: NonMonotoneRouteId::StartNotOne(span),
            } => write_diagnostic_at(writer, source, severity, &self.message(), *span),
            InnerDiagnostic::NonMonotoneRouteId {
                issue:
                    NonMonotoneRouteId::IdJump {
                        previous_id,
                        current_id,
                        ..
                    },
            } => write_diagnostic_at_spans(
                writer,
                source,
                severity,
                &self.message(),
                &[*previous_id, *current_id],
            ),
            InnerDiagnostic::RepeatedlyVisitedNode { issue } => {
                write_diagnostic_at_spans(writer, source, severity, &self.message(), &issue.from)
            }
        }
    }
}
impl<'a> From<&'a Loc<ParseSolutionError>> for InnerDiagnostic<'a> {
    fn from(value: &'a Loc<ParseSolutionError>) -> Self {
        Self::ParseError(value)
    }
}
impl<'a> From<&'a IncorrectObjective> for InnerDiagnostic<'a> {
    fn from(value: &'a IncorrectObjective) -> Self {
        Self::IncorrectObjective(value)
    }
}
impl<'a> From<(&'a u32, &'a IssuesWithinRoute)> for InnerDiagnostic<'a> {
    fn from((route_id, issues): (&'a u32, &'a IssuesWithinRoute)) -> Self {
        Self::UnknownNodesInRoute { route_id, issues }
    }
}
impl<'a> From<(&'a u32, &'a NonLoopingRoute)> for InnerDiagnostic<'a> {
    fn from((route_id, issues): (&'a u32, &'a NonLoopingRoute)) -> Self {
        Self::NonLoopingRoute { route_id, issues }
    }
}
impl<'a> From<(&'a u32, &'a RouteOverCapacity)> for InnerDiagnostic<'a> {
    fn from((route_id, issue): (&'a u32, &'a RouteOverCapacity)) -> Self {
        Self::RouteOverCapacity { route_id, issue }
    }
}
impl<'a> From<(&'a u32, &'a EmptyRoute)> for InnerDiagnostic<'a> {
    fn from((route_id, issue): (&'a u32, &'a EmptyRoute)) -> Self {
        Self::EmptyRoute { route_id, issue }
    }
}
impl<'a> From<&'a NonMonotoneRouteId> for InnerDiagnostic<'a> {
    fn from(issue: &'a NonMonotoneRouteId) -> Self {
        Self::NonMonotoneRouteId { issue }
    }
}
impl<'a> From<&'a RepeatedlyVisitedNode> for InnerDiagnostic<'a> {
    fn from(issue: &'a RepeatedlyVisitedNode) -> Self {
        Self::RepeatedlyVisitedNode { issue }
    }
}
pub struct BatchedDiagnostic<'a> {
    pub total: usize,
    kind: DiagnosticKind,
    items: Box<dyn Iterator<Item = InnerDiagnostic<'a>> + 'a>,
}
impl<'a> BatchedDiagnostic<'a> {
    pub fn summary(&self) -> String {
        self.kind.summary(self.total)
    }

    pub fn severity(&self) -> Severity {
        self.kind.severity()
    }
    pub fn diagnostics(self) -> impl Iterator<Item = Diagnostic<'a>> {
        self.items.map(Diagnostic::from)
    }
}
