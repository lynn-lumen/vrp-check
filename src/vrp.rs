use bevy_inspector_egui::InspectorOptions;
use std::{
    collections::HashMap,
    convert::Infallible,
    fmt::Display,
    num::ParseIntError,
    ops::{Deref, DerefMut},
    str::FromStr,
};
use thiserror::Error;

use bevy::{ecs::resource::Resource, platform::collections::HashSet, reflect::Reflect};

use crate::solution::{Solution, SolutionCheck};

#[derive(Debug, Clone, Resource)]
pub struct Vrp {
    pub instance: VrpInstance,
    pub meta: VrpMetadata,
}
impl Vrp {
    pub fn from_serialized(ser: String) -> Result<Self, VrpParseError> {
        let file = parse_vrp(ser)?;
        let mut node_coords = Vec::with_capacity(file.node_coords.len());
        for n in file.node_coords {
            let demand = file
                .demand
                .get(&n.kunden_nummer)
                .copied()
                .unwrap_or_default();
            node_coords.push(NodeCoord {
                kunden_nummer: n.kunden_nummer,
                x: n.x,
                y: n.y,
                demand,
            });
        }
        Ok(Self {
            meta: VrpMetadata {
                name: file.name.unwrap_or_default(),
                comment: file.comment.unwrap_or_default(),
            },
            instance: VrpInstance {
                edge_weight_type: file.edge_weight_type,
                node_coords,
                depot: file.depot,
                capacity: file.capacity,
            },
        })
    }
}
impl Deref for Vrp {
    type Target = VrpInstance;
    fn deref(&self) -> &Self::Target {
        &self.instance
    }
}
impl DerefMut for Vrp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.instance
    }
}

#[derive(Debug, Clone)]
pub struct VrpInstance {
    pub edge_weight_type: EdgeWeightType,
    pub node_coords: Vec<NodeCoord>,
    pub depot: u32,
    pub capacity: u32,
}
impl VrpInstance {
    pub fn comment_solution(&self, solution: &Solution) -> SolutionCheck {
        let mut routes_over_capacity = vec![];
        let objective = {
            let mut objective = 0;
            let dist = match self.edge_weight_type {
                EdgeWeightType::Euclidian => dist_euc_2d,
                EdgeWeightType::Ceil => dist_ceil_2d,
                EdgeWeightType::Manhattan => dist_man_2d,
            };
            for r in &solution.routes {
                let mut load = 0;
                for i in &r.indices {
                    let Some(a) = self.node_coords.iter().find(|n| n.kunden_nummer == *i) else {
                        continue;
                    };
                    load += a.demand;
                }
                if load > self.capacity {
                    routes_over_capacity.push((r.id, load));
                }

                for i in r.indices.windows(2) {
                    let Some(a) = self.node_coords.iter().find(|n| n.kunden_nummer == i[0]) else {
                        continue;
                    };
                    let Some(b) = self.node_coords.iter().find(|n| n.kunden_nummer == i[1]) else {
                        continue;
                    };
                    objective += dist(a, b);
                }
            }
            (objective != solution.objective).then_some(objective)
        };

        let mut nodes: HashMap<u32, HashSet<u32>> = self
            .node_coords
            .iter()
            .map(|n| (n.kunden_nummer, HashSet::new()))
            .collect();
        let mut unknown_nodes = vec![];
        let mut routes_with_duplicate_nodes = vec![];

        for route in &solution.routes {
            let mut indices = route.indices.clone();
            indices.sort();
            let (dedup, duplicates) = indices.partition_dedup();
            if !duplicates.is_empty() {
                routes_with_duplicate_nodes.push((route.id, duplicates.iter().copied().collect()));
            }

            for i in dedup {
                let Some(r) = nodes.get_mut(i) else {
                    unknown_nodes.push((route.id, *i));
                    continue;
                };

                r.insert(route.id);
            }
        }

        let unvisited: Vec<_> = nodes
            .iter()
            .filter(|(_k, v)| v.is_empty())
            .map(|(k, _v)| *k)
            .collect();
        let visited_by_many = nodes
            .iter()
            .filter(|(k, v)| v.len() > 1 && **k != self.depot)
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        SolutionCheck {
            objective,
            unknown_nodes,
            unvisited,
            visited_by_many,
            routes_with_duplicate_nodes,
            routes_over_capacity,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VrpMetadata {
    pub name: String,
    pub comment: String,
}
#[derive(Debug, Clone, Copy, Reflect, InspectorOptions)]
pub struct NodeCoord {
    pub kunden_nummer: u32,
    pub x: u32,
    pub y: u32,
    pub demand: u32,
}

#[derive(Debug, Clone)]
struct VrpFile {
    name: Option<String>,
    comment: Option<String>,
    #[allow(unused)]
    r#type: VrpType,
    #[allow(unused)]
    dimension: Option<usize>,
    edge_weight_type: EdgeWeightType,
    capacity: u32,
    node_coords: Vec<NodeCoordFile>,
    demand: HashMap<u32, u32>,
    depot: u32,
}

#[derive(Debug, Clone, Copy)]
enum VrpType {
    Cvrp,
}
impl FromStr for VrpType {
    type Err = ParseVrpTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "CVRP" => Ok(Self::Cvrp),
            "" => Err(Self::Err::Empty),
            _ => Err(Self::Err::Unknown(s.to_owned())),
        }
    }
}
#[derive(Debug, Clone, Error)]
pub enum ParseVrpTypeError {
    #[error("The problem-type may not be empty.")]
    Empty,
    #[error("The problem-type '{0}' is not known. Valid problem-types are <CVRP>.")]
    Unknown(String),
}

#[derive(Debug, Clone, Copy)]
pub enum EdgeWeightType {
    Euclidian,
    Ceil,
    Manhattan,
}
impl Display for EdgeWeightType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            EdgeWeightType::Euclidian => "Euclidian",
            EdgeWeightType::Ceil => "Cail",
            EdgeWeightType::Manhattan => "Manhattan",
        })
    }
}
impl FromStr for EdgeWeightType {
    type Err = ParseEdgeWeightTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "EUC_2D" => Ok(Self::Euclidian),
            "CEIL_2D" => Ok(Self::Ceil),
            "MAN_2D" => Ok(Self::Manhattan),
            "" => Err(Self::Err::Empty),
            _ => Err(Self::Err::Unknown(s.to_owned())),
        }
    }
}
#[derive(Debug, Clone, Error)]
pub enum ParseEdgeWeightTypeError {
    #[error("The edge-weight-type may not be empty.")]
    Empty,
    #[error(
        "The edge-weight-type '{0}' is not known. Valid edge-weight-types are <EUC_2D> <CEIL_2D> <MAN_2D>."
    )]
    Unknown(String),
}

#[derive(Debug, Clone, Copy)]
struct NodeCoordFile {
    kunden_nummer: u32,
    x: u32,
    y: u32,
}
impl FromStr for NodeCoordFile {
    type Err = ParseNodeCoordError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let values: Vec<_> = s.split_ascii_whitespace().collect();
        match *values.as_slice() {
            [] => Err(Self::Err::Empty),
            [kunden_nummer, x, y] => {
                let kunden_nummer = kunden_nummer
                    .parse()
                    .map_err(|err| ParseNodeCoordError::ParseIntError("Kunden-Nummer", err))?;
                let x = x
                    .parse()
                    .map_err(|err| ParseNodeCoordError::ParseIntError("x", err))?;
                let y = y
                    .parse()
                    .map_err(|err| ParseNodeCoordError::ParseIntError("y", err))?;
                Ok(NodeCoordFile {
                    kunden_nummer,
                    x,
                    y,
                })
            }
            _ => Err(Self::Err::InvalidFieldCount(values.len())),
        }
    }
}
#[derive(Debug, Clone, Error)]
pub enum ParseNodeCoordError {
    #[error("The node-coord was empty.")]
    Empty,
    #[error("The node-coord was defined with {0} values but 3 were expected.")]
    InvalidFieldCount(usize),
    #[error("The node-coords {0} value could not be parsed: {1}")]
    ParseIntError(&'static str, ParseIntError),
}

fn parse_vrp(ser: String) -> Result<VrpFile, VrpParseError> {
    enum ParseSection {
        None,
        NodeCoords,
        Demand,
        Depot,
    }
    let mut section = ParseSection::None;

    let mut name = None;
    let mut comment: Option<String> = None;
    let mut r#type = None;
    let mut dimension = None;
    let mut edge_weight_type = None;
    let mut capacity = None;
    let mut node_coords = None;
    let mut demand: Option<HashMap<u32, u32>> = None;
    let mut depot = None;
    for line in ser.lines() {
        match line.split(':').next().unwrap().trim() {
            "NAME" => {
                section = ParseSection::None;
                try_assign_inline(&mut name, line, "NAME")?;
            }
            "COMMENT" => {
                section = ParseSection::None;

                let value = line.split(':').nth(1).unwrap().trim();

                if let Some(comment) = &mut comment {
                    comment.push('\n');
                    comment.push_str(value);
                } else {
                    comment = Some(value.to_owned());
                };
            }
            "TYPE" => {
                section = ParseSection::None;
                try_assign_inline(&mut r#type, line, "TYPE")?;
            }
            "DIMENSION" => {
                section = ParseSection::None;
                try_assign_inline(&mut dimension, line, "DIMENSION")?;
                if node_coords.is_none() {
                    node_coords = Some(Vec::with_capacity(dimension.unwrap()));
                };
                if demand.is_none() {
                    demand = Some(HashMap::with_capacity(dimension.unwrap()));
                }
            }
            "EDGE_WEIGHT_TYPE" => {
                section = ParseSection::None;
                try_assign_inline(&mut edge_weight_type, line, "EDGE_WEIGHT_TYPE")?;
            }
            "CAPACITY" => {
                section = ParseSection::None;
                try_assign_inline(&mut capacity, line, "CAPACITY")?;
            }
            "NODE_COORD_SECTION" => {
                section = ParseSection::NodeCoords;
            }
            "DEMAND_SECTION" => {
                section = ParseSection::Demand;
            }
            "DEPOT_SECTION" => {
                section = ParseSection::Depot;
            }
            "EOF" => break,
            _ if line.is_empty() => (),
            _ => match section {
                ParseSection::None => return Err(VrpParseError::InvalidToken(line.to_owned())),
                ParseSection::NodeCoords => {
                    node_coords.get_or_insert(vec![]).push(
                        NodeCoordFile::from_str(line)
                            .map_err(VrpParseError::ParseNodeCoordError)?,
                    );
                }
                ParseSection::Demand => {
                    let values: Vec<_> = line.split_ascii_whitespace().collect();
                    match *values.as_slice() {
                        [kunden_nummer, demand_value] => {
                            let kunden_nummer = kunden_nummer.parse().map_err(|err| {
                                VrpParseError::ParseDemandError("Kunden-Nummer", err)
                            })?;
                            let demand_value = demand_value
                                .parse()
                                .map_err(|err| VrpParseError::ParseDemandError("Demand", err))?;
                            let stale = demand
                                .get_or_insert_default()
                                .insert(kunden_nummer, demand_value);
                            if stale.is_some() {
                                return Err(VrpParseError::DuplicateDemand(kunden_nummer));
                            }
                        }
                        _ => {
                            return Err(VrpParseError::InvalidDemandError(values.len()));
                        }
                    }
                }
                ParseSection::Depot => {
                    if line.trim() == "-1" {
                        section = ParseSection::None;
                        continue; // The list of depots is terminated by -1
                    }
                    if depot.is_some() {
                        println!("Ignored duplicate depot:\n\t{line}");
                        continue;
                    }
                    let value = line.trim().parse().map_err(VrpParseError::from)?;

                    depot = Some(value);
                }
            },
        }
    }

    if let Some(dimension) = dimension
        && let Some(node_coords) = &node_coords
        && dimension != node_coords.len()
    {
        return Err(VrpParseError::DimensionMismatch(
            dimension,
            node_coords.len(),
        ));
    }

    Ok(VrpFile {
        name,
        comment,
        r#type: r#type.ok_or(VrpParseError::Missing("TYPE"))?,
        dimension,
        edge_weight_type: edge_weight_type.ok_or(VrpParseError::Missing("EDGE_WEIGHT_TYPE"))?,
        capacity: capacity.ok_or(VrpParseError::Missing("CAPACITY"))?,
        node_coords: node_coords.ok_or(VrpParseError::Missing("NODE_COORD_SECTION"))?,
        demand: demand.ok_or(VrpParseError::Missing("DEMAND_SECTION"))?,
        depot: depot.ok_or(VrpParseError::Missing("DEPOT_SECTION"))?,
    })
}

fn try_assign_inline<T: FromStr>(
    field: &mut Option<T>,
    ser: &str,
    field_name: &'static str,
) -> Result<(), VrpParseError>
where
    VrpParseError: From<T::Err>,
{
    let value = ser.split(':').nth(1).unwrap().trim();
    let value = T::from_str(value).map_err(VrpParseError::from)?;

    if field.is_some() {
        return Err(VrpParseError::DuplicateDefinition(field_name));
    }
    *field = Some(value);
    Ok(())
}

#[derive(Debug, Clone, Error)]
pub enum VrpParseError {
    #[error("The VRP-Problem defined multiple values for '{0}' when only one value is allowed.")]
    DuplicateDefinition(&'static str),
    #[error("The VRP-Problem did not define a value for the required value '{0}'.")]
    Missing(&'static str),
    #[error("The VRP-Problem conatains an invalid token: {0}.")]
    InvalidToken(String),
    #[error("The VRP-Problem defined a dimension of {0} but contained {1} nodes.")]
    DimensionMismatch(usize, usize),
    #[error("The VRP-Problem defined the demand for the node {0} multiple times.")]
    DuplicateDemand(u32),

    #[error("The VRP-Problem defined an integer that could not be parsed: {0}")]
    InvalidDepot(ParseIntError),
    #[error("The VRP-Problem defined an edge-weight-type that could not be parsed: {0}")]
    ParseEdgeWeightTypeError(ParseEdgeWeightTypeError),
    #[error("The VRP-Problem defined a problem-type that could not be parsed: {0}")]
    ParseVrpTypeError(ParseVrpTypeError),
    #[error("The VRP-Problem defined a node-coordinate that could not be parsed: {0}")]
    ParseNodeCoordError(ParseNodeCoordError),
    #[error("The VRP-Problem defined a demand with a {0} that could not be parsed: {1}")]
    ParseDemandError(&'static str, ParseIntError),
    #[error("The VRP-Problem defined a demand with {0} values but 2 were expected.")]
    InvalidDemandError(usize),
}
impl From<Infallible> for VrpParseError {
    fn from(_value: Infallible) -> Self {
        unreachable!()
    }
}
impl From<ParseIntError> for VrpParseError {
    fn from(value: ParseIntError) -> Self {
        Self::InvalidDepot(value)
    }
}
impl From<ParseEdgeWeightTypeError> for VrpParseError {
    fn from(value: ParseEdgeWeightTypeError) -> Self {
        Self::ParseEdgeWeightTypeError(value)
    }
}
impl From<ParseVrpTypeError> for VrpParseError {
    fn from(value: ParseVrpTypeError) -> Self {
        Self::ParseVrpTypeError(value)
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
