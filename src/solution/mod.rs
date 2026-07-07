use bevy::ecs::resource::Resource;
use owo_colors::OwoColorize;
use std::{fmt::Display, num::ParseIntError, path::PathBuf, time::Duration};
use thiserror::Error;

use crate::{
    SETTINGS,
    check::{Diagnostic, SolutionDiagnostics},
    cli::SolutionSource,
    diagnostics::{Severity, write_diagnostic_at},
    parsing::{Line, Loc, SourceLayout, Span},
    settings::SettingsError,
    utility::Filter,
    vrp::Vrp,
};

// mod parsing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SolutionState {
    Valid = 0,
    Warned = 1,
    Invalid = 2,
    Unparsable = 3,
}
impl SolutionState {
    pub fn is_ok(&self) -> bool {
        matches!(self, SolutionState::Valid | SolutionState::Warned)
    }

    pub fn color_string(&self) -> String {
        match self {
            Self::Valid => "valid".green().bold().to_string(),
            Self::Warned => "valid with warnings".yellow().bold().to_string(),
            Self::Invalid => "invalid".red().bold().to_string(),
            Self::Unparsable => "unparsable".red().bold().to_string(),
        }
    }
}
impl Display for SolutionState {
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
pub struct Solution {
    pub content: SolutionContent,
}
impl Solution {
    fn new(objective: Loc<u64>, routes: Vec<Loc<Route>>, vrp: &Vrp) -> Self {
        Self {
            content: SolutionContent::Parsed {
                diagnostics: SolutionDiagnostics::diagnose(&objective, &routes, vrp),
                objective,
                routes,
            },
        }
    }

    fn parse_lines<'a>(
        mut lines: impl Iterator<Item = Loc<&'a str>>,
        end: Span,
        reject_as_second: bool,
        vrp: &Vrp,
    ) -> Self {
        let mut errors = vec![];

        let objective_line = lines.next();
        let objective = objective_line
            .map(|line| match objective(line) {
                Ok(obj) => Some(obj),
                Err(err) => {
                    errors.push(err);
                    None
                }
            })
            .unwrap_or_else(|| {
                errors.push(Loc::new(ParseSolutionError::MissingObjective, end));
                None
            });

        if reject_as_second {
            errors.push(Loc::new(
                ParseSolutionError::OnlyOneSolutionAllowed,
                objective_line.map(|line| line.span()).unwrap_or(end),
            ));
        }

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

        Solution {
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

    pub fn state(&self) -> SolutionState {
        match &self.content {
            SolutionContent::Parsed { diagnostics, .. } => diagnostics.state(),
            SolutionContent::Unparsable { .. } => SolutionState::Unparsable,
        }
    }

    pub fn print_diagnostics(&self, layout: &SourceLayout) -> std::io::Result<()> {
        for d in self.iter_diagnostics() {
            d.write_source(std::io::stdout(), layout)?;
        }
        Ok(())
    }
    pub fn print_summary(&self, time: Option<Duration>, vrp_name: &str) {
        let mut errs = 0;
        let mut warnings = 0;
        match &self.content {
            SolutionContent::Parsed { diagnostics, .. } => {
                for d in diagnostics.iter_batched(None) {
                    match d.severity() {
                        crate::diagnostics::Severity::Error => errs += d.total,
                        crate::diagnostics::Severity::Warning => warnings += d.total,
                    }
                }
            }
            SolutionContent::Unparsable { errors } => {
                errs += errors.len();
            }
        }
        print!("{} solution", self.state().color_string());
        if errs > 0 {
            print!(", {errs} {}", "errors".red());
        }
        if warnings > 0 {
            print!(", {warnings} {}", "warnings".yellow());
        }
        if let SolutionContent::Parsed { objective, .. } = &self.content {
            let objective = **objective;
            if let Some(bks) = SETTINGS.get_bks(vrp_name) {
                if objective <= bks {
                    print!("{}", format!(" (bks reached: {})", objective).blue());
                } else {
                    print!(
                        "{}",
                        format!(
                            " (gap: {:.2}%)",
                            100.0 * (objective as f64) / (bks as f64) - 100.0
                        )
                        .dimmed()
                    );
                }
            } else {
                print!(
                    "{}",
                    format!(" (unknown gap, objective: {})", objective).dimmed()
                );
            }
        }
        if let Some(time) = time {
            print!("{}", format!(" (generated in {time:?})").dimmed())
        }
        println!();
    }

    pub fn iter_diagnostics<'a>(&'a self) -> impl Iterator<Item = Diagnostic<'a>> {
        std::iter::empty()
            .chain(
                if let SolutionContent::Parsed { diagnostics, .. } = &self.content {
                    Some(diagnostics.iter())
                } else {
                    None
                }
                .into_iter()
                .flatten(),
            )
            .chain(
                if let SolutionContent::Unparsable { errors } = &self.content {
                    Some(errors.iter().map(Diagnostic::from))
                } else {
                    None
                }
                .into_iter()
                .flatten(),
            )
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum SolutionContent {
    Parsed {
        objective: Loc<u64>,
        routes: Vec<Loc<Route>>,
        diagnostics: SolutionDiagnostics,
    },
    Unparsable {
        errors: Vec<Loc<ParseSolutionError>>,
    },
}

#[derive(Debug, Clone)]
pub struct Route {
    pub id: Loc<u32>,
    pub indices: Vec<Loc<u32>>,
}
impl Route {
    pub fn indices_span(&self) -> Span {
        if self.indices.is_empty() {
            self.id.end()
        } else {
            self.indices[0]
                .span()
                .union(self.indices[self.indices.len() - 1].span())
        }
    }
}

fn route(source: Loc<&str>) -> Result<Loc<Route>, Vec<Loc<ParseSolutionError>>> {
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
        Ok(source.replace(Route { id, indices }))
    } else {
        if let Err(id_err) = id {
            errors.insert(0, id_err.map(ParseSolutionError::ParseRouteId));
        }
        Err(errors)
    }
}
fn objective(source: Loc<&str>) -> Result<Loc<u64>, Loc<ParseSolutionError>> {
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
    #[error("Only one solution may be specified in the output.")]
    OnlyOneSolutionAllowed,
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

#[derive(Debug, Clone, Copy)]
pub enum ValidationMode {
    /// Only allow strictly valid solution. If multiple solutions are specified or any additional lines appear in the solution,
    /// the solution is considered invalid.
    Strict,
    /// Only allow one solution. If multiple solutions are specified,
    /// the solution is considered invalid. However, additional lines like comments or benchmark-labels are alllwed.
    Bench,
    /// Any number of solutions are allowed. Additional lines like comments or benchmark-labels are alllwed.
    Relaxed,
}

#[derive(Debug, Clone, Error)]
pub enum LocalSearchErrorKind {
    #[error("The beginning of a new tier was indicated but no tier index was given.")]
    MissingTierIndex,
    #[error("Failed to parse the tier index: {0}")]
    InvalidTierIndex(ParseIntError),
    #[error("Failed to parse the operator improvement: {0}")]
    InvalidOperatorImprovement(ParseIntError),
    #[error("Failed to parse an operator: {0}")]
    InvalidOperator(&'static str),
}
#[derive(Debug, Clone)]
pub struct LocalSearchError {
    kind: LocalSearchErrorKind,
    span: Span,
}
#[derive(Debug, Clone)]
pub struct LocalSearchOperatorMetrics {
    operator_name: String,
    total_improvement: u64,
    total_time: String,
    tier: usize,
}
#[derive(Debug, Clone)]
pub struct LocalSearchMetrics {
    name: String,
    operators: Vec<LocalSearchOperatorMetrics>,
}
#[derive(Debug, Clone)]
struct PartialLocalSearchMetrics {
    name: String,
    current_tier: usize,
    operators: Vec<LocalSearchOperatorMetrics>,
}
impl PartialLocalSearchMetrics {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            current_tier: 0,
            operators: vec![],
        }
    }

    pub fn parse_line(&mut self, line: Loc<&str>) -> Result<bool, LocalSearchError> {
        let mut tokens = line.tokens();
        let Some(first) = tokens.next() else {
            return Ok(false);
        };
        if *first == "BEGIN-TIER" {
            let Some(tier) = tokens.next() else {
                return Err(LocalSearchError {
                    span: first.end(),
                    kind: LocalSearchErrorKind::MissingTierIndex,
                });
            };
            let tier: Loc<usize> =
                tier.parse()
                    .map_err(|err: Loc<ParseIntError>| LocalSearchError {
                        span: err.span(),
                        kind: LocalSearchErrorKind::InvalidTierIndex(err.take()),
                    })?;

            self.set_tier(*tier);
            return Ok(false);
        }
        if *first == "END-TIER" {
            return Ok(false);
        }
        if *first == "END-LOCAL-SEARCH-METRICS" {
            return Ok(true);
        }

        let operator_name = *first.to_owned();
        let Some(total_improvement) = tokens.next() else {
            return Err(LocalSearchError {
                kind: LocalSearchErrorKind::InvalidOperator(
                    "No improvement was specified for a local search operator.",
                ),
                span: first.end(),
            });
        };
        let total_improvement: Loc<u64> =
            total_improvement
                .parse()
                .map_err(|err: Loc<ParseIntError>| LocalSearchError {
                    span: err.span(),
                    kind: LocalSearchErrorKind::InvalidOperatorImprovement(err.take()),
                })?;
        let Some(total_time) = tokens.next() else {
            return Err(LocalSearchError {
                kind: LocalSearchErrorKind::InvalidOperator(
                    "No duration was specified for a local search operator.",
                ),
                span: total_improvement.end(),
            });
        };
        self.add_operator(operator_name, *total_improvement, *total_time);

        Ok(false)
    }

    pub fn set_tier(&mut self, tier: usize) {
        self.current_tier = tier;
    }

    pub fn add_operator(&mut self, name: &str, total_improvement: u64, total_time: &str) {
        self.operators.push(LocalSearchOperatorMetrics {
            operator_name: name.to_owned(),
            total_improvement,
            total_time: total_time.to_owned(),
            tier: self.current_tier,
        });
    }

    pub fn finish(self) -> LocalSearchMetrics {
        LocalSearchMetrics {
            name: self.name,
            operators: self.operators,
        }
    }
}

#[derive(Debug, Resource)]
pub struct SolutionCollection {
    validation: ValidationMode,
    auto_print_diagnostics: bool,

    source: SourceLayout,
    solutions: Vec<Solution>,

    comments: Vec<Line>,
    bench_labels: Vec<(Line, Option<Duration>)>,

    local_search_metrics: Vec<LocalSearchMetrics>,
    local_search_errors: Vec<LocalSearchError>,

    current_solution_start: Option<Line>,
    current_local_search_metrics: Option<PartialLocalSearchMetrics>,
}
impl SolutionCollection {
    pub fn new(validation: ValidationMode, auto_print_diagnostics: bool) -> Self {
        Self {
            validation,
            auto_print_diagnostics,

            current_solution_start: None,
            solutions: vec![],

            comments: vec![],
            bench_labels: vec![],
            local_search_metrics: vec![],
            local_search_errors: vec![],
            current_local_search_metrics: None,

            source: SourceLayout::default(),
        }
    }

    pub fn from_cached(
        vrp: &Vrp,
        validation: ValidationMode,
        auto_print_diagnostics: bool,
        solution_source: Option<SolutionSource>,
    ) -> Result<Self, SettingsError> {
        let source = if let Some(source) = solution_source {
            match source {
                SolutionSource::None => return Ok(Self::new(validation, auto_print_diagnostics)),
                SolutionSource::Last => SETTINGS.last_solution(&vrp.vrp_name)?,
                SolutionSource::External => SETTINGS.external_solution(&vrp.vrp_name)?,
                SolutionSource::Best => SETTINGS.best_solution(&vrp.vrp_name)?,
                SolutionSource::BestComputed => SETTINGS.best_personal_solution(&vrp.vrp_name)?,
            }
        } else {
            let Ok(file) = SETTINGS.last_solution(&vrp.vrp_name) else {
                return Ok(Self::new(validation, auto_print_diagnostics));
            };
            let Ok(source) = std::fs::read_to_string(&file) else {
                return Ok(Self::new(validation, auto_print_diagnostics));
            };
            source
        };

        Ok(Self::from_completed(
            source,
            vrp,
            validation,
            auto_print_diagnostics,
        ))
    }

    pub fn from_completed(
        source: String,
        vrp: &Vrp,
        validation: ValidationMode,
        auto_print_diagnostics: bool,
    ) -> Self {
        let mut me = Self::new(validation, auto_print_diagnostics);
        for line in source.lines() {
            me.add_line(line, None, vrp);
        }
        me.finish(vrp);
        me
    }

    pub fn with_source_file(mut self, file: PathBuf) -> Self {
        let _ = self.source.set_source_file(file);
        self
    }

    pub fn add_line(&mut self, line: &str, received_after: Option<Duration>, vrp: &Vrp) {
        self.source.push_line(line);
        if line.starts_with("COMMENT") {
            self.comments.push(self.source.last_line());
        }
        if line.starts_with("BENCH-LABEL") {
            self.bench_labels
                .push((self.source.last_line(), received_after));
        }

        let mut finish_metrics = false;
        if let Some(metrics) = &mut self.current_local_search_metrics {
            match metrics.parse_line(self.source.last_line_loc()) {
                Ok(true) => {
                    finish_metrics = true;
                }
                Err(err) => self.local_search_errors.push(err),
                _ => {}
            }
        }
        if finish_metrics {
            let metrics = self.current_local_search_metrics.take().unwrap().finish();
            self.local_search_metrics.push(metrics);
            return;
        }
        if line.starts_with("BEGIN-LOCAL-SEARCH-METRICS") {
            let name = line.trim_start_matches("BEGIN-LOCAL-SEARCH-METRICS").trim();
            self.current_local_search_metrics = Some(PartialLocalSearchMetrics::new(name));
        }

        match self.current_solution_start {
            Some(start) => {
                if is_terminating_line(line) {
                    self.parse(start, vrp);
                }
            }
            None => {
                let mut in_ls_metrics = self.current_local_search_metrics.is_some();
                if self.is_solution_line(line, &mut in_ls_metrics) {
                    self.current_solution_start = Some(self.source.last_line());
                }
            }
        }
    }

    pub fn finish(&mut self, vrp: &Vrp) {
        if let Some(start) = self.current_solution_start {
            self.parse(start, vrp);
        };
        if let Some(metrics) = self.current_local_search_metrics.take() {
            self.local_search_metrics.push(metrics.finish());
        }
    }

    pub fn local_search_metrics_csv_header(prefix: &str) -> String {
        let mut result = String::from(prefix);
        result.push_str("metrics name, tier, operator name, total improvement, total time");
        result
    }
    pub fn local_search_metrics_csv(&self, row_prefix: &str) -> String {
        let mut result = String::new();
        for metrics in &self.local_search_metrics {
            for op in &metrics.operators {
                result.push_str(row_prefix);
                result.push_str(&format!(
                    "{}, {}, {}, {}, {}\n",
                    metrics.name, op.tier, op.operator_name, op.total_improvement, op.total_time
                ));
            }
        }
        result
    }

    pub fn print_local_search_diagnostics(&self) {
        for e in &self.local_search_errors {
            let _ = write_diagnostic_at(
                std::io::stdout(),
                &self.source,
                Severity::Error,
                &e.kind.to_string(),
                e.span,
            );
        }
    }

    pub fn state(&self) -> SolutionState {
        let mut state = if self.local_search_errors.is_empty() {
            SolutionState::Valid
        } else {
            SolutionState::Invalid
        };
        for s in &self.solutions {
            state = state.max(s.state());
        }
        state
    }

    pub fn is_empty(&self) -> bool {
        self.solutions.is_empty()
    }

    pub fn measured_bench_labels(&self) -> impl Iterator<Item = (&str, Duration)> {
        self.bench_labels.iter().flat_map(|(line, duration)| {
            let dur = duration.to_owned()?;
            let label = self
                .source
                .get_line(*line)?
                .trim_start_matches("BENCH-LABEL")
                .trim();
            Some((label, dur))
        })
    }

    pub fn get(&self, i: usize) -> Option<&Solution> {
        self.solutions.get(i)
    }
    pub fn iter(&'_ self) -> std::slice::Iter<'_, Solution> {
        self.solutions.iter()
    }

    pub fn source(&self) -> &SourceLayout {
        &self.source
    }

    fn parse(&mut self, start_line: Line, vrp: &Vrp) {
        self.current_solution_start = None;
        let new_solution = Solution::parse_lines(
            self.source
                .iter_lines_from(start_line)
                .filter_with(false, self.filter()),
            self.source.end(),
            self.reject_as_second() && !self.solutions.is_empty(),
            vrp,
        );
        if self.auto_print_diagnostics {
            let _ = new_solution.print_diagnostics(&self.source);
            new_solution.print_summary(None, &vrp.vrp_name);
        }

        self.solutions.push(new_solution);
    }

    fn reject_as_second(&self) -> bool {
        matches!(
            self.validation,
            ValidationMode::Bench | ValidationMode::Strict
        )
    }
    fn filter(&self) -> impl Fn(&Loc<&str>, &mut bool) -> bool {
        move |line, in_ls_metrics| self.is_solution_line(line, in_ls_metrics)
    }
    fn is_solution_line(&self, line: &str, in_ls_metrics: &mut bool) -> bool {
        if line.starts_with("BEGIN-LOCAL-SEARCH-METRICS") {
            *in_ls_metrics = true;
        }
        let is_ls_metrics_line = *in_ls_metrics;
        if line.starts_with("END-LOCAL-SEARCH-METRICS") {
            *in_ls_metrics = false;
        }

        let is_bench_line = line.starts_with("BENCH-LABEL");
        let is_comment_line = line.starts_with("COMMENT");
        let is_terminating_line = is_terminating_line(line);
        match self.validation {
            ValidationMode::Strict => true,
            ValidationMode::Bench | ValidationMode::Relaxed => {
                !(is_bench_line || is_comment_line || is_terminating_line || is_ls_metrics_line)
            }
        }
    }
}
impl IntoIterator for SolutionCollection {
    type IntoIter = <Vec<Solution> as IntoIterator>::IntoIter;
    type Item = <Vec<Solution> as IntoIterator>::Item;

    fn into_iter(self) -> Self::IntoIter {
        self.solutions.into_iter()
    }
}
impl<'a> IntoIterator for &'a SolutionCollection {
    type IntoIter = <&'a Vec<Solution> as IntoIterator>::IntoIter;
    type Item = <&'a Vec<Solution> as IntoIterator>::Item;

    fn into_iter(self) -> Self::IntoIter {
        self.solutions.iter()
    }
}

fn is_terminating_line(line: &str) -> bool {
    line.trim().is_empty()
}
