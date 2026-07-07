#![feature(slice_partition_dedup)]
#![feature(trivial_bounds)]
#![feature(iter_intersperse)]
#![feature(substr_range)]
#![feature(new_range_api)]
#![feature(btree_set_entry)]
use clap::Parser;
use rand::RngExt;
use std::{num::NonZeroUsize, path::PathBuf, process::exit, sync::LazyLock};

use crate::{
    bench::bench,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::{Cli, CommandAction, GuiCondition, SolutionSource, SolverArgs},
    diagnostics::{Severity, write_diagnostic_detatched},
    settings::{Settings, SettingsError},
    solution::{SolutionCollection, ValidationMode},
    vrp::Vrp,
};

mod app;
mod bench;
mod check;
mod child;
mod cli;
mod diagnostics;
mod parsing;
mod settings;
mod solution;
mod utility;
mod vrp;

pub static SETTINGS: LazyLock<Settings> = LazyLock::new(settings::load_vrp_settings);

fn main() -> Result<(), SettingsError> {
    let cli = Cli::parse();
    LazyLock::force(&SETTINGS);

    match cli.command {
        CommandAction::Verify {
            solver,
            instance,
            gui,
        } => verify(solver, instance, gui).map_err(SettingsError::Io),
        CommandAction::ViewInstance {
            instance,
            solutions,
        } => view_instance(instance, solutions).map_err(SettingsError::Io),
        CommandAction::ClearCache {
            best_objectives,
            benchmarks,
        } => SETTINGS.clear_cache(best_objectives, benchmarks),
        CommandAction::Bench {
            instances,
            samples,
            max_node_count,
            watch_ram,
            solver,
        } => {
            bench(instances, samples, max_node_count, watch_ram, solver).map_err(SettingsError::Io)
        }
        CommandAction::Downsample {
            instance,
            increment,
        } => downsample(instance, increment).map_err(SettingsError::Io),
    }
}

fn verify(
    solver: SolverArgs,
    instance: PathBuf,
    gui_condition: GuiCondition,
) -> std::io::Result<()> {
    let vrp_name = instance
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or("<unknown-instance>".to_owned());
    let vrp = match Vrp::from_serialized(
        std::fs::read_to_string(&instance)?,
        vrp_name,
        instance.clone(),
    ) {
        Ok(vrp) => vrp,
        Err(err) => {
            err.print_diagnostics();
            exit(0);
        }
    };

    let (mut child, mut solutions) = ChildProcessWatcher::new_from_command(
        solver,
        &instance,
        ValidationMode::Relaxed,
        true,
        false,
        &vrp.vrp_name,
        None,
    )?;

    loop {
        match child.status() {
            ChildProcessStatus::Completed(_status) => {
                child.add_lines_to(&mut solutions, &vrp);
                // solutions.add_many(child.read_solutions(&vrp), true);
                break;
            }
            ChildProcessStatus::NotConnected => {
                break;
            }
            _ => {
                child.add_lines_to(&mut solutions, &vrp);
                // solutions.add_many(child.read_solutions(&vrp), true);
            }
        }
        if gui_condition.show(solutions.state()) {
            crate::app::run_app(vrp, solutions, child);
            break;
        }
    }
    Ok(())
}

fn view_instance(
    instance: PathBuf,
    solution_source: Option<SolutionSource>,
) -> std::io::Result<()> {
    let vrp_name = instance
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or("<unknown-instance>".to_owned());
    let vrp = match Vrp::from_serialized(std::fs::read_to_string(&instance)?, vrp_name, instance) {
        Ok(vrp) => vrp,
        Err(err) => {
            err.print_diagnostics();
            exit(0);
        }
    };

    let solutions =
        SolutionCollection::from_cached(&vrp, ValidationMode::Relaxed, true, solution_source);
    let solutions = match solutions {
        Ok(solutions) => solutions,
        Err(err) => {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Error,
                &format!("Failed to load the requested solutions: {err}"),
            );
            SolutionCollection::new(ValidationMode::Relaxed, true)
        }
    };

    let child = ChildProcessWatcher::new_unconnected();
    crate::app::run_app(vrp, solutions, child);
    Ok(())
}

fn downsample(instance: PathBuf, increment: NonZeroUsize) -> std::io::Result<()> {
    let vrp_name = instance
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or("<unknown-instance>".to_owned());
    let vrp = match Vrp::from_serialized(
        std::fs::read_to_string(&instance)?,
        vrp_name,
        instance.clone(),
    ) {
        Ok(vrp) => vrp,
        Err(err) => {
            err.print_diagnostics();
            exit(0);
        }
    };
    let increment = increment.get();

    let target_dir = instance.with_extension("");
    let instance_name = instance.file_stem().unwrap().to_string_lossy();
    std::fs::create_dir_all(&target_dir)?;

    let mut target_size = increment;
    let mut rng = rand::rng();
    while target_size <= vrp.node_coords.len() {
        let mut vrp = vrp.clone();
        let mut node_ids: Vec<_> = vrp.node_coords.keys().copied().collect();
        while vrp.node_coords.len() > target_size {
            let index = rng.random_range(0..node_ids.len());
            if node_ids[index] != vrp.depot {
                let id = node_ids.remove(index);
                vrp.node_coords.remove(&id);
            }
        }
        vrp.meta.comment.push_str("\ndownsampled by Lynn");

        std::fs::write(
            target_dir.join(format!("{instance_name}-down-n{target_size}.vrp")),
            vrp.to_vrp_string(),
        )?;

        target_size += increment;
    }
    Ok(())
}
