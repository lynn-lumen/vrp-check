use std::{
    collections::HashSet,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use owo_colors::OwoColorize;
use plotters::{
    prelude::*,
    style::text_anchor::{HPos, Pos, VPos},
};

use crate::{
    SETTINGS,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::SolverArgs,
    solution::ValidationMode,
    vrp::{EdgeWeightType, Vrp},
};

pub fn bench(
    instances: PathBuf,
    samples: usize,
    max_node_count: usize,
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
        let vrp = match Vrp::from_serialized(std::fs::read_to_string(p.path())?, vrp_name) {
            Ok(vrp) => vrp,
            Err(err) => {
                eprintln!("{err}");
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
            let bench = bench_program(solver.clone(), &p.path(), &vrp)?;
            if let Some(bench) = bench {
                timings.push(bench);
            }
        }
        measurements.insert(
            vrp.edge_weight_type,
            Measurement {
                vrp_id: vrp.hashed_id(),
                vrp_name: p.path().file_name().unwrap().to_string_lossy().to_string(),
                n: vrp.node_coords.len(),
                bks: SETTINGS.get_bks(&vrp.vrp_name),
                metric: vrp.edge_weight_type,
                timings,
            },
        );
    }

    measurements.sort();
    measurements.save(samples).map_err(std::io::Error::other)
    // generate_plot(measurements, samples).map_err(std::io::Error::other)
}

fn bench_program(
    solver: SolverArgs,
    instance: &Path,
    vrp: &Vrp,
) -> std::io::Result<Option<BenchResult>> {
    let (mut child, mut solutions) = ChildProcessWatcher::new_from_command(
        solver,
        instance,
        ValidationMode::Bench,
        false,
        &vrp.vrp_name,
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
    for solution in solutions.iter() {
        if solutions.state().is_ok() {
            SETTINGS.update_bks(&vrp.vrp_name, solution, solutions.source());
        } else {
            println!();
            solution.print_diagnostics(solutions.source())?;
            return Ok(None);
        }
        solution.print_summary(Some(total));
    }
    Ok(Some(BenchResult {
        comments,
        total,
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

    fn save(&self, samples: usize) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();

        let csv_file = SETTINGS.benchmark_dir()?.join(format!("{}.csv", timestamp));
        self.save_csv(csv_file)?;

        let euclidian_file = SETTINGS
            .benchmark_dir()?
            .join(format!("{}-euclidian.svg", timestamp));
        self.euclidian.plot(euclidian_file, samples)?;
        let manhattan_file = SETTINGS
            .benchmark_dir()?
            .join(format!("{}-manhattan.svg", timestamp));
        self.manhattan.plot(manhattan_file, samples)?;
        let ceil_file = SETTINGS
            .benchmark_dir()?
            .join(format!("{}-ceil.svg", timestamp));
        self.ceil.plot(ceil_file, samples)?;
        Ok(())
    }

    fn save_csv(&self, file: PathBuf) -> std::io::Result<()> {
        let mut labels = vec![];
        let mut csv = String::from(
            "instance-name, instance-id, bks, edge-weight-type, objective, total-time",
        );
        labels.extend(self.manhattan.labels());
        labels.extend(self.euclidian.labels());
        labels.extend(self.ceil.labels());
        for l in &labels {
            csv.push_str(", ");
            csv.push_str(l);
        }
        csv.push('\n');

        for m in self
            .manhattan
            .measurements
            .iter()
            .chain(&self.euclidian.measurements)
            .chain(&self.ceil.measurements)
        {
            let bks = m.bks.map(|bks| bks.to_string()).unwrap_or_default();
            let shared = format!("{}, {}, {}, {}", m.vrp_name, m.vrp_id, bks, m.metric);
            for b in &m.timings {
                csv.push_str(&shared);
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
        std::fs::write(&file, csv)?;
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

    fn x_range(&self) -> Range<usize> {
        let max = self.measurements.last().map(|m| m.n).unwrap_or(1) * 11 / 10;
        0..max
    }
    fn y_range(&self) -> Range<Duration> {
        let max = self
            .measurements
            .iter()
            .map(|m| m.max_time())
            .max()
            .unwrap_or(Duration::from_secs(1))
            * 11
            / 10;
        Duration::ZERO..max
    }

    fn labels(&self) -> HashSet<&str> {
        self.measurements.iter().flat_map(|m| m.labels()).collect()
    }
    fn values(&self, label: Option<&str>) -> impl Iterator<Item = (usize, Duration)> {
        self.measurements
            .iter()
            .flat_map(move |m| m.mean(label).map(|d| (m.n, d)))
    }

    fn sort(&mut self) {
        self.measurements.sort_by_key(|m| m.n);
    }

    fn plot(
        &self,
        file: PathBuf,
        samples: usize,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.measurements.is_empty() {
            return Ok(());
        }

        let y_range = self.y_range();
        let (y_range, y_map, y_unit): (_, Box<dyn Fn(Duration) -> f64>, _) =
            if y_range.end > Duration::from_secs(5) {
                (
                    y_range.start.as_secs() as f64..y_range.end.as_secs() as f64,
                    Box::new(|d: Duration| d.as_millis() as f64 / 1_000.0),
                    "s",
                )
            } else {
                (
                    y_range.start.as_millis() as f64..y_range.end.as_millis() as f64,
                    Box::new(|d: Duration| d.as_micros() as f64 / 1_000.0),
                    "ms",
                )
            };

        let title = "Benchmark of vrp-solver";
        let root = SVGBackend::new(&file, (1200, 800)).into_drawing_area();
        root.fill(&WHITE)?;
        let mut chart = ChartBuilder::on(&root)
            .caption(title, 40)
            .margin(5)
            .margin_bottom(50)
            .set_left_and_bottom_label_area_size(50)
            .build_cartesian_2d(self.x_range(), y_range)?;
        chart
            .configure_mesh()
            .x_desc("Nodes")
            .y_desc(format!("Time [{y_unit}]"))
            .draw()?;

        chart
            .draw_series(LineSeries::new(
                self.values(None).map(|(n, y)| (n, y_map(y))),
                BLACK,
            ))?
            .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], BLACK))
            .label("Total");

        let labels = self.labels();
        for (i, l) in labels.iter().enumerate() {
            let color = PALETTE[i % PALETTE.len()];
            let color = RGBColor(color.0, color.1, color.2);
            chart
                .draw_series(LineSeries::new(
                    self.values(Some(*l)).map(|(n, y)| (n, y_map(y))),
                    &color,
                ))?
                .legend(move |(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], color))
                .label(l.to_owned());
        }

        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::UpperLeft)
            .margin(10)
            .background_style(WHITE)
            .border_style(BLACK)
            .draw()?;

        let (w, h) = root.dim_in_pixel();
        root.draw(
        &Text::new(format!("This benchmark uses {samples} samples per instance and includes instances with up to {} nodes.", self.measurements.iter().map(|m| m.n).max().unwrap_or_default()),
        (w as i32 / 2, h as i32 - 30),
        15.into_text_style(&root).color(&BLACK.mix(0.5)).pos(Pos::new(HPos::Center, VPos::Center))))?;

        std::fs::create_dir_all(file.parent().unwrap())?;
        root.present().expect("Failed to save plot");
        println!("Saved the benchmark-plot at {}", file.to_string_lossy());
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Measurement {
    vrp_name: String,
    vrp_id: u64,
    n: usize,
    bks: Option<u64>,
    metric: EdgeWeightType,
    timings: Vec<BenchResult>,
}
impl Measurement {
    pub fn max_time(&self) -> Duration {
        self.timings.iter().map(|t| t.max_time()).max().unwrap()
    }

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
    comments: Vec<(String, Duration)>,
}
impl BenchResult {
    fn max_time(&self) -> Duration {
        self.comments
            .iter()
            .map(|l| l.1)
            .chain([self.total])
            .max()
            .unwrap()
    }

    fn get(&self, label: Option<&str>) -> Option<Duration> {
        if let Some(label) = label {
            self.comments.iter().find(|l| l.0 == label).map(|l| l.1)
        } else {
            Some(self.total)
        }
    }
}

const PALETTE: [(u8, u8, u8); 20] = [
    (31, 119, 180),
    (214, 39, 40),
    (44, 160, 44),
    (255, 127, 14),
    (148, 103, 189),
    (140, 86, 75),
    (227, 119, 194),
    (127, 127, 127),
    (188, 189, 34),
    (23, 190, 207),
    (255, 187, 120),
    (174, 199, 232),
    (152, 223, 138),
    (255, 152, 150),
    (197, 176, 213),
    (196, 156, 148),
    (247, 182, 210),
    (199, 199, 199),
    (219, 219, 141),
    (158, 218, 229),
];
