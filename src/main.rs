#![feature(slice_partition_dedup)]
#![feature(trivial_bounds)]
#![feature(iter_intersperse)]
#![feature(substr_range)]
#![feature(new_range_api)]
#![feature(btree_set_entry)]
use clap::Parser;
use std::{path::PathBuf, sync::LazyLock};

use crate::{
    app::Solutions,
    bench::bench,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::{Cli, CommandAction, GuiCondition, SolverArgs, VrpSettings},
    vrp::Vrp,
};

mod app;
mod bench;
mod check;
mod child;
mod cli;
mod parse;
mod solution;
mod vrp;

pub static SETTINGS: LazyLock<VrpSettings> = LazyLock::new(|| {
    let Ok(settings) = std::fs::read_to_string("vrp-check.toml") else {
        return VrpSettings::default();
    };
    let Ok(settings) =
        toml::from_str(&settings).inspect_err(|err| eprintln!("Failed to parse settings: {err}"))
    else {
        panic!();
    };
    settings
});

fn main() -> Result<(), std::io::Error> {
    let cli = Cli::parse();
    match cli.command {
        CommandAction::Verify {
            solver,
            instance,
            gui,
        } => verify(solver, instance, gui),
        CommandAction::ViewInstance {
            instance,
            solutions,
        } => view_instance(instance, solutions),
        CommandAction::ClearCache {
            best_objectives,
            benchmarks,
        } => clear_cache(best_objectives, benchmarks),
        CommandAction::Bench {
            instances,
            samples,
            max_node_count,
            solver,
        } => bench(instances, samples, max_node_count, solver),
    }
}

fn verify(
    solver: SolverArgs,
    instance: PathBuf,
    gui_condition: GuiCondition,
) -> std::io::Result<()> {
    let vrp = Vrp::from_serialized(std::fs::read_to_string(&instance)?).unwrap();

    let mut solutions = Solutions::default();
    let mut child = ChildProcessWatcher::new_from_command(solver, &instance, vrp.hashed_id())?;

    loop {
        match child.status() {
            ChildProcessStatus::Completed(_status) => {
                solutions.add_many(child.read_solutions(&vrp));
                break;
            }
            ChildProcessStatus::NotConnected => {
                break;
            }
            _ => {
                solutions.add_many(child.read_solutions(&vrp));
            }
        }
        if gui_condition.show(solutions.state()) {
            crate::app::run_app(vrp, solutions, child);
            break;
        }
    }
    Ok(())
}

fn view_instance(instance: PathBuf, solutions: bool) -> std::io::Result<()> {
    let vrp = Vrp::from_serialized(std::fs::read_to_string(&instance)?).unwrap();

    let solutions = if solutions {
        Solutions::from_cached(&vrp).unwrap_or_default()
    } else {
        Solutions::default()
    };

    let child = ChildProcessWatcher::new_unconnected();
    crate::app::run_app(vrp, solutions, child);
    Ok(())
}
fn clear_cache(best_objectives: bool, benchmarks: bool) -> std::io::Result<()> {
    let Some(store_dir) = &SETTINGS.store_dir else {
        return Ok(());
    };
    if !std::fs::exists(store_dir).unwrap_or_default() {
        return Ok(());
    }

    let _ = std::fs::remove_dir_all(store_dir.join("cache"));
    if best_objectives {
        let _ = std::fs::remove_dir_all(store_dir.join("objectives"));
    }
    if benchmarks {
        let _ = std::fs::remove_dir_all(store_dir.join("bench"));
    }

    Ok(())
}
