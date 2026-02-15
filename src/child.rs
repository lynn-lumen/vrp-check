use std::{
    fmt::Display,
    io::{BufRead, BufReader, Error},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
};

use bevy::ecs::resource::Resource;

use crate::{
    cli::SolverArgs,
    solution::{ParseSolutionError, Solution, SolutionCheck},
    vrp::Vrp,
};

#[derive(Debug, Resource)]
pub struct ChildProcessWatcher {
    receiver: Option<Receiver<ChildProcessEvent>>,
    buffer: String,
    exit_status: Option<ExitStatus>,

    command: Option<String>,
}
impl ChildProcessWatcher {
    pub fn new_unconnected() -> Self {
        Self {
            receiver: None,
            buffer: String::new(),
            exit_status: None,
            command: None,
        }
    }
    pub fn new_from_command(solver: SolverArgs, instance: &Path) -> Result<Self, Error> {
        let (command, command_str) = solver_command(solver, instance);
        let receiver = spawn_process(command)?;
        Ok(Self {
            receiver: Some(receiver),
            buffer: String::new(),
            exit_status: None,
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

    pub fn read_solutions(
        &mut self,
        vrp: &Vrp,
    ) -> Vec<Result<(Solution, SolutionCheck), ParseSolutionError>> {
        let mut pending = vec![];
        if let Some(receiver) = &self.receiver {
            for event in receiver.try_iter() {
                match event {
                    ChildProcessEvent::StdOut(out) => {
                        if out.trim().is_empty() {
                            let mut buffer = String::new();
                            std::mem::swap(&mut self.buffer, &mut buffer);

                            let solution = Solution::from_serialized(buffer).map(|s| {
                                let check = vrp.comment_solution(&s);
                                (s, check)
                            });
                            pending.push(solution);
                        } else {
                            self.buffer.push_str(&out);
                        }
                    }
                    ChildProcessEvent::Error(err) => eprintln!("Internal error: {err}"),
                    ChildProcessEvent::Exit(exit_status) => self.exit_status = Some(exit_status),
                }
            }
        };

        pending
    }

    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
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
            Self::Completed(status) => {
                f.write_str(&format!("Solver completed with exit code {status}"))
            }
        }
    }
}

#[derive(Debug)]
enum ChildProcessEvent {
    StdOut(String),
    Exit(ExitStatus),
    Error(Error),
}

fn spawn_process(mut command: Command) -> Result<Receiver<ChildProcessEvent>, Error> {
    let (sender, receiver) = channel();

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let std_out = child.stdout.take().unwrap();
    thread::spawn(move || {
        let reader = BufReader::new(std_out);
        for line in reader.lines() {
            let send_status = match line {
                Ok(line) => sender.send(ChildProcessEvent::StdOut(line)),
                Err(err) => sender.send(ChildProcessEvent::Error(err)),
            };
            if send_status.is_err() {
                // The app was closed. Close the child process and terminate.
                child.kill().expect("Failed to kill the child process.");
                break;
            }
        }
        if let Ok(Some(exit_status)) = child.try_wait() {
            let _ = sender.send(ChildProcessEvent::Exit(exit_status));
        }
    });
    Ok(receiver)
}

fn solver_command(solver: SolverArgs, instance: &Path) -> (Command, String) {
    let mut command = Command::new(&solver.solver);
    command.arg(instance).args(&solver.solver_args);

    let mut command_str = String::new();
    command_str.push_str(&solver.solver.to_string_lossy());
    command_str.push(' ');
    command_str.push_str(&instance.to_string_lossy());
    for arg in &solver.solver_args {
        command_str.push(' ');
        command_str.push_str(arg);
    }

    (command, command_str)
}
