use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ops::Deref,
    path::{Path, PathBuf},
    process::{Command, exit},
    sync::RwLock,
};
use thiserror::Error;

use crate::{
    cli::SolverArgs,
    diagnostics::{Severity, write_diagnostic_detatched},
    parsing::SourceLayout,
    solution::{Solution, SolutionState},
    theme::Theme,
};
const VRP_CHECK_SETTINGS_PATH: &str = "vrp-check.toml";

pub fn load_vrp_settings() -> Settings {
    if !std::fs::exists(VRP_CHECK_SETTINGS_PATH).is_ok_and(|exists| exists) {
        return Settings::default();
    }
    let settings = match std::fs::read_to_string(VRP_CHECK_SETTINGS_PATH) {
        Ok(settings) => settings,
        Err(err) => {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Error,
                &format!("Failed to read {VRP_CHECK_SETTINGS_PATH}: {err}"),
            );
            exit(1);
        }
    };
    let settings: SettingsRepr = match toml::from_str(&settings) {
        Ok(s) => s,
        Err(err) => {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Error,
                &format!("Failed to parse {VRP_CHECK_SETTINGS_PATH}: {err}"),
            );
            exit(1);
        }
    };

    let bks_objectives = settings.store_dir.as_ref().map(|p| p.join("bks.toml"));
    let bks_objectives = load_bks(bks_objectives.as_ref(), "calculated");
    let external_bks_objectives = load_bks(settings.external_bks_objectives.as_ref(), "external");
    Settings {
        external_bks: settings.external_bks,
        bks_objectives: RwLock::new(bks_objectives),
        external_bks_objectives,
        solver: settings.solver,
        plotter: settings.plotter,
        store_dir: settings.store_dir,
        theme: settings.theme,
    }
}

#[derive(Debug, Default)]
pub struct Settings {
    store_dir: Option<PathBuf>,

    external_bks: Option<PathBuf>,
    external_bks_objectives: BTreeMap<String, u64>,
    bks_objectives: RwLock<BTreeMap<String, u64>>,

    solver: Option<CommandRepr>,
    plotter: Option<CommandRepr>,

    theme: Theme,
}
impl Settings {
    pub fn theme(&self) -> Theme {
        self.theme.realized()
    }

    pub fn benchmark_dir(&self) -> Result<PathBuf, SettingsError> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bench"))
            .ok_or(SettingsError::MissingStoreDir)
    }
    fn cache_dir(&self) -> Result<PathBuf, SettingsError> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("cache"))
            .ok_or(SettingsError::MissingStoreDir)
    }
    fn bks_file(&self) -> Result<PathBuf, SettingsError> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bks.toml"))
            .ok_or(SettingsError::MissingStoreDir)
    }
    fn bks_dir(&self) -> Result<PathBuf, SettingsError> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bks"))
            .ok_or(SettingsError::MissingStoreDir)
    }

    pub fn cache_file(&self, vrp_name: &str) -> Result<PathBuf, SettingsError> {
        self.cache_dir()
            .map(|d| d.join(vrp_name).with_added_extension("sol"))
    }

    pub fn last_solution(&self, vrp_name: &str) -> Result<String, SettingsError> {
        let file = self.cache_file(vrp_name)?;
        if !file.exists() {
            return Err(SettingsError::InexistentFile(file));
        }
        std::fs::read_to_string(file).map_err(SettingsError::Io)
    }
    pub fn external_solution(&self, vrp_name: &str) -> Result<String, SettingsError> {
        let file = self
            .external_bks
            .as_ref()
            .map(|d| d.join(vrp_name).with_added_extension("sol"))
            .ok_or(SettingsError::MissingExternalSolutions)?;
        if !file.exists() {
            return Err(SettingsError::InexistentFile(file));
        }
        std::fs::read_to_string(file).map_err(SettingsError::Io)
    }
    pub fn best_personal_solution(&self, vrp_name: &str) -> Result<String, SettingsError> {
        let file = self
            .bks_dir()
            .map(|d| d.join(vrp_name).with_added_extension("sol"))?;
        if !file.exists() {
            return Err(SettingsError::InexistentFile(file));
        }
        std::fs::read_to_string(file).map_err(SettingsError::Io)
    }
    pub fn best_solution(&self, vrp_name: &str) -> Result<String, SettingsError> {
        match (self.get_bks(vrp_name), self.get_personal_bks(vrp_name)) {
            (None, None) => Err(SettingsError::NoSolutionExists),
            (Some(_), None) => self.external_solution(vrp_name),
            (None, Some(_)) => self.best_personal_solution(vrp_name),
            (Some(all_time), Some(personal)) => {
                if all_time < personal {
                    self.external_solution(vrp_name)
                } else {
                    self.best_personal_solution(vrp_name)
                }
            }
        }
    }

    pub fn solver_command(
        &self,
        solver_args: SolverArgs,
        run_number: Option<usize>,
        instance: &Path,
    ) -> std::io::Result<(Command, String)> {
        let (solver, mut args) = if let Some(CommandRepr {
            command: stored_solver,
            args: stored_args,
        }) = self.solver.clone()
        {
            let mut args = solver_args.solver_args;
            args.extend_from_slice(&stored_args);
            (solver_args.solver.unwrap_or(stored_solver), args)
        } else if let Some(solver) = solver_args.solver {
            (solver, solver_args.solver_args)
        } else {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Error,
                "No solver has been configured. Please specify one via the CLI or the config file.",
            );
            exit(1);
        };
        match solver_args.seed {
            crate::cli::Seed::Omit => (),
            crate::cli::Seed::Fixed(n) => args.push(format!("--seed={n}")),
            crate::cli::Seed::RunNumber => {
                args.push(format!("--seed={}", run_number.unwrap_or_default()))
            }
        }
        let mut command = Command::new(&solver);
        command.args(&args).arg(instance);

        let mut command_str = String::new();
        command_str.push_str(&solver.to_string_lossy());
        for arg in args.iter() {
            command_str.push(' ');
            command_str.push_str(arg);
        }
        command_str.push(' ');
        command_str.push_str(&instance.to_string_lossy());

        Ok((command, command_str))
    }

    pub fn invoke_plotter(&self, csv_path: &Path) -> std::io::Result<()> {
        let Some(plotter) = self.plotter.as_ref() else {
            return Ok(());
        };
        Command::new(&plotter.command)
            .args(&plotter.args)
            .arg(csv_path)
            .spawn()?
            .wait()
            .map(|_status| ())
    }

    pub fn get_personal_bks(&self, vrp_name: &str) -> Option<u64> {
        self.bks_objectives.clear_poison();
        let bks = self.bks_objectives.read().ok()?;
        bks.get(vrp_name).copied()
    }
    pub fn get_bks(&self, vrp_name: &str) -> Option<u64> {
        let calc = self.get_personal_bks(vrp_name);
        let exte = self.external_bks_objectives.get(vrp_name).copied();
        calc.map(|c| exte.map(|e| e.min(c)).unwrap_or(c)).or(exte)
    }
    pub fn update_bks(&self, vrp_name: &str, solution: &Solution, source: &SourceLayout) -> u64 {
        let old = self.get_personal_bks(vrp_name);
        if matches!(
            solution.state(),
            SolutionState::Invalid | SolutionState::Unparsable
        ) {
            return old.unwrap_or(u64::MAX);
        }

        let new = solution.objective().unwrap();
        if old.is_none_or(|o| o > new)
            && let Ok(mut bks) = self.bks_objectives.write()
        {
            bks.insert(vrp_name.to_string(), new);

            if let Ok(bks_file) = self.bks_file() {
                let _ = std::fs::create_dir_all(bks_file.parent().unwrap());
                let _ = std::fs::write(bks_file, toml::to_string(bks.deref()).unwrap());
            }
            if let Ok(bks_dir) = self.bks_dir() {
                let _ = std::fs::create_dir_all(&bks_dir);
                let _ = std::fs::write(
                    bks_dir.join(vrp_name).with_added_extension("sol"),
                    source.as_str(),
                );
            };

            return new;
        }
        old.map(|o| o.min(new)).unwrap_or(new)
    }

    pub fn clear_cache(
        &self,
        best_objectives: bool,
        benchmarks: bool,
    ) -> Result<(), SettingsError> {
        let Some(store_dir) = &self.store_dir else {
            return Ok(());
        };
        if !std::fs::exists(store_dir).unwrap_or_default() {
            return Ok(());
        }

        let _ = std::fs::remove_dir_all(self.cache_dir()?);
        if best_objectives {
            let _ = std::fs::remove_file(self.bks_file()?);
            let _ = std::fs::remove_dir_all(self.bks_dir()?);
        }
        if benchmarks {
            let _ = std::fs::remove_dir_all(self.benchmark_dir()?);
        }

        Ok(())
    }
}

fn load_bks(path: Option<&PathBuf>, kind: &str) -> BTreeMap<String, u64> {
    if let Some(path) = path {
        if !std::fs::exists(path).is_ok_and(|exists| exists) {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Warning,
                &format!(
                    "Failed to read {kind} bks objectives at {}. Please make sure the file exists.",
                    path.to_string_lossy()
                ),
            );
            return BTreeMap::default();
        };
        let objectives = match std::fs::read_to_string(path) {
            Ok(settings) => settings,
            Err(err) => {
                let _ = write_diagnostic_detatched(
                    std::io::stderr(),
                    Severity::Warning,
                    &format!(
                        "Failed to read {kind} bks objectives at {}: {err}",
                        path.to_string_lossy()
                    ),
                );
                return BTreeMap::default();
            }
        };
        return match toml::from_str(&objectives) {
            Ok(s) => s,
            Err(err) => {
                let _ = write_diagnostic_detatched(
                    std::io::stderr(),
                    Severity::Warning,
                    &format!(
                        "Failed to parse {kind} bks objectives at {}: {err}",
                        path.to_string_lossy()
                    ),
                );
                return BTreeMap::default();
            }
        };
    };
    BTreeMap::default()
}

#[derive(Debug, Default, Deserialize)]
struct SettingsRepr {
    solver: Option<CommandRepr>,
    plotter: Option<CommandRepr>,

    store_dir: Option<PathBuf>,
    external_bks_objectives: Option<PathBuf>,
    external_bks: Option<PathBuf>,

    #[serde(default)]
    theme: Theme,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct CommandRepr {
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("No solution to this instance exists.")]
    NoSolutionExists,
    #[error(
        "No store directory has been configured. You can specify one in your '{VRP_CHECK_SETTINGS_PATH}'."
    )]
    MissingStoreDir,
    #[error("No solver has been configured and no solver was specified in the command.")]
    MissingSolver,
    #[error(
        "No directory containing external solutions has been configured. You can specify the directory in your '{VRP_CHECK_SETTINGS_PATH}'."
    )]
    MissingExternalSolutions,
    #[error("The file '{0}' could not be read because it doesn't exist.")]
    InexistentFile(PathBuf),
    #[error("An IO-error occured: {0}")]
    Io(std::io::Error),
}
