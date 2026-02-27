use std::{io::Write, ops::Range, path::PathBuf, time::Instant};

use owo_colors::OwoColorize;
use plotters::{
    prelude::*,
    style::text_anchor::{HPos, Pos, VPos},
};

use crate::{
    SETTINGS,
    cli::SolverArgs,
    solution::Solution,
    vrp::{EdgeWeightType, Vrp},
};

pub fn bench(
    instances: PathBuf,
    samples: usize,
    max_node_count: usize,
    solver: SolverArgs,
) -> std::io::Result<()> {
    let mut measurements = vec![];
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
		let vrp_id = vrp.hashed_id();
        if vrp.node_coords.len() > max_node_count && max_node_count != 0 {
            continue;
        }

        println!("Benching {:?}", p.path());
        let mut timings = vec![];
        for _i in 0..samples {
            let (mut command, _) = SETTINGS.solver_command(solver.solver.clone(), solver.solver_args.clone(), &p.path())?;

            print!("\tStarting run...   ");
			std::io::stdout().flush()?;
            let start = Instant::now();
            let output = command.output()?;
            let duration = Instant::now().duration_since(start);
            if !output.status.success() {
                eprintln!(
                    "\nSolver exited with {} after {:?}, stderr: {}",
                    output.status.red(),
                    duration,
                    String::from_utf8_lossy(&output.stderr)
                );
                continue;
            }
            let solution =
                Solution::parse(String::from_utf8_lossy(&output.stdout).to_string(), &vrp);
			if solution.state().is_ok() {
				timings.push(duration);
				SETTINGS.update_bks(vrp_id, solution.objective().unwrap());
			} else {
				println!();
				solution.print_diagnostics()?;	
			}
			solution.print_summary(Some(duration));
			}
        timings.sort();
        let timings = timings.iter().map(|t| t.as_millis() as f64).collect();
        measurements.push(Measurements {
            edge_weight_type: vrp.edge_weight_type,
            n: vrp.node_coords.len(),
            timings,
        });
    }
	let _ = SETTINGS.save_bks();

    measurements.sort_by_key(|m| m.n);
    let measurements = MeasurementCollection { measurements };
    generate_plot(measurements, samples).map_err(std::io::Error::other)
}

fn generate_plot(
    measurements: MeasurementCollection,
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
}

struct MeasurementCollection {
    measurements: Vec<Measurements>,
}
impl MeasurementCollection {
    fn x_range(&self) -> Range<f64> {
        let max = self.measurements.last().map(|m| m.n as f64).unwrap_or(1.0) * 1.1;
        0.0..max
    }
    fn y_range(&self) -> Range<f64> {
        let max = self
            .measurements
            .iter()
            .flat_map(|m| m.timings.last().copied())
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(1.0)
            * 1.1;
        0.0..max
    }
}

struct Measurements {
    edge_weight_type: EdgeWeightType,
    n: usize,
    timings: Vec<f64>,
}
impl Measurements {
    pub fn mean(&self) -> Option<f64> {
        (!self.timings.is_empty())
            .then_some(self.timings.iter().copied().sum::<f64>() / self.timings.len() as f64)
    }
    pub fn std_dev(&self) -> Option<f64> {
        let mean = self.mean()?;
        let variance = self
            .timings
            .iter()
            .copied()
            .map(|t| (t - mean).powi(2))
            .sum::<f64>()
            / self.timings.len() as f64;
        Some(variance.sqrt())
    }

    pub fn candle(&self) -> Option<CandleStick<f64, f64>> {
        if self.timings.is_empty() {
            None
        } else {
            let open = self.timings[self.timings.len() - 1];
            let close = self.timings[0];

            let mean = self.mean()?;
            let std_dev = self.std_dev()?;

            Some(CandleStick::new(
                self.n as f64,
                mean + std_dev,
                open,
                close,
                mean - std_dev,
                BLACK,
                BLACK,
                10,
            ))
        }
    }
}
