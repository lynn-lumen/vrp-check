use output_pest::*;
use pest::{
    Parser,
    error::{Error, LineColLocation},
    iterators::{Pair, Pairs},
};

use crate::{
    parsing::{Line, Loc, Position, Span},
    solution::{
        LocalSearchMetrics, LocalSearchOperatorMetrics, ParseSolutionError, Route, Solution,
    },
    vrp::Vrp,
};

mod output_pest {
    use pest_derive::Parser;

    #[derive(Parser)]
    #[grammar = "assets/output.pest"]
    pub struct SolutionParser;
}

#[derive(Debug)]
enum Copmonent {
    Comment(Line),
    BenchLabel(Line),
    LocalSearchMetrics(LocalSearchMetrics),
    NodeData(NodeData),
    RouteData(RouteData),
    Statistics { start: Line, end: Line },
}

pub fn parse(
    input: &str,
    line_offset: &Line,
) -> Result<Vec<Component>, Vec<Loc<ParseSolutionError>>> {
    let output = output_pest::SolutionParser::parse(Rule::output, input);
    match output {
        Ok(v) => parse_output(output, line_offset),
        Err(err) => Err(vec![map_err(err, line_offset)]),
    }
}

fn parse_output(pairs: Pairs<Rule>) -> Result<Vec<Component>, Vec<Loc<ParseSolutionError>>> {}

fn map_span(loc: LineColLocation, line_offset: &Line) -> Span {
    match loc {
        LineColLocation::Pos((line, col)) => {
            Span::new_inline(line_offset.offset(line as isize).unwrap(), col, col)
        }
        LineColLocation::Span((start_line, start_col), (end_line, end_col)) => Span::new(
            line_offset.offset(start_line as isize).unwrap(),
            start_col,
            line_offset.offset(end_line as isize).unwrap(),
            end_col,
        ),
    }
}

fn map_err(err: Error<Rule>, line_offset: &Line) -> Loc<ParseSolutionError> {
    Loc::new(
        ParseSolutionError::Pest(err.variant.message()),
        map_span(err.line_col, line_offset),
    )
}

fn make_span(pair: &Pair<Rule>, line_offset: &Line) -> Span {
    let (start_line, start_col) = pair.as_span().start_pos().line_col();
    let (end_line, end_col) = pair.as_span().end_pos().line_col();
    Span::new(
        line_offset.offset(start_line as isize).unwrap(),
        start_col,
        line_offset.offset(end_line as isize).unwrap(),
        end_col,
    )
}

fn loc<T>(value: T, pair: &Pair<Rule>, line_offset: &Line) -> Loc<T> {
    Loc::new(value, make_span(pair, line_offset))
}

fn parse_route(pair: Pair<Rule>, line_offset: &Line) -> Loc<Route> {
    // pair.as_rule() == Rule::route
    // Grammar: "ROUTE" ~ positive_integer ~ (non_negative_integer)+
    let span = make_span(&pair, line_offset);

    let mut inner = pair.into_inner();

    let id_pair = inner.next().expect("route id");
    let id_val: u32 = id_pair.as_str().parse().expect("route id u32");
    let id = loc(id_val, &id_pair, line_offset);

    let indices = inner
        .map(|p| {
            let v: u32 = p.as_str().parse().expect("index u32");
            loc(v, &p, line_offset)
        })
        .collect();

    Loc::new(Route { id, indices }, span)
}

fn parse_solution(pair: Pair<Rule>, line_offset: &Line, vrp: &Vrp) -> Solution {
    let mut inner = pair.into_inner();

    let obj_pair = inner.next().expect("objective value");
    let obj_val: u64 = obj_pair.as_str().parse().expect("objective u64");
    let objective = loc(obj_val, &obj_pair, line_offset);

    let routes = inner
        .filter(|p| p.as_rule() == Rule::route)
        .map(|p| parse_route(p, line_offset))
        .collect();

    Solution::new(objective, routes, vrp)
}

fn parse_local_search_operator(
    pair: Pair<Rule>,
    tier: usize,
    line_offset: &Line,
) -> LocalSearchOperatorMetrics {
    // Grammar: word ~ non_negative_integer ~ word
    let _ = make_span(&pair, line_offset); // available if needed

    let mut inner = pair.into_inner();
    let operator_name = inner.next().expect("operator name").as_str().to_string();
    let total_improvement: u64 = inner
        .next()
        .expect("improvement")
        .as_str()
        .parse()
        .expect("improvement u64");
    let total_time = inner.next().expect("time").as_str().to_string();

    LocalSearchOperatorMetrics {
        operator_name,
        total_improvement,
        total_time,
        tier,
    }
}

fn parse_local_search_tier(
    pair: Pair<Rule>,
    line_offset: &Line,
) -> (usize, Vec<LocalSearchOperatorMetrics>) {
    // Grammar: "BEGIN-TIER" ~ non_negative_integer ~ NEWLINE+ ~
    //          (!"END-TIER" ~ local_search_operator ~ NEWLINE+)* ~ "END-TIER"
    let mut inner = pair.into_inner();

    let tier_id_pair = inner.next().expect("tier id");
    let tier: usize = tier_id_pair.as_str().parse().expect("tier id usize");

    let operators = inner
        .filter(|p| p.as_rule() == Rule::local_search_operator)
        .map(|p| parse_local_search_operator(p, tier, line_offset))
        .collect();

    (tier, operators)
}

fn parse_local_search_metrics(pair: Pair<Rule>, line_offset: &Line) -> LocalSearchMetrics {
    // Grammar: "BEGIN-LOCAL-SEARCH-METRICS" ~ text ~ NEWLINE+ ~
    //          (local_search_tier ~ NEWLINE+)+ ~ "END-LOCAL-SEARCH-METRICS"
    let mut inner = pair.into_inner();

    let name = inner
        .next()
        .expect("metrics name")
        .as_str()
        .trim()
        .to_string();

    let operators = inner
        .filter(|p| p.as_rule() == Rule::local_search_tier)
        .flat_map(|p| {
            let (tier, ops) = parse_local_search_tier(p, line_offset);
            // tier is already embedded in each op, but we re-confirm here
            ops.into_iter().map(move |mut op| {
                op.tier = tier;
                op
            })
        })
        .collect();

    LocalSearchMetrics { name, operators }
}
