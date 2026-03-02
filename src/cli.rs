use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::Error,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::Command,
    sync::RwLock,
};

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
        #[arg(long, short, default_value = "true")]
        solutions: bool,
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

        #[command(flatten)]
        solver: SolverArgs,
    },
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

#[derive(Debug, Clone, Args)]
pub struct SolverArgs {
    /// Whether to cache the solution(s) produced by the solver.
    #[arg(long, short, default_value = "false")]
    pub no_cache: bool,

    /// The solver to use. This is the program producing the solution to the given VRP-instance.
    #[arg(long, short, default_value = None)]
    pub solver: Option<PathBuf>,

    /// Arguments for the solver. Anything you pass in here will be passed as is to the solver.
    #[arg(last = true)]
    pub solver_args: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct VrpSettings {
    solver: Option<PathBuf>,
    #[serde(default)]
    solver_args: Vec<String>,

    store_dir: Option<PathBuf>,
    bks: RwLock<Option<BTreeMap<u64, u64>>>,
}
impl VrpSettings {
    pub fn benchmark_dir(&self) -> std::io::Result<PathBuf> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bench"))
            .ok_or(Error::other("No store dir has been configured."))
    }
    pub fn cache_dir(&self) -> std::io::Result<PathBuf> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("cache"))
            .ok_or(Error::other("No store dir has been configured."))
    }
    fn bks_file(&self) -> std::io::Result<PathBuf> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bks.toml"))
            .ok_or(Error::other("No store dir has been configured."))
    }

    pub fn solver_command(
        &self,
        solver: Option<PathBuf>,
        args: Vec<String>,
        instance: &Path,
    ) -> std::io::Result<(Command, String)> {
        let solver_path = solver.or_else(|| self.solver.clone()).ok_or(Error::other(
            "No solver has been configured. Please specify one via the CLI or the config file.",
        ))?;
        let mut command = Command::new(&solver_path);
        command.arg(instance).args(&self.solver_args).args(&args);

        let mut command_str = String::new();
        command_str.push_str(&solver_path.to_string_lossy());
        command_str.push(' ');
        command_str.push_str(&instance.to_string_lossy());
        for arg in self.solver_args.iter().chain(&args) {
            command_str.push(' ');
            command_str.push_str(arg);
        }

        Ok((command, command_str))
    }

    pub fn clear_cache(&self, best_objectives: bool, benchmarks: bool) -> std::io::Result<()> {
        let Some(store_dir) = &self.store_dir else {
            return Ok(());
        };
        if !std::fs::exists(store_dir).unwrap_or_default() {
            return Ok(());
        }

        let _ = std::fs::remove_dir_all(store_dir.join("cache"));
        if best_objectives {
            let _ = std::fs::remove_file(store_dir.join("bks.toml"));
        }
        if benchmarks {
            let _ = std::fs::remove_dir_all(store_dir.join("bench"));
        }

        Ok(())
    }

    pub fn get_bks(&self, vrp_id: u64) -> Option<u64> {
        self.bks.clear_poison();
        let mut bks = self.bks.write().ok()?;
        let Some(bks) = &mut *bks else {
            let Ok(bks_file) = self.bks_file() else {
                *bks = Some(BTreeMap::default());
                return None;
            };
            let Ok(settings) = std::fs::read_to_string(bks_file) else {
                *bks = Some(BTreeMap::default());
                return None;
            };

            let parsed: BTreeMap<u64, u64> = toml::from_str(&settings)
                .inspect_err(|err| eprintln!("Failed to parse bks: {err}"))
                .unwrap_or_default();
            let best_known = parsed.get(&vrp_id).copied();
            *bks = Some(parsed);

            return best_known;
        };
        bks.get(&vrp_id).copied()
    }
    pub fn update_bks(&self, vrp_id: u64, objective: u64) -> u64 {
        let old = self.get_bks(vrp_id);
        if old.is_none_or(|o| o > objective)
            && let Ok(mut bks) = self.bks.write()
        {
            bks.get_or_insert_default().insert(vrp_id, objective);
            return objective;
        }
        old.unwrap_or(objective)
    }
    pub fn save_bks(&self) -> std::io::Result<()> {
        let Ok(bks) = self.bks.read() else {
            return Ok(());
        };
        let Some(bks) = &*bks else {
            return Ok(());
        };
        let bks_file = self.bks_file()?;
        if let Some(parent) = bks_file.parent().take_if(|p| !p.exists()) {
            std::fs::create_dir_all(parent)?;
        };
        std::fs::write(bks_file, toml::to_string(bks).unwrap())
    }
}
