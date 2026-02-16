use std::collections::BTreeMap;

use crate::{
    parse::{Loc, SourceLayout, Span},
    solution::{Route, SolutionState},
    vrp::{EdgeWeightType, NodeCoord, Vrp},
};

#[derive(Debug, Clone, Copy)]
struct IncorrectObjective {
    proposed: Loc<u64>,
    calculated: u64,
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
    unknown_nodes: BTreeMap<u32, IssuesWithinRoute>,
    non_looping_routes: BTreeMap<u32, NonLoopingRoute>,

    // Warnings
    /// Routes that do not include any nodes beside the depot are probably unintentional.
    empty_routes: BTreeMap<u32, Span>,
}
impl SolutionDiagnostics {
    pub fn diagnose(objective: &Loc<u64>, routes: &[Loc<Route>], vrp: &Vrp) -> Self {
        let unknown_nodes = Self::unknown_nodes(routes, vrp);
        let non_looping_routes = Self::non_looping_routes(routes, vrp);
        let objective = Self::objective(objective, routes, vrp);
        let empty_routes = Self::empty_routes(routes, vrp);
        Self {
            objective,
            unknown_nodes,
            non_looping_routes,
            empty_routes,
        }
    }

    fn empty_routes(routes: &[Loc<Route>], vrp: &Vrp) -> BTreeMap<u32, Span> {
        let mut empty_routes = BTreeMap::new();
        for r in routes {
            if r.indices.iter().all(|i| **i == vrp.depot) {
                empty_routes.insert(*r.id, r.indices_span());
            }
        }
        empty_routes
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
                if !vrp.node_coords.iter().any(|n| n.kunden_nummer == **i) {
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
                let Some(a) = vrp.node_coords.iter().find(|n| n.kunden_nummer == *i[0]) else {
                    continue;
                };
                let Some(b) = vrp.node_coords.iter().find(|n| n.kunden_nummer == *i[1]) else {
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
    pub fn print(&self, layout: &SourceLayout) {
        if let Some(objective) = self.objective {
            layout.print_error_at(
                &format!(
                    "The given objective `{}` is incorrect. The objective should be `{}`",
                    *objective.proposed, objective.calculated
                ),
                objective.proposed.span(),
            );
        }
        for (route_id, issues) in &self.unknown_nodes {
            layout.print_error_at_spans(&format!("Route `{route_id}` contains {} unknown nodes, i.e. nodes that are not defined on the problem instance.", issues.issue_spans.len()), issues.issue_spans.iter().copied());
        }
        for (route_id, route) in &self.non_looping_routes {
            layout.print_error_at_spans(
                &format!("Route `{route_id}` {} at the depot.", route.problems()),
                route.spans().into_iter(),
            );
        }
        for (route_id, span) in &self.empty_routes {
            layout.print_warning_at(
                &format!("Route `{route_id}` does not visit any nodes (besides the depot)."),
                *span,
            );
        }
    }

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
}

fn dist_euc_2d(a: &NodeCoord, b: &NodeCoord) -> u64 {
    let dx = a.x.abs_diff(b.x) as f64;
    let dy = a.y.abs_diff(b.y) as f64;
    (dx * dx + dy * dy).sqrt().round() as u64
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
