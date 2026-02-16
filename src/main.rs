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
    solution::{ParseSolutionError, Solution, SolutionCheck},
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

fn verify(solver: SolverArgs, instance: PathBuf, gui: GuiCondition) -> std::io::Result<()> {
    let vrp = Vrp::from_serialized(std::fs::read_to_string(&instance)?).unwrap();

    let solutions = Solutions::default();
    let mut child = ChildProcessWatcher::new_from_command(solver, &instance)?;

    if matches!(gui, GuiCondition::Always) {
        crate::app::run_app(vrp, solutions, child);
    } else {
        loop {
            match child.status() {
                ChildProcessStatus::Completed(status) => {
                    print_new_solutions(child.read_solutions(&vrp));
                    println!("The solver exited with status {status}");
                    break;
                }
                ChildProcessStatus::NotConnected => {
                    break;
                }
                _ => {
                    print_new_solutions(child.read_solutions(&vrp));
                }
            }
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

fn print_new_solutions(_solutions: Vec<Result<(Solution, SolutionCheck), ParseSolutionError>>) {
    todo!()
}
