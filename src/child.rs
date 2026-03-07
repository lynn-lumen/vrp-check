use std::{
    fmt::Display,
    fs::File,
    io::{Error, ErrorKind, Read, Write},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use bevy::ecs::resource::Resource;

use crate::{
    SETTINGS,
    cli::SolverArgs,
    solution::{Solution, SolutionCollection},
    vrp::Vrp,
};

#[derive(Debug, Resource)]
pub struct ChildProcessWatcher {
    receiver: Option<Receiver<ChildProcessEvent>>,
    buffer: String,
    exit_status: Option<ExitStatus>,

    exit_time: Option<Instant>,
    comment_times: Vec<(String, Instant)>,

    command: Option<String>,
}
impl ChildProcessWatcher {
    pub fn new_unconnected() -> Self {
        Self {
            receiver: None,
            buffer: String::new(),
            exit_status: None,
            comment_times: vec![],
            exit_time: None,
            command: None,
        }
    }
    pub fn new_from_command(
        solver: SolverArgs,
        instance: &Path,
        vrp_hash: u64,
    ) -> Result<Self, Error> {
        let cache_file = (!solver.no_cache)
            .then(|| {
                SETTINGS
                    .cache_dir()
                    .map(|d| d.join(format!("{vrp_hash}.vrpsol")))
                    .and_then(|path| {
                        std::fs::create_dir_all(path.parent().unwrap())?;
                        std::fs::File::create(path)
                    })
                    .ok()
            })
            .flatten();
        let (command, command_str) =
            SETTINGS.solver_command(solver.solver, solver.solver_args, instance)?;
        let receiver = spawn_process(command, cache_file)?;
        Ok(Self {
            receiver: Some(receiver),
            buffer: String::new(),
            exit_status: None,
            comment_times: vec![],
            exit_time: None,
            command: Some(command_str),
        })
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

    pub fn add_lines_to(
        &mut self,
        solutions: &mut SolutionCollection,
        vrp: &Vrp,
        print_diagnostics: bool,
    ) {
        if let Some(receiver) = &self.receiver {
            for event in receiver.try_iter() {
                match event {
                    ChildProcessEvent::StdOut { line, received_at } => {
                        solutions.add_line(&line, vrp, print_diagnostics);
                    }
                    ChildProcessEvent::Error(err) => eprintln!("Internal error: {err}"),
                    ChildProcessEvent::Exit { exit_status, at } => {
                        self.exit_status = Some(exit_status);
                        self.exit_time = Some(at);
                        solutions.finish(vrp, print_diagnostics);
                    }
                }
            }
        };
    }

    pub fn read_solutions(&mut self, vrp: &Vrp) -> Vec<Solution> {
        let mut pending = vec![];
        if let Some(receiver) = &self.receiver {
            for event in receiver.try_iter() {
                match event {
                    ChildProcessEvent::StdOut { line, received_at } => {
                        if line.starts_with("COMMENT") {
                            self.comment_times.push((line.clone(), received_at));
                        }
                        if line.trim().is_empty() {
                            pending.push(Solution::parse(self.buffer.clone(), vrp));
                            self.buffer.clear();
                        } else {
                            self.buffer.push_str(&line);
                            self.buffer.push('\n');
                        }
                    }
                    ChildProcessEvent::Error(err) => eprintln!("Internal error: {err}"),
                    ChildProcessEvent::Exit { exit_status, at } => {
                        self.exit_status = Some(exit_status);
                        self.exit_time = Some(at);
                        if !self.buffer.trim().is_empty() {
                            pending.push(Solution::parse(self.buffer.clone(), vrp));
                            self.buffer.clear();
                        }
                    }
                }
            }
        };

        pending
    }

    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }

    pub fn comment_times(&self) -> &[(String, Instant)] {
        &self.comment_times
    }

    pub fn exit_time(&self) -> Instant {
        self.exit_time
            .unwrap_or(Instant::now() + Duration::from_hours(24 * 365))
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
    Error(Error),
}

fn spawn_process(
    mut command: Command,
    mut cache_file: Option<File>,
) -> Result<Receiver<ChildProcessEvent>, Error> {
    let (sender, receiver) = channel();

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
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
                    if let Some(cache_file) = &mut cache_file {
                        let _ = cache_file.write_all(&bytes_buffer[0..n]);
                    };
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
                    break;
                }
                Ok(None) => (),
                Err(err) => panic!("{err}"),
            }
        }
    });
    Ok(receiver)
}
