use std::{
    fmt::Display,
    io::{Error, ErrorKind, Read},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use bevy::ecs::resource::Resource;
use sysinfo::{Pid, System};

use crate::{
    SETTINGS,
    cli::SolverArgs,
    solution::{SolutionCollection, ValidationMode},
    vrp::Vrp,
};

#[derive(Debug, Resource)]
pub struct ChildProcessWatcher {
    receiver: Option<Receiver<ChildProcessEvent>>,
    buffer: String,
    exit_status: Option<ExitStatus>,

    start_time: Instant,
    exit_time: Option<Instant>,

    peak_ram: Option<u64>,
    watch_ram: bool,

    command: Option<String>,
}
impl ChildProcessWatcher {
    pub fn new_unconnected() -> Self {
        Self {
            receiver: None,
            buffer: String::new(),
            exit_status: None,
            start_time: Instant::now(),
            exit_time: None,
            peak_ram: None,
            watch_ram: false,
            command: None,
        }
    }
    pub fn new_from_command(
        solver: SolverArgs,
        instance: &Path,
        validation: ValidationMode,
        auto_print_diagnostics: bool,
        watch_ram: bool,
        vrp_name: &str,
        run_number: Option<usize>,
    ) -> Result<(Self, SolutionCollection), Error> {
        let cache_file = (!solver.no_cache)
            .then(|| SETTINGS.cache_file(vrp_name).ok())
            .flatten();
        let (command, command_str) = SETTINGS.solver_command(solver, run_number, instance)?;
        let receiver = spawn_process(command, watch_ram)?;

        let child = Self {
            receiver: Some(receiver),
            buffer: String::new(),
            exit_status: None,
            start_time: Instant::now(),
            exit_time: None,
            peak_ram: None,
            watch_ram,
            command: Some(command_str),
        };
        let mut solutions = SolutionCollection::new(validation, auto_print_diagnostics);
        if let Some(path) = cache_file {
            solutions = solutions.with_source_file(path);
        };
        Ok((child, solutions))
    }

    pub fn status(&self) -> ChildProcessStatus {
        if self.receiver.is_none() {
            ChildProcessStatus::NotConnected
        } else if let Some(exit_status) = self.exit_status {
            ChildProcessStatus::Completed(exit_status)
        } else if self.buffer.is_empty() {
            ChildProcessStatus::Waiting
        } else {
            ChildProcessStatus::Receiving
        }
    }

    pub fn add_lines_to(&mut self, solutions: &mut SolutionCollection, vrp: &Vrp) {
        if let Some(receiver) = &self.receiver {
            for event in receiver.try_iter() {
                match event {
                    ChildProcessEvent::StdOut { line, received_at } => {
                        solutions.add_line(
                            &line,
                            Some(received_at.duration_since(self.start_time)),
                            vrp,
                        );
                    }
                    ChildProcessEvent::Error(err) => eprintln!("Internal error: {err}"),
                    ChildProcessEvent::RamUsage(ram) => {
                        if self.watch_ram {
                            self.peak_ram = Some(self.peak_ram.unwrap_or(ram).max(ram));
                        }
                    }
                    ChildProcessEvent::Exit { exit_status, at } => {
                        self.exit_status = Some(exit_status);
                        self.exit_time = Some(at);
                        solutions.finish(vrp);
                    }
                }
            }
        };
    }

    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }

    pub fn exit_time(&self) -> Duration {
        self.exit_time
            .map(|t| t.duration_since(self.start_time))
            .unwrap_or(Duration::MAX)
    }

    pub fn peak_ram(&self) -> Option<u64> {
        self.peak_ram
    }
}
#[derive(Debug, Clone, Copy)]
pub enum ChildProcessStatus {
    NotConnected,
    Waiting,
    Receiving,
    Completed(ExitStatus),
}
impl Display for ChildProcessStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Waiting => f.write_str("Waiting for solution"),
            Self::Receiving => f.write_str("Receiving solution"),
            Self::NotConnected => f.write_str("No solver connected"),
            Self::Completed(status) => f.write_str(&format!("Solver exited with {status}")),
        }
    }
}

#[derive(Debug)]
enum ChildProcessEvent {
    StdOut {
        line: String,
        received_at: Instant,
    },
    Exit {
        exit_status: ExitStatus,
        at: Instant,
    },
    RamUsage(u64),
    Error(Error),
}

fn spawn_process(
    mut command: Command,
    watch_ram: bool,
) -> Result<Receiver<ChildProcessEvent>, Error> {
    let (sender, receiver) = channel();
    let (kill_sender, kill_receiver) = channel();

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;

    let pid = Pid::from_u32(child.id());
    let ram_sender = sender.clone();
    if sysinfo::IS_SUPPORTED_SYSTEM && watch_ram {
        thread::spawn(move || {
            let mut system = System::new();
            let mut was_spawned = false;
            loop {
                system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
                if let Some(process) = system.process(pid) {
                    was_spawned = true;
                    let ram = process.memory();
                    if ram_sender.send(ChildProcessEvent::RamUsage(ram)).is_err() {
                        break;
                    }
                } else if was_spawned {
                    break;
                }
                if kill_receiver.try_recv().is_ok() {
                    break;
                }
            }
        });
    }

    let mut std_out = child.stdout.take().unwrap();
    thread::spawn(move || {
        let mut string_buffer = String::new();
        let mut bytes_buffer = [0u8; 1024];
        loop {
            // A failing send indicates the app has exited.
            let mut send_err = false;

            // Read childs std_out
            let read_result = std_out.read(&mut bytes_buffer);
            match read_result {
                Ok(0) => {
                    // No data read. The child process MAY but does not have to have exited.
                    // println!("0 bytes read");
                }
                Ok(n) => {
                    // n bytes read
                    let new_text = String::from_utf8_lossy(&bytes_buffer[0..n]);
                    string_buffer.push_str(&new_text);
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    // Reading would block. Ignore
                }
                Err(err) => {
                    // A genuine error occured.
                    send_err |= sender.send(ChildProcessEvent::Error(err)).is_err();
                }
            }

            // Check for lines and send them
            let received_at = Instant::now();
            while let Some(linebreak) = string_buffer.find('\n') {
                send_err |= sender
                    .send(ChildProcessEvent::StdOut {
                        line: string_buffer[..linebreak].to_owned(),
                        received_at,
                    })
                    .is_err();
                string_buffer = string_buffer[linebreak + 1..].to_owned();
            }
            if send_err {
                // The app was closed. Close the child process and terminate.
                child.kill().expect("Failed to kill the child process.");
                let _ = kill_sender.send(());
                break;
            }

            // Check whether the child has exited
            match child.try_wait() {
                Ok(Some(exit_status)) => {
                    let mut buffer = vec![];
                    if let Ok(n) = std_out.read_to_end(&mut buffer) {
                        let new_text = String::from_utf8_lossy(&buffer[0..n]);
                        string_buffer.push_str(&new_text);
                    };
                    let received_at = Instant::now();
                    while let Some(linebreak) = string_buffer.find('\n') {
                        let _ = sender
                            .send(ChildProcessEvent::StdOut {
                                line: string_buffer[..linebreak].to_owned(),
                                received_at,
                            })
                            .is_err();
                        string_buffer = string_buffer[linebreak + 1..].to_owned();
                    }

                    let _ = sender.send(ChildProcessEvent::Exit {
                        exit_status,
                        at: Instant::now(),
                    });
                    let _ = kill_sender.send(());
                    break;
                }
                Ok(None) => (),
                Err(err) => panic!("{err}"),
            }
        }
    });
    Ok(receiver)
}
