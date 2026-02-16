#![feature(slice_partition_dedup)]
#![feature(trivial_bounds)]
#![feature(iter_intersperse)]
#![feature(substr_range)]
#![feature(new_range_api)]
#![feature(btree_set_entry)]
use std::path::PathBuf;

use clap::Parser;

use crate::{
    app::Solutions,
    child::{ChildProcessStatus, ChildProcessWatcher},
    cli::{Cli, CommandAction, GuiCondition, SolverArgs},
    vrp::Vrp,
};

mod app;
mod check;
mod child;
mod cli;
mod parse;
mod solution;
mod vrp;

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
        CommandAction::ClearCache { best_objectives } => clear_cache(best_objectives),
    }
}

fn verify(
    solver: SolverArgs,
    instance: PathBuf,
    gui_condition: GuiCondition,
) -> std::io::Result<()> {
    let vrp = Vrp::from_serialized(std::fs::read_to_string(&instance)?).unwrap();

    let mut solutions = Solutions::default();
    let mut child = ChildProcessWatcher::new_from_command(solver, &instance)?;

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

fn view_instance(instance: PathBuf, _solutions: bool) -> std::io::Result<()> {
    let vrp = Vrp::from_serialized(std::fs::read_to_string(&instance)?).unwrap();
    let solutions = Solutions::default();
    let child = ChildProcessWatcher::new_unconnected();
    crate::app::run_app(vrp, solutions, child);
    Ok(())
}
fn clear_cache(_best_objectives: bool) -> std::io::Result<()> {
    todo!()
}
