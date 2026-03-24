use std::{
    collections::HashMap,
    convert::Infallible,
    fmt::Display,
    hash::{BuildHasher, Hash},
    num::ParseIntError,
    ops::{Deref, DerefMut},
    path::PathBuf,
    str::FromStr,
};
use thiserror::Error;

use bevy::{
    ecs::resource::Resource,
    math::{IVec2, Vec2},
    platform::hash::FixedHasher,
    reflect::Reflect,
};

use crate::{
    diagnostics::{Severity, write_diagnostic_at, write_diagnostic_at_spans},
    parsing::{Line, Loc, SourceLayout, Span},
};

#[derive(Debug)]
struct IAabb {
    pub min: IVec2,
    pub max: IVec2,
}
impl IAabb {
    pub fn from_point(p: IVec2) -> Self {
        Self { min: p, max: p }
    }
    pub fn grow_to_contain(&mut self, p: IVec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
}

#[derive(Debug, Clone, Resource, Hash)]
pub struct Vrp {
    pub vrp_name: String,
    pub instance: VrpInstance,
    pub meta: VrpMetadata,

    aabb_center: IVec2,
    pub bounding_radius: i32,
}
impl Vrp {
    pub fn from_serialized(
        ser: String,
        vrp_name: String,
        _path: PathBuf,
    ) -> Result<Self, VrpErrorCollection> {
        let source = SourceLayout::new(&ser);
        //  _ = source.set_source_file(path);
        let file = match Vrp2::from_serialized(&source, source.iter_lines_from(Line::from(0))) {
            Ok(f) => f,
            Err(errors) => return Err(VrpErrorCollection { source, errors }),
        };

        let mut node_coords =
            HashMap::with_capacity_and_hasher(file.node_coords.len(), FixedHasher);
        let mut kunden_nummer_coords =
            HashMap::with_capacity_and_hasher(file.node_coords.len(), FixedHasher);
        let mut aabb = IAabb::from_point(
            file.node_coords
                .first()
                .map(|n| IVec2::new(n.x, n.y))
                .unwrap(),
        );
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
            aabb.grow_to_contain(IVec2::new(n.x, n.y));
        }
        let aabb_center = (aabb.max + aabb.min) / 2;
        let bounding_radius = (aabb.max - aabb_center).as_dvec2().length().ceil() as i32;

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
            aabb_center,
            bounding_radius,
        })
    }

    pub fn node_coord(&self, kunden_nummer: u32) -> Vec2 {
        self.kunden_nummer_coords
            .get(&kunden_nummer)
            .copied()
            .unwrap_or(Vec2::NAN)
    }

    pub fn display_coord(&self, kunden_nummer: u32) -> Vec2 {
        let p = self.node_coord(kunden_nummer);
        p - self.aabb_center.as_vec2()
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
    pub x: i32,
    pub y: i32,
    pub demand: u32,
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
    x: i32,
    y: i32,
}
impl NodeCoordFile {
    fn from_loc_str(s: Loc<&str>) -> Result<Self, Loc<ParseNodeCoordError>> {
        let tokens: Vec<_> = s.tokens().collect();
        match *tokens.as_slice() {
            [] => Err(Loc::new(ParseNodeCoordError::Empty, s.span())),
            [kunden_nummer, x, y] => {
                let kunden_nummer: u32 =
                    *kunden_nummer.parse().map_err(|err: Loc<ParseIntError>| {
                        err.map(|err| ParseNodeCoordError::ParseIntError("Kunden-Nummer", err))
                    })?;
                let x = *x.parse().map_err(|err: Loc<ParseIntError>| {
                    err.map(|err| ParseNodeCoordError::ParseIntError("x", err))
                })?;
                let y = *y.parse().map_err(|err: Loc<ParseIntError>| {
                    err.map(|err| ParseNodeCoordError::ParseIntError("y", err))
                })?;
                Ok(NodeCoordFile {
                    kunden_nummer,
                    x,
                    y,
                })
            }
            _ => Err(Loc::new(
                ParseNodeCoordError::InvalidFieldCount(tokens.len()),
                s.span(),
            )),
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

fn try_assign_inline<T: FromStr>(
    field: &mut Option<Loc<T>>,
    ser: Loc<&str>,
    field_name: &'static str,
    err_map: impl FnOnce(Loc<T::Err>) -> VrpParseError2,
) -> Result<(), VrpParseError2> {
    let mut value = None;
    let mut select_next = false;
    for t in ser.tokens() {
        if select_next {
            value = Some(t);
            break;
        }
        if t.trim().ends_with(':') {
            select_next = true;
        }
    }
    let Some(value) = value else {
        return Err(VrpParseError2::MissingInlineDefinition {
            field_name,
            span: ser.span(),
        });
    };
    let value: Loc<T> = value.parse().map_err(err_map)?;

    if let Some(field) = field {
        Err(VrpParseError2::DuplicateDefinition {
            field_name,
            current: ser.span(),
            first_definition: field.span(),
        })
    } else {
        *field = Some(value);
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Vrp2 {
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
impl Vrp2 {
    pub fn from_serialized<'a>(
        source: &SourceLayout,
        lines: impl Iterator<Item = Loc<&'a str>>,
    ) -> Result<Self, Vec<VrpParseError2>> {
        let mut errors = vec![];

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
        let mut demand: Option<HashMap<u32, (Span, u32), FixedHasher>> = None;
        let mut depot = None;
        for line in lines {
            match line.split(':').next().unwrap().trim() {
                "NAME" => {
                    section = ParseSection::None;
                    if let Err(err) =
                        try_assign_inline(&mut name, line, "NAME", VrpParseError2::from)
                    {
                        errors.push(err);
                    };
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
                    if let Err(err) =
                        try_assign_inline(&mut r#type, line, "TYPE", VrpParseError2::from)
                    {
                        errors.push(err);
                    };
                }
                "DIMENSION" => {
                    section = ParseSection::None;
                    if let Err(err) = try_assign_inline(
                        &mut dimension,
                        line,
                        "DIMENSION",
                        VrpParseError2::ParseDimensionError,
                    ) {
                        errors.push(err);
                    };
                    if node_coords.is_none() {
                        node_coords = Some(Vec::with_capacity(*dimension.unwrap()));
                    };
                    if demand.is_none() {
                        demand = Some(HashMap::with_capacity_and_hasher(
                            *dimension.unwrap(),
                            FixedHasher,
                        ));
                    }
                }
                "EDGE_WEIGHT_TYPE" => {
                    section = ParseSection::None;
                    if let Err(err) = try_assign_inline(
                        &mut edge_weight_type,
                        line,
                        "EDGE_WEIGHT_TYPE",
                        VrpParseError2::from,
                    ) {
                        errors.push(err);
                    };
                }
                "CAPACITY" => {
                    section = ParseSection::None;
                    if let Err(err) = try_assign_inline(
                        &mut capacity,
                        line,
                        "CAPACITY",
                        VrpParseError2::ParseCapacityError,
                    ) {
                        errors.push(err);
                    };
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
                    ParseSection::None => errors.push(VrpParseError2::InvalidToken(line.span())),
                    ParseSection::NodeCoords => {
                        match NodeCoordFile::from_loc_str(line)
                            .map_err(VrpParseError2::ParseNodeCoordError)
                        {
                            Ok(coord) => node_coords.get_or_insert(vec![]).push(coord),
                            Err(err) => errors.push(err),
                        }
                    }
                    ParseSection::Demand => {
                        let values: Vec<_> = line.tokens().collect();
                        match *values.as_slice() {
                            [kunden_nummer, demand_value] => {
                                let kunden_nummer = match kunden_nummer.parse().map_err(
                                    |err: Loc<ParseIntError>| {
                                        VrpParseError2::ParseDemandError("Kunden-Nummer", err)
                                    },
                                ) {
                                    Ok(n) => n,
                                    Err(err) => {
                                        errors.push(err);
                                        continue;
                                    }
                                };
                                let demand_value =
                                    match demand_value.parse().map_err(|err: Loc<ParseIntError>| {
                                        VrpParseError2::ParseDemandError("Demand", err)
                                    }) {
                                        Ok(n) => n,
                                        Err(err) => {
                                            errors.push(err);
                                            continue;
                                        }
                                    };
                                let stale = demand
                                    .get_or_insert_default()
                                    .insert(*kunden_nummer, (kunden_nummer.span(), *demand_value));
                                if let Some((stale_span, _stale_demand)) = stale {
                                    errors.push(VrpParseError2::DuplicateDemand {
                                        current: kunden_nummer,
                                        first_definition: Loc::new(*kunden_nummer, stale_span),
                                    });
                                }
                            }
                            _ => {
                                errors.push(VrpParseError2::InvalidDemandError {
                                    value_count: values.len(),
                                    definition: line.span(),
                                });
                            }
                        }
                    }
                    ParseSection::Depot => {
                        if line.trim() == "-1" {
                            section = ParseSection::None;
                            continue; // The list of depots is terminated by -1
                        }
                        if depot.is_some() {
                            let _ = write_diagnostic_at(
                                std::io::stderr(),
                                source,
                                Severity::Warning,
                                "Ignored duplicate depot",
                                line.span(),
                            );
                            continue;
                        }
                        let value: Vec<_> = line.tokens().collect();
                        if value.len() != 1 {
                            errors.push(VrpParseError2::InvalidDepotError {
                                value_count: value.len(),
                                definition: line.span(),
                            })
                        }
                        let value = match value[0].parse() {
                            Ok(d) => d,
                            Err(err) => {
                                errors.push(VrpParseError2::ParseDepotError(err));
                                continue;
                            }
                        };

                        depot = Some(*value);
                    }
                },
            }
        }

        if let Some(dimension) = dimension
            && let Some(node_coords) = &node_coords
            && *dimension != node_coords.len()
        {
            errors.push(VrpParseError2::DimensionMismatch {
                defined: dimension,
                found: node_coords.len(),
            });
        }

        if r#type.is_none() {
            errors.push(VrpParseError2::Missing("TYPE"));
        }
        if edge_weight_type.is_none() {
            errors.push(VrpParseError2::Missing("EDGE_WEIGHT_TYPE"));
        }
        if capacity.is_none() {
            errors.push(VrpParseError2::Missing("CAPACITY"));
        }
        if node_coords.is_none() {
            errors.push(VrpParseError2::Missing("NODE_COORD_SECTION"));
        }
        if demand.is_none() {
            errors.push(VrpParseError2::Missing("DEMAND_SECTION"));
        }
        if depot.is_none() {
            errors.push(VrpParseError2::Missing("DEPOT_SECTION"));
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Vrp2 {
            name: name.map(|n: Loc<String>| (*n).clone()),
            comment,
            r#type: *r#type.unwrap(),
            dimension: dimension.map(|d| *d),
            edge_weight_type: *edge_weight_type.unwrap(),
            capacity: *capacity.unwrap(),
            node_coords: node_coords.unwrap(),
            demand: demand
                .unwrap()
                .iter()
                .map(|(k, v)| (*k, v.1))
                .collect::<HashMap<_, _, _>>(),
            depot: depot.unwrap(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum VrpParseError2 {
    DuplicateDefinition {
        field_name: &'static str,
        first_definition: Span,
        current: Span,
    },
    Missing(&'static str),
    InvalidToken(Span),
    DimensionMismatch {
        defined: Loc<usize>,
        found: usize,
    },
    DuplicateDemand {
        first_definition: Loc<u32>,
        current: Loc<u32>,
    },

    ParseDepotError(Loc<ParseIntError>),
    InvalidDepotError {
        value_count: usize,
        definition: Span,
    },

    ParseDimensionError(Loc<ParseIntError>),
    ParseCapacityError(Loc<ParseIntError>),

    ParseEdgeWeightTypeError(Loc<ParseEdgeWeightTypeError>),
    ParseVrpTypeError(Loc<ParseVrpTypeError>),
    ParseNodeCoordError(Loc<ParseNodeCoordError>),
    ParseDemandError(&'static str, Loc<ParseIntError>),
    InvalidDemandError {
        value_count: usize,
        definition: Span,
    },
    MissingInlineDefinition {
        field_name: &'static str,
        span: Span,
    },
}
impl VrpParseError2 {
    fn print_diagnostic(&self, source: &SourceLayout) {
        let _ = write_diagnostic_at_spans(
            std::io::stderr(),
            source,
            Severity::Error,
            &self.message(),
            &self.spans(),
        );
    }

    fn message(&self) -> String {
        match self {
            Self::Missing(field_name) => {
                format!("The field '{field_name}' is required but missing.")
            }
            Self::DimensionMismatch { defined, found } => {
                format!(
                    "The instance defined a dimension of {} but contains {found} nodes.",
                    **defined
                )
            }
            Self::InvalidDepotError { value_count, .. } => format!(
                "The depot contains a line with {value_count} elements when only one was expected."
            ),
            Self::DuplicateDemand { current, .. } => format!(
                "The demand for node {} has been defined more than once.",
                **current
            ),
            VrpParseError2::InvalidToken(..) => "Encountered an unexpected token.".to_string(),
            VrpParseError2::ParseDepotError(loc) => {
                format!("A depot could not be parsed: {}", **loc)
            }
            VrpParseError2::ParseDimensionError(loc) => {
                format!("The dimension could not be parsed: {}", **loc)
            }
            VrpParseError2::ParseCapacityError(loc) => {
                format!("The capacity could not be parsed: {}", **loc)
            }
            VrpParseError2::ParseEdgeWeightTypeError(loc) => {
                format!("The edge-weight-type could not be parsed: {}", **loc)
            }
            VrpParseError2::ParseVrpTypeError(loc) => format!(
                "The type of the VRP instance could not be parsed: {}",
                **loc
            ),
            VrpParseError2::ParseNodeCoordError(loc) => {
                format!("A node coordinat could not be parsed: {}", **loc)
            }
            VrpParseError2::ParseDemandError(field_name, loc) => {
                format!(
                    "The {field_name} value of a demand could not be parsed: {}",
                    **loc
                )
            }
            VrpParseError2::InvalidDemandError { value_count, .. } => format!(
                "The demand section contains a line with {value_count} elements when only 2 were expected."
            ),
            VrpParseError2::MissingInlineDefinition { field_name, .. } => format!(
                "A definition for the field '{field_name}' was started but no value was provided."
            ),
            VrpParseError2::DuplicateDefinition { field_name, .. } => {
                format!("The field '{field_name}' is defined multiple times")
            }
        }
    }
    fn spans(&self) -> Vec<Span> {
        match self {
            Self::Missing(..) => vec![],
            Self::DimensionMismatch { defined, .. } => vec![defined.span()],
            Self::InvalidDepotError { definition, .. } => vec![*definition],
            Self::DuplicateDemand {
                current,
                first_definition,
            } => vec![current.span(), first_definition.span()],
            VrpParseError2::InvalidToken(span) => vec![*span],
            VrpParseError2::ParseDepotError(loc) => vec![loc.span()],
            VrpParseError2::ParseDimensionError(loc) => vec![loc.span()],
            VrpParseError2::ParseCapacityError(loc) => vec![loc.span()],
            VrpParseError2::ParseEdgeWeightTypeError(loc) => vec![loc.span()],
            VrpParseError2::ParseVrpTypeError(loc) => vec![loc.span()],
            VrpParseError2::ParseNodeCoordError(loc) => vec![loc.span()],
            VrpParseError2::ParseDemandError(_, loc) => vec![loc.span()],
            VrpParseError2::InvalidDemandError { definition, .. } => vec![*definition],
            VrpParseError2::MissingInlineDefinition { span, .. } => vec![*span],
            VrpParseError2::DuplicateDefinition {
                current,
                first_definition,
                ..
            } => vec![*current, *first_definition],
        }
    }
}
impl From<Loc<Infallible>> for VrpParseError2 {
    fn from(_value: Loc<Infallible>) -> Self {
        unreachable!()
    }
}
impl From<Loc<ParseEdgeWeightTypeError>> for VrpParseError2 {
    fn from(value: Loc<ParseEdgeWeightTypeError>) -> Self {
        Self::ParseEdgeWeightTypeError(value)
    }
}
impl From<Loc<ParseVrpTypeError>> for VrpParseError2 {
    fn from(value: Loc<ParseVrpTypeError>) -> Self {
        Self::ParseVrpTypeError(value)
    }
}

#[derive(Debug)]
pub struct VrpErrorCollection {
    source: SourceLayout,
    errors: Vec<VrpParseError2>,
}
impl VrpErrorCollection {
    pub fn print_diagnostics(&self) {
        for err in &self.errors {
            err.print_diagnostic(&self.source);
        }
    }
}
