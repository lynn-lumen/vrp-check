use std::{
    collections::{HashMap, HashSet},
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use owo_colors::OwoColorize;
use plotters::{
    prelude::*,
    style::text_anchor::{HPos, Pos, VPos},
};

use crate::{
    SETTINGS,
    app::Solutions,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::SolverArgs,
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
        let vrp = match Vrp::from_serialized(std::fs::read_to_string(p.path())?) {
            Ok(vrp) => vrp,
            Err(err) => {
                eprintln!("{err}");
                continue;
            }
        };
        if vrp.node_coords.len() > max_node_count && max_node_count != 0 {
            continue;
        }

        println!("Benching {:?}", p.path());
        let mut timings = vec![];
        for _i in 0..samples {
            print!("\tStarting run...   ");
            std::io::stdout().flush()?;
            let bench = bench_program(solver.clone(), &p.path(), &vrp)?;
            if let Some(bench) = bench {
                timings.push(bench);
            }
        }
        measurements.insert(
            vrp.edge_weight_type,
            Measurement {
                n: vrp.node_coords.len(),
                timings,
            },
        );
    }
    let _ = SETTINGS.save_bks();

    measurements.sort();
    measurements.plot(samples).map_err(std::io::Error::other)
    // generate_plot(measurements, samples).map_err(std::io::Error::other)
}

fn bench_program(
    solver: SolverArgs,
    instance: &Path,
    vrp: &Vrp,
) -> std::io::Result<Option<BenchResult>> {
    let mut child = ChildProcessWatcher::new_from_command(solver, instance, vrp.hashed_id())?;
    let mut solutions = Solutions::default();

    let start = Instant::now();
    loop {
        match child.status() {
            ChildProcessStatus::Completed(_status) => {
                solutions.add_many(child.read_solutions(vrp), false);
                break;
            }
            ChildProcessStatus::NotConnected => {
                break;
            }
            _ => {
                solutions.add_many(child.read_solutions(vrp), false);
            }
        }
    }
    let comments: HashMap<_, _> = child
        .comment_times()
        .iter()
        .map(|(comment, time)| {
            (
                comment.trim_start_matches("COMMENT").trim().to_owned(),
                time.duration_since(start),
            )
        })
        .collect();
    let total = child.exit_time().duration_since(start);

    let ChildProcessStatus::Completed(status) = child.status() else {
        panic!()
    };
    if !status.success() {
        eprintln!("\nSolver exited with {} after {:?}", status.red(), total,);
    }
    if solutions.solutions.len() > 1 {
        println!(
            "{} solutions {}",
            "multiple".red().bold(),
            format!("(generated in {total:?})").dimmed()
        );
        return Ok(None);
    }
    for solution in solutions.solutions.iter() {
        if solutions.state().is_ok() {
            SETTINGS.update_bks(vrp.hashed_id(), solution.objective().unwrap());
        } else {
            println!();
            solution.print_diagnostics()?;
            return Ok(None);
        }
        solution.print_summary(Some(total));
    }
    Ok(Some(BenchResult { comments, total }))
}

/*
fn generate_plot(
    measurements: Measurements,
    samples: usize,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let plot_file = SETTINGS
        .benchmark_dir()?
        .join(format!(
            "{}.svg",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs()
        ));

    let title = "Benchmark of vrp-solver";
    let root = SVGBackend::new(&plot_file, (1200, 800)).into_drawing_area();
    root.fill(&WHITE)?;
    let mut chart = ChartBuilder::on(&root)
        .caption(title, 40)
        .margin(5)
        .margin_bottom(50)
        .set_left_and_bottom_label_area_size(50)
        .build_cartesian_2d(measurements.x_range(), measurements.y_range())?;
    chart
        .configure_mesh()
        .x_desc("Nodes")
        .y_desc("Time [ms]")
        .draw()?;
    chart.draw_series(measurements.measurements.iter().flat_map(|m| m.candle()))?;

    chart
        .draw_series(LineSeries::new(
            measurements
                .measurements
                .iter()
                .filter(|m| m.edge_weight_type == EdgeWeightType::Euclidian)
                .flat_map(|m| Some((m.n as f64, m.mean()?))),
            &BLUE,
        ))?
        .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], BLUE))
        .label("Euclidian");
    chart
        .draw_series(LineSeries::new(
            measurements
                .measurements
                .iter()
                .filter(|m| m.edge_weight_type == EdgeWeightType::Ceil)
                .flat_map(|m| Some((m.n as f64, m.mean()?))),
            &GREEN,
        ))?
        .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], GREEN))
        .label("Ceil");
    chart
        .draw_series(LineSeries::new(
            measurements
                .measurements
                .iter()
                .filter(|m| m.edge_weight_type == EdgeWeightType::Manhattan)
                .flat_map(|m| Some((m.n as f64, m.mean()?))),
            &RED,
        ))?
        .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], RED))
        .label("Manhattan");
    chart.configure_series_labels().position(SeriesLabelPosition::UpperLeft).margin(10).background_style(WHITE).border_style(BLACK).draw()?;

    let (w, h) = root.dim_in_pixel();
    root.draw(
        &Text::new(format!("This benchmark uses {samples} samples per instance and includes instances with up to {} nodes.", measurements.measurements.iter().map(|m| m.n).max().unwrap_or_default()),
        (w as i32 / 2, h as i32 - 30),
        15.into_text_style(&root).color(&BLACK.mix(0.5)).pos(Pos::new(HPos::Center, VPos::Center))))?;

    std::fs::create_dir_all(plot_file.parent().unwrap())?;
    root.present().expect("Failed to save plot");
    println!("Saved the benchmark at {:?}", plot_file);
    Ok(())
}*/

#[derive(Debug, Clone, Default)]
struct MeasurementCollection {
    euclidian: Measurements,
    manhattan: Measurements,
    ceil: Measurements,
}
impl MeasurementCollection {
    fn insert(&mut self, edge_weight_type: EdgeWeightType, measurement: Measurement) {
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

    fn plot(&self, samples: usize) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();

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
        println!("Saved the benchmark at {:?}", file);
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
struct Measurement {
    n: usize,
    timings: Vec<BenchResult>,
}
impl Measurement {
    pub fn max_time(&self) -> Duration {
        self.timings.iter().map(|t| t.max_time()).max().unwrap()
    }

    pub fn mean(&self, label: Option<&str>) -> Option<Duration> {
        let times: Vec<_> = self.timings.iter().flat_map(|t| t.get(label)).collect();
        if self.timings.is_empty() {
            None
        } else {
            Some(times.iter().fold(Duration::ZERO, |acc, v| acc + *v) / times.len() as u32)
        }
    }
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
            .flat_map(|t| t.comments.keys().map(|k| k.as_str()))
    }

    // pub fn candle(&self) -> Option<CandleStick<f64, f64>> {
    //     if self.timings.is_empty() {
    //         None
    //     } else {
    //         let open = self.timings[self.timings.len() - 1];
    //         let close = self.timings[0];
    //
    //         let mean = self.mean()?;
    //         let std_dev = self.std_dev()?;
    //
    //         Some(CandleStick::new(
    //             self.n as f64,
    //             mean + std_dev,
    //             open,
    //             close,
    //             mean - std_dev,
    //             BLACK,
    //             BLACK,
    //             10,
    //         ))
    //     }
    // }
}

#[derive(Debug, Clone)]
struct BenchResult {
    total: Duration,
    comments: HashMap<String, Duration>,
}
impl BenchResult {
    fn max_time(&self) -> Duration {
        *self.comments.values().chain(&[self.total]).max().unwrap()
    }

    fn get(&self, label: Option<&str>) -> Option<Duration> {
        if let Some(label) = label {
            self.comments.get(label).copied()
        } else {
            Some(self.total)
        }
    }
}
