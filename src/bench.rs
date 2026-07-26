use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use owo_colors::OwoColorize;

use crate::{
    SETTINGS,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::SolverArgs,
    solution::{SolutionCollection, ValidationMode},
    vrp::{EdgeWeightType, Vrp},
};

pub fn bench(
    instances: PathBuf,
    samples: usize,
    max_node_count: usize,
    watch_ram: bool,
    solver: SolverArgs,
) -> std::io::Result<()> {
    let mut measurements = MeasurementCollection::default();
    for p in std::fs::read_dir(instances)? {
        let p = p?;
        if !p.file_type()?.is_file() {
            continue;
        }
        let vrp_name = p
            .path()
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or("<unknown-instance>".to_owned());
        let vrp = match Vrp::from_serialized(std::fs::read_to_string(p.path())?, vrp_name, p.path())
        {
            Ok(vrp) => vrp,
            Err(err) => {
                err.print_diagnostics();
                continue;
            }
        };
        if vrp.node_coords.len() > max_node_count && max_node_count != 0 {
            continue;
        }

        println!("Benching {}", p.path().to_string_lossy());
        let mut timings = vec![];
        for i in 1..=samples {
            print!("\tStarting run {i:>2}/{samples} ...   ");
            std::io::stdout().flush()?;
            let bench = bench_program(solver.clone(), &p.path(), watch_ram, &vrp, i)?;
            if let Some(bench) = bench {
                timings.push(bench);
            }
        }
        measurements.insert(
            vrp.edge_weight_type,
            Measurement {
                vrp_name: p.path().file_stem().unwrap().to_string_lossy().to_string(),
                n: vrp.node_coords.len(),
                bks: SETTINGS.get_bks(&vrp.vrp_name),
                metric: vrp.edge_weight_type,
                timings,
            },
        );
    }

    measurements.sort();
    measurements
        .save(samples, watch_ram)
        .map_err(std::io::Error::other)
    // generate_plot(measurements, samples).map_err(std::io::Error::other)
}

fn bench_program(
    solver: SolverArgs,
    instance: &Path,
    watch_ram: bool,
    vrp: &Vrp,
    run_number: usize,
) -> std::io::Result<Option<BenchResult>> {
    let (mut child, mut solutions) = ChildProcessWatcher::new_from_command(
        solver,
        instance,
        ValidationMode::Bench,
        false,
        watch_ram,
        &vrp.vrp_name,
        Some(run_number),
    )?;
    loop {
        match child.status() {
            ChildProcessStatus::Completed(_status) => {
                child.add_lines_to(&mut solutions, vrp);
                // solutions.add_many(child.read_solutions(vrp), false);
                break;
            }
            ChildProcessStatus::NotConnected => {
                break;
            }
            _ => {
                child.add_lines_to(&mut solutions, vrp);
                // solutions.add_many(child.read_solutions(vrp), false);
            }
        }
    }
    let total = child.exit_time();

    let comments: Vec<_> = solutions
        .measured_bench_labels()
        .map(|(l, d)| (l.to_owned(), d))
        .collect();

    let ChildProcessStatus::Completed(status) = child.status() else {
        panic!()
    };
    if !status.success() {
        eprintln!("\nSolver exited with {} after {:?}", status.red(), total,);
    }
    if solutions.iter().count() > 1 {
        println!(
            "{} solutions {}",
            "multiple".red().bold(),
            format!("(generated in {total:?})").dimmed()
        );
        return Ok(None);
    }
    if solutions.iter().count() == 0 {
        println!(
            "{} solution {}",
            "no".red().bold(),
            format!("(generated in {total:?})").dimmed()
        );
        return Ok(None);
    }
    for solution in solutions.iter() {
        if solutions.state().is_ok() {
            SETTINGS.update_bks(&vrp.vrp_name, solution, solutions.source());
        } else {
            println!();
            solutions.print_local_search_diagnostics();
            solution.print_diagnostics(solutions.source())?;
            return Ok(None);
        }
        solution.print_summary(Some(total), &vrp.vrp_name);
    }
    Ok(Some(BenchResult {
        comments,
        total,
        local_search_metrics: solutions
            .local_search_metrics_csv(&format!("{}, {}, ", vrp.vrp_name, run_number)),
        peak_ram: child.peak_ram().unwrap_or_default(),
        objective: solutions
            .iter()
            .map(|s| s.objective().unwrap())
            .max()
            .unwrap(),
    }))
}

#[derive(Debug, Clone, Default)]
struct MeasurementCollection {
    euclidian: Measurements,
    manhattan: Measurements,
    ceil: Measurements,
}
impl MeasurementCollection {
    fn insert(&mut self, edge_weight_type: EdgeWeightType, measurement: Measurement) {
        if measurement.timings.is_empty() {
            return;
        }
        self.measurements_mut(edge_weight_type).push(measurement)
    }

    fn measurements_mut(&mut self, edge_weight_type: EdgeWeightType) -> &mut Measurements {
        match edge_weight_type {
            EdgeWeightType::Manhattan => &mut self.manhattan,
            EdgeWeightType::Ceil => &mut self.ceil,
            EdgeWeightType::Euclidian => &mut self.euclidian,
        }
    }

    fn sort(&mut self) {
        self.manhattan.sort();
        self.euclidian.sort();
        self.ceil.sort();
    }

    fn save(
        &self,
        _samples: usize,
        include_ram: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();

        let csv_file = SETTINGS.benchmark_dir()?.join(format!("{}.csv", timestamp));
        self.save_csv(&csv_file, include_ram)?;
        SETTINGS.invoke_plotter(&csv_file)?;
        Ok(())
    }

    fn save_csv(&self, file: &Path, include_ram: bool) -> std::io::Result<()> {
        let mut labels = vec![];
        let mut csv = String::from("instance-name, n, bks, edge-weight-type");
        if include_ram {
            csv.push_str(", peak-ram, objective, total-time");
        } else {
            csv.push_str(", objective, total-time");
        }
        labels.extend(self.manhattan.labels());
        labels.extend(self.euclidian.labels());
        labels.extend(self.ceil.labels());
        for l in &labels {
            csv.push_str(", ");
            csv.push_str(l);
        }
        csv.push('\n');
        let file_name = file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace(".csv", "-local-search.csv");
        let ls_file = file.with_file_name(file_name);
        let mut combined = SolutionCollection::local_search_metrics_csv_header("vrp, run, ");
        combined.push('\n');

        for m in self
            .manhattan
            .measurements
            .iter()
            .chain(&self.euclidian.measurements)
            .chain(&self.ceil.measurements)
        {
            for t in &m.timings {
                combined.push_str(&t.local_search_metrics);
            }

            let bks = m.bks.map(|bks| bks.to_string()).unwrap_or_default();
            let shared = format!("{}, {}, {}, {}", m.vrp_name, m.n, bks, m.metric);
            for b in &m.timings {
                csv.push_str(&shared);
                if include_ram {
                    csv.push_str(", ");
                    csv.push_str(&b.peak_ram.to_string());
                }
                csv.push_str(", ");
                csv.push_str(&b.objective.to_string());
                csv.push_str(", ");
                csv.push_str(&b.total.as_micros().to_string());
                for l in &labels {
                    csv.push_str(", ");
                    if let Some(d) = b.get(Some(*l)) {
                        csv.push_str(&d.as_micros().to_string());
                    }
                }
                csv.push('\n');
            }
        }

        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(file, csv)?;
        std::fs::create_dir_all(ls_file.parent().unwrap())?;
        std::fs::write(ls_file, combined)?;
        println!("Saved the benchmark-data at {}", file.to_string_lossy());
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
struct Measurements {
    measurements: Vec<Measurement>,
}
impl Measurements {
    fn push(&mut self, measurement: Measurement) {
        self.measurements.push(measurement);
    }

    fn labels(&self) -> HashSet<&str> {
        self.measurements.iter().flat_map(|m| m.labels()).collect()
    }

    fn sort(&mut self) {
        self.measurements.sort_by_key(|m| m.n);
    }
}

#[derive(Debug, Clone)]
struct Measurement {
    vrp_name: String,
    n: usize,
    bks: Option<u64>,
    metric: EdgeWeightType,
    timings: Vec<BenchResult>,
}
impl Measurement {
    pub fn mean(&self, label: Option<&str>) -> Option<Duration> {
        let times: Vec<_> = self.timings.iter().flat_map(|t| t.get(label)).collect();
        if times.is_empty() {
            None
        } else {
            Some(times.iter().fold(Duration::ZERO, |acc, v| acc + *v) / times.len() as u32)
        }
    }
    #[allow(unused)]
    pub fn std_dev(&self, label: Option<&str>) -> Option<Duration> {
        let mean = self.mean(label).map(|d| d.as_nanos())?;
        let times: Vec<_> = self
            .timings
            .iter()
            .flat_map(|t| t.get(label))
            .map(|d| d.as_nanos())
            .collect();
        let variance = times
            .iter()
            .copied()
            .map(|t| (t - mean).pow(2))
            .sum::<u128>()
            / times.len() as u128;
        Some(Duration::from_nanos_u128(variance.isqrt()))
    }

    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.timings
            .iter()
            .flat_map(|t| t.comments.iter().map(|(k, _d)| k.as_str()))
    }
}

#[derive(Debug, Clone)]
struct BenchResult {
    objective: u64,
    total: Duration,
    local_search_metrics: String,
    peak_ram: u64,
    comments: Vec<(String, Duration)>,
}
impl BenchResult {
    fn get(&self, label: Option<&str>) -> Option<Duration> {
        if let Some(label) = label {
            self.comments.iter().find(|l| l.0 == label).map(|l| l.1)
        } else {
            Some(self.total)
        }
    }
}
