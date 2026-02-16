use std::{
    fmt::Display,
    num::ParseIntError,
    ops::{Deref, DerefMut},
};

use bevy::{platform::collections::HashSet, reflect::Reflect};
use thiserror::Error;

use crate::{
    check::SolutionDiagnostics,
    parse::{Layout, Loc},
    vrp::Vrp,
};

#[derive(Debug, Clone, Default, Reflect)]
pub struct Solution {
    pub objective: u64,
    pub routes: Vec<Route>,
}
impl Solution {
    pub fn from_serialized(ser: String) -> Result<Self, ParseSolutionError> {
        let mut lines = ser.lines();
        let mut routes = vec![];
        let objective = parse_objective(lines.next())?;
        for l in lines {
            if l.is_empty() {
                break;
            }
            routes.push(parse_route(l)?);
        }

        Ok(Solution { objective, routes })
    }
}

#[derive(Debug, Clone, Default, Reflect)]
pub struct Route {
    pub id: u32,
    pub indices: Vec<u32>,
}
impl Deref for Route {
    type Target = Vec<u32>;
    fn deref(&self) -> &Self::Target {
        &self.indices
    }
}
impl DerefMut for Route {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.indices
    }
}

fn parse_route(route: &str) -> Result<Route, ParseSolutionError> {
    let mut tokens = route.trim().split_ascii_whitespace();
    let start = tokens.next();
    if start != Some("ROUTE") {
        return Err(ParseSolutionError::UnexpectedToken(
            start.unwrap_or_default().to_owned(),
            "<ROUTE>",
        ));
    }

    let id = tokens
        .next()
        .unwrap_or_default()
        .parse()
        .map_err(ParseSolutionError::ParseRouteId)?;
    let mut indices = vec![];
    for idx in tokens {
        indices.push(idx.parse().map_err(ParseSolutionError::ParseRouteStop)?);
    }
    Ok(Route { indices, id })
}
fn parse_objective(objective: Option<&str>) -> Result<u64, ParseSolutionError> {
    let Some(objective) = objective else {
        return Err(ParseSolutionError::MissingObjective);
    };
    let mut tokens = objective.trim().split_ascii_whitespace();
    let start = tokens.next();
    if start != Some("OBJECTIVE") {
        return Err(if let Some(start) = start {
            ParseSolutionError::UnexpectedToken(start.to_owned(), "<OBJECTIVE>")
        } else {
            ParseSolutionError::MissingObjective
        });
    }

    let objective = tokens
        .next()
        .unwrap_or_default()
        .parse()
        .map_err(ParseSolutionError::ParseObjective)?;
    if let Some(end) = tokens.next() {
        return Err(ParseSolutionError::UnexpectedToken(
            end.to_owned(),
            " no token ",
        ));
    }
    Ok(objective)
}

#[derive(Debug, Clone, Default)]
pub struct SolutionCheck {
    /// If this value is Some, the objective given by the solution is different from the one computed here.
    pub objective: Option<u64>,
    /// A list of ids of nodes referenced by the solution, that did not exist in the problem.
    pub unknown_nodes: Vec<(u32, u32)>,
    /// A list of ids of nodes that were not visited by the solution.
    pub unvisited: Vec<u32>,
    /// A list of ids of routes exceeding the capacity and their capacities.
    pub routes_over_capacity: Vec<(u32, u32)>,
    /// A list of ids of routes and the nodes that route visited multiple times.
    ///
    /// This does not indicate an invalid solution, but it does make the solution suboptimal.
    pub routes_with_duplicate_nodes: Vec<(u32, HashSet<u32>)>,
    /// A list of ids of nodes that were visited by more than one route (excluding the depot).
    ///
    /// This does not indicate an invalid solution, but it does make the solution suboptimal.
    pub visited_by_many: Vec<(u32, HashSet<u32>)>,
}
impl SolutionCheck {
    pub fn state(&self) -> State {
        if self.objective.is_some()
            || !self.unknown_nodes.is_empty()
            || !self.unvisited.is_empty()
            || !self.routes_over_capacity.is_empty()
        {
            State::Invalid
        } else if !self.routes_with_duplicate_nodes.is_empty() || !self.visited_by_many.is_empty() {
            State::Warned
        } else {
            State::Valid
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Valid = 0,
    Warned = 1,
    Invalid = 2,
    Unparsable = 3,
}
impl State {
    pub fn is_ok(&self) -> bool {
        matches!(self, State::Valid | State::Warned)
    }
}
impl Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Valid => "valid",
            Self::Warned => "valid with warnings",
            Self::Invalid => "invalid",
            Self::Unparsable => "unparsable",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Solution2 {
    source_layout: Layout,
    pub content: SolutionContent,
}
impl Solution2 {
    pub fn parse(source: String, vrp: &Vrp) -> Self {
        let layout = Layout::new(source);
        let mut lines = layout.lines();

        let mut errors = vec![];
        let objective = match objective(lines.next()) {
            Ok(obj) => Some(obj),
            Err(err) => {
                errors.push(err);
                None
            }
        };
        let mut routes = vec![];
        for line in lines {
            if line.trim().is_empty() {
                break;
            }
            match route(line) {
                Ok(route) => routes.push(route),
                Err(err) => errors.extend_from_slice(&err),
            }
        }

        Solution2 {
            source_layout: layout,
            content: if errors.is_empty() {
                let objective = objective.unwrap();
                SolutionContent::Parsed {
                    diagnostics: SolutionDiagnostics::diagnose(&objective, &routes, vrp),
                    objective,
                    routes,
                }
            } else {
                SolutionContent::Unparsable { errors }
            },
        }
    }

    pub fn objective(&self) -> Option<u64> {
        match &self.content {
            SolutionContent::Parsed { objective, .. } => Some(**objective),
            _ => None,
        }
    }

    pub fn state(&self) -> State {
        match &self.content {
            SolutionContent::Parsed { diagnostics, .. } => diagnostics.state(),
            SolutionContent::Unparsable { .. } => State::Unparsable,
        }
    }

    pub fn print_diagnostics(&self) {
        match &self.content {
            SolutionContent::Parsed { diagnostics, .. } => {
                diagnostics.print(&self.source_layout);
            }
            SolutionContent::Unparsable { errors } => {
                for err in errors {
                    self.source_layout.print_diagnostic_error(err);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum SolutionContent {
    Parsed {
        objective: Loc<u64>,
        routes: Vec<Loc<Route2>>,
        diagnostics: SolutionDiagnostics,
    },
    Unparsable {
        errors: Vec<Loc<ParseSolutionError>>,
    },
}

#[derive(Debug, Clone)]
pub struct Route2 {
    pub id: Loc<u32>,
    pub indices: Vec<Loc<u32>>,
}

fn route(source: Loc<&str>) -> Result<Loc<Route2>, Vec<Loc<ParseSolutionError>>> {
    let mut tokens = source.tokens();
    let token = tokens.next().unwrap();
    if *token != "ROUTE" {
        return Err(vec![token.replace(ParseSolutionError::UnexpectedToken(
            token.to_string(),
            "ROUTE",
        ))]);
    }

    let mut values: Vec<_> = tokens.map(|t| t.parse()).collect();
    if values.is_empty() {
        return Err(vec![Loc::new(
            ParseSolutionError::MissingRouteId,
            source.end(),
        )]);
    }
    let id = values.remove(0);
    let (indices, errors) = split_errors(values);
    let mut errors: Vec<Loc<ParseSolutionError>> = errors
        .into_iter()
        .map(|err: Loc<ParseIntError>| err.map(ParseSolutionError::ParseRouteStop))
        .collect();

    if let Ok(id) = id
        && errors.is_empty()
    {
        Ok(source.replace(Route2 { id, indices }))
    } else {
        if let Err(id_err) = id {
            errors.insert(0, id_err.map(ParseSolutionError::ParseRouteId));
        }
        Err(errors)
    }
}
fn objective(source: Option<Loc<&str>>) -> Result<Loc<u64>, Loc<ParseSolutionError>> {
    if let Some(source) = source {
        let mut tokens = source.tokens();
        let Some(token) = tokens.next() else {
            return Err(source.replace(ParseSolutionError::MissingObjective));
        };
        if *token != "OBJECTIVE" {
            return Err(token.replace(ParseSolutionError::UnexpectedToken(
                token.to_string(),
                "OBJECTIVE",
            )));
        }

        let objective: Loc<u64> = match tokens.next().map(|t| t.parse()) {
            Some(Ok(objective)) => objective,
            Some(Err(err)) => {
                return Err(err.map(ParseSolutionError::ParseObjective));
            }
            None => {
                return Err(Loc::new(
                    ParseSolutionError::MissingObjectiveValue,
                    source.end(),
                ));
            }
        };
        if let Some(token) = tokens.next() {
            Err(token.replace(ParseSolutionError::UnexpectedToken(
                token.to_string(),
                "<no token>",
            )))
        } else {
            Ok(objective)
        }
    } else {
        Err(Loc::detached(ParseSolutionError::MissingObjective))
    }
}

fn split_errors<T, E>(values: Vec<Result<T, E>>) -> (Vec<T>, Vec<E>) {
    let mut vs = Vec::with_capacity(values.len());
    let mut es = vec![];
    for v in values {
        match v {
            Ok(v) => vs.push(v),
            Err(e) => es.push(e),
        }
    }
    (vs, es)
}

#[derive(Debug, Clone, Error)]
pub enum ParseSolutionError {
    #[error("The solution did not specify an objective.")]
    MissingObjective,
    #[error("An objective was declared but no value was given.")]
    MissingObjectiveValue,
    #[error("The objective could not be parsed: {0}")]
    ParseObjective(ParseIntError),

    #[error("A route was declared but no id was provided")]
    MissingRouteId,
    #[error("The route id could not be parsed: {0}")]
    ParseRouteId(ParseIntError),
    #[error("An index of a route could not be parsed: {0}")]
    ParseRouteStop(ParseIntError),

    #[error("The token '{0}' is not expected here. {1} was expected.")]
    UnexpectedToken(String, &'static str),
}
