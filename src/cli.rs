use clap::{Args, Parser, Subcommand, ValueEnum};
use std::{
    num::{NonZeroUsize, ParseIntError},
    path::PathBuf,
    str::FromStr,
};

use crate::solution::SolutionState;

#[derive(Debug, Clone, Parser)]
#[command(
    about = "Verify the correctness of CVRP solutions, visualize instances and benchmark CVRP-solvers."
)]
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
        /// Select what solution (if any) to show.
        #[arg(long, short, default_value = "none")]
        solutions: SolutionSource,
    },
    /// Clear cached solutions, optionally including the best known solutions/objectives or benchmarks.
    ClearCache {
        /// Also clear the best known solutions/objectives achieved for each instance.
        #[arg(long, default_value = "false")]
        best_objectives: bool,
        /// Also clear the benchmarks.
        #[arg(long, default_value = "false")]
        benchmarks: bool,
    },
    /// Benchmark a collection of CVRP instances.
    #[command(visible_alias = "b")]
    Bench {
        /// A folder containing the instances you want to solve.
        instances: PathBuf,

        /// How often each instance should be solved.
        #[arg(long, default_value = "10")]
        samples: usize,
        /// The max amount of nodes in instances included in this benchmark.
        /// Setting this value to zero will include all instances.
        #[arg(long, default_value = "0")]
        max_node_count: usize,

        /// Whether RAM usage should be recorded.
        #[arg(long)]
        watch_ram: bool,

        #[command(flatten)]
        solver: SolverArgs,
    },
    /// Downsample the given instance, creating variants of the instance with fewer nodes.
    Downsample {
        /// The path to the instance.
        instance: PathBuf,

        /// The increments between each downsampled node counts.
        /// e.g. an increment of 100 will produce instances with 100, 200, ... nodes.
        #[arg(long)]
        increment: NonZeroUsize,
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

#[derive(Debug, Clone, Copy, Default)]
pub enum Seed {
    /// Do not give any seed to the solver.
    #[default]
    Omit,
    /// Pass the given value as the seed to the solver.
    Fixed(u32),
    /// Pass the number of the current run to the solver. If not running a benchmark, the seed will default to zero.
    RunNumber,
}
impl FromStr for Seed {
    type Err = ParseIntError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "omit" => Ok(Self::Omit),
            "run-number" => Ok(Self::RunNumber),
            _ => Ok(Self::Fixed(s.parse()?)),
        }
    }
}

#[derive(Debug, Clone, Args)]
pub struct SolverArgs {
    /// Whether to cache the solution(s) produced by the solver.
    #[arg(long, short, default_value = "false")]
    pub no_cache: bool,

    /// Specify the seed to pass to the solver, if any.
    #[arg(long, default_value = "omit")]
    pub seed: Seed,

    /// The solver to use. This is the program producing the solution to the given VRP-instance.
    #[arg(long, default_value = None)]
    pub solver: Option<PathBuf>,

    /// Arguments for the solver. Anything you pass in here will be passed as is to the solver.
    #[arg(last = true)]
    pub solver_args: Vec<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SolutionSource {
    /// Do not show a previously computed solution.
    None,
    /// Show the last solution that was computed and cached.
    Last,
    /// Show the best available solution. This can be either an external solution or the best solution that was computed.
    Best,
    /// Show the best solution that was computed.
    BestComputed,
    /// Show the external solution.
    External,
}
