use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

use crate::solution::SolutionState;

#[derive(Debug, Clone, Parser)]
pub struct Cli {
    #[command(subcommand)]
    pub command: CommandAction,
}

#[derive(Debug, Clone, Subcommand)]
pub enum CommandAction {
    /// Verify the correctness of a solution, while optionally spawning a GUI.
    #[command(visible_alias = "v")]
    Verify {
        /// The path to the instance to solve.
        instance: PathBuf,
        /// Under what conditions to spawn the GUI.
        #[arg(long, short, default_value = "always")]
        gui: GuiCondition,
        #[command(flatten)]
        solver: SolverArgs,
    },
    /// View the given VRP-instance in the GUI, optionally showing previously computed solutions to the given instance.
    ///
    /// If no cached solutions exist, the GUI will start and show the VRP-instance only.
    #[command(visible_alias = "i")]
    ViewInstance {
        /// The path to the instance.
        instance: PathBuf,
        /// Toggle whether to show cached solutions
        #[arg(long, short)]
        solutions: bool,
    },
    /// Clear cached solutions, optionally including the best objectives.
    ClearCache {
        /// Also clear the best objectives achieved for each instance.
        #[arg(long, short, default_value_t = false)]
        best_objectives: bool,
    },
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
pub enum GuiCondition {
    /// Always spwan the GUI.
    #[default]
    Always,
    /// Spwan the GUI if the proposed solution contains an error.
    OnError,
    /// Spwan the GUI if the proposed solution contains an error or generates warnings.
    OnWarning,
    /// Never spawn the GUI.
    Never,
}
impl GuiCondition {
    pub fn show(&self, state: SolutionState) -> bool {
        match self {
            GuiCondition::Always => true,
            GuiCondition::OnWarning => state >= SolutionState::Warned,
            GuiCondition::OnError => state >= SolutionState::Invalid,
            GuiCondition::Never => false,
        }
    }
}

#[derive(Debug, Clone, Args)]
pub struct SolverArgs {
    /// The solver to use. This is the program producing the solution to the given VRP-instance.
    #[arg(long, short)]
    pub solver: PathBuf,

    /// Arguments for the solver. Anything you pass in here will be passed as is to the solver.
    #[arg(last = true)]
    pub solver_args: Vec<String>,
}
