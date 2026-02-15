use std::{
    fmt::Display,
    num::ParseIntError,
    ops::{Deref, DerefMut},
};

use bevy::{platform::collections::HashSet, reflect::Reflect};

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

#[derive(Debug, Clone)]
pub enum ParseSolutionError {
    MissingObjective,
    ParseObjective(ParseIntError),

    ParseRouteId(ParseIntError),
    ParseRouteStop(ParseIntError),

    UnexpectedToken(String, &'static str),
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

#[derive(Debug, Clone, Copy)]
pub enum State {
    Valid,
    Warned,
    Invalid,
}
impl Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Valid => "valid",
            Self::Warned => "valid with warnings",
            Self::Invalid => "invalid",
        })
    }
}
