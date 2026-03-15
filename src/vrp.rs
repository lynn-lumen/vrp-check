use std::{
    collections::HashMap,
    convert::Infallible,
    fmt::Display,
    hash::{BuildHasher, Hash},
    num::ParseIntError,
    ops::{Deref, DerefMut},
    str::FromStr,
};
use thiserror::Error;

use bevy::{ecs::resource::Resource, math::Vec2, platform::hash::FixedHasher, reflect::Reflect};

#[derive(Debug, Clone, Resource, Hash)]
pub struct Vrp {
    pub vrp_name: String,
    pub instance: VrpInstance,
    pub meta: VrpMetadata,
}
impl Vrp {
    pub fn from_serialized(ser: String, vrp_name: String) -> Result<Self, VrpParseError> {
        let file = parse_vrp(ser)?;
        let mut node_coords =
            HashMap::with_capacity_and_hasher(file.node_coords.len(), FixedHasher);
        let mut kunden_nummer_coords =
            HashMap::with_capacity_and_hasher(file.node_coords.len(), FixedHasher);
        for n in file.node_coords {
            let demand = file
                .demand
                .get(&n.kunden_nummer)
                .copied()
                .unwrap_or_default();
            node_coords.insert(
                n.kunden_nummer,
                NodeCoord {
                    kunden_nummer: n.kunden_nummer,
                    x: n.x,
                    y: n.y,
                    demand,
                },
            );
            kunden_nummer_coords.insert(n.kunden_nummer, Vec2::new(n.x as f32, n.y as f32));
        }
        Ok(Self {
            vrp_name,
            meta: VrpMetadata {
                name: file.name.unwrap_or_default(),
                comment: file.comment.unwrap_or_default(),
            },
            instance: VrpInstance {
                edge_weight_type: file.edge_weight_type,
                node_coords,
                depot: file.depot,
                capacity: file.capacity,

                kunden_nummer_coords,
            },
        })
    }

    pub fn node_coord(&self, kunden_nummer: u32) -> Vec2 {
        self.kunden_nummer_coords
            .get(&kunden_nummer)
            .copied()
            .unwrap_or(Vec2::NAN)
    }

    pub fn hashed_id(&self) -> u64 {
        FixedHasher.hash_one(self)
    }

    pub fn to_vrp_string(&self) -> String {
        let mut result = String::new();
        result.push_str(&format!("NAME : {}\n", self.meta.name));
        for line in self.meta.comment.lines() {
            result.push_str(&format!("COMMENT : {}\n", line));
        }
        result.push_str("TYPE : CVRP\n");
        result.push_str(&format!("DIMENSION : {}\n", self.node_coords.len()));
        result.push_str(&format!(
            "EDGE_WEIGHT_TYPE : {}\n",
            match self.edge_weight_type {
                EdgeWeightType::Ceil => "CEIL_2D",
                EdgeWeightType::Euclidian => "EUC_2D",
                EdgeWeightType::Manhattan => "MAN_2D",
            }
        ));
        result.push_str(&format!("CAPACITY : {}\n", self.capacity));
        result.push_str("NODE_COORD_SECTION\n");
        for n in self.node_coords.values() {
            result.push_str(&format!("{} {} {}\n", n.kunden_nummer, n.x, n.y));
        }
        result.push_str("DEMAND_SECTION\n");
        for n in self.node_coords.values() {
            result.push_str(&format!("{} {}\n", n.kunden_nummer, n.demand));
        }
        result.push_str("DEPOT_SECTION\n");
        result.push_str(&format!("\t{}\n\t-1\nEOF\n", self.depot));

        result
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
    pub node_coords: HashMap<u32, NodeCoord, FixedHasher>,
    pub depot: u32,
    pub capacity: u32,

    kunden_nummer_coords: HashMap<u32, Vec2, FixedHasher>,
}
impl Hash for VrpInstance {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.edge_weight_type.hash(state);
        for (k, v) in &self.node_coords {
            k.hash(state);
            v.x.to_ne_bytes().hash(state);
            v.y.to_ne_bytes().hash(state);
        }
        self.depot.hash(state);
        self.capacity.hash(state);
        for (k, v) in &self.kunden_nummer_coords {
            k.hash(state);
            v.x.to_ne_bytes().hash(state);
            v.y.to_ne_bytes().hash(state);
        }
    }
}

#[derive(Debug, Clone, Hash)]
pub struct VrpMetadata {
    pub name: String,
    pub comment: String,
}
#[derive(Debug, Clone, Copy, Hash, Reflect)]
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
    demand: HashMap<u32, u32, FixedHasher>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    let mut demand: Option<HashMap<u32, u32, FixedHasher>> = None;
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
                    demand = Some(HashMap::with_capacity_and_hasher(
                        dimension.unwrap(),
                        FixedHasher,
                    ));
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
