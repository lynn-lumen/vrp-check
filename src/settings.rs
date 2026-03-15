use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::Error,
    ops::Deref,
    path::{Path, PathBuf},
    process::{Command, exit},
    sync::RwLock,
};

use crate::{
    diagnostics::{Severity, write_diagnostic_detatched},
    parsing::SourceLayout,
    solution::{Solution, SolutionState},
};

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

fn load_vrp_settings() -> Option<Settings> {
    const VRP_CHECK_SETTINGS_PATH: &str = "vrp-check.toml";
    if !std::fs::exists(VRP_CHECK_SETTINGS_PATH).is_ok_and(|exists| exists) {
        return None;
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

    let objectives = {
        let calc = settings.store_dir.as_ref().map(|p| p.join("bks.toml"));
        let calc = load_bks(calc.as_ref(), "calculated");
        let exte = load_bks(settings.external_bks_objectives.as_ref(), "external");

        let mut objectives = calc.clone();
        for (k, v) in exte.iter() {
            let entry = objectives.entry(k.clone()).or_insert(*v);
            *entry = (*entry).min(*v);
        }
        objectives
    };
    Some(Settings {
        external_bks: settings.external_bks,
        bks_objectives: RwLock::new(objectives),
        solver: settings.solver,
        plotter: settings.plotter,
        store_dir: settings.store_dir,
    })
}

struct Settings {
    store_dir: Option<PathBuf>,

    external_bks: Option<PathBuf>,
    bks_objectives: RwLock<BTreeMap<String, u64>>,

    solver: Option<CommandRepr>,
    plotter: Option<CommandRepr>,
}
impl Settings {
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
    fn bks_dir(&self) -> std::io::Result<PathBuf> {
        self.store_dir
            .as_ref()
            .map(|p| p.join("bks"))
            .ok_or(Error::other("No store dir has been configured."))
    }

    pub fn solver_command(
        &self,
        solver: Option<PathBuf>,
        args: Vec<String>,
        instance: &Path,
    ) -> std::io::Result<(Command, String)> {
        let (solver, args) = if let Some(CommandRepr {
            command: stored_solver,
            args: stored_args,
        }) = self.solver.clone()
        {
            let mut args = args;
            args.extend_from_slice(&stored_args);
            (solver.unwrap_or(stored_solver), args)
        } else if let Some(solver) = solver {
            (solver, args)
        } else {
            let _ = write_diagnostic_detatched(
                std::io::stderr(),
                Severity::Error,
                "No solver has been configured. Please specify one via the CLI or the config file.",
            );
            exit(1);
        };
        let mut command = Command::new(&solver);
        command.arg(instance).args(&args);

        let mut command_str = String::new();
        command_str.push_str(&solver.to_string_lossy());
        command_str.push(' ');
        command_str.push_str(&instance.to_string_lossy());
        for arg in args.iter() {
            command_str.push(' ');
            command_str.push_str(arg);
        }

        Ok((command, command_str))
    }

    pub fn get_bks(&self, vrp_name: &str) -> Option<u64> {
        self.bks_objectives.clear_poison();
        let bks = self.bks_objectives.read().ok()?;
        bks.get(vrp_name).copied()
    }
    pub fn update_bks(&self, vrp_name: &str, solution: &Solution, source: &SourceLayout) -> u64 {
        let old = self.get_bks(vrp_name);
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
                    bks_dir.join(vrp_name).with_extension(".sol"),
                    source.as_str(),
                );
            };

            return new;
        }
        old.map(|o| o.min(new)).unwrap_or(new)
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
        let objectives = match std::fs::read_to_string("vrp-check.toml") {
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
}

#[derive(Debug, Clone, Default, Deserialize)]
struct CommandRepr {
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
}
