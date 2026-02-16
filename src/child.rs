use std::{
    fmt::Display,
    io::{Error, ErrorKind, Read},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
};

use bevy::ecs::resource::Resource;

use crate::{
    cli::SolverArgs,
    solution::{ParseSolutionError, Solution, Solution2, SolutionCheck},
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
                            Solution2::parse(buffer.clone(), vrp).print_diagnostics();
                            let solution = Solution::from_serialized(buffer).map(|s| {
                                let check = vrp.comment_solution(&s);
                                (s, check)
                            });
                            pending.push(solution);
                        } else {
                            self.buffer.push_str(&out);
                            self.buffer.push('\n');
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
            Self::Completed(status) => f.write_str(&format!("Solver exited with {status}")),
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
    let mut std_out = child.stdout.take().unwrap();
    thread::spawn(move || {
        let _ = sender.send(ChildProcessEvent::StdOut(String::from(
            r"OBJECTIVE 5
ROUTEA 1 2 3a 4 1
ROUTE 1 2 3a 4 1 abc
1 7 9 32 1
        ",
        )));
        let _ = sender.send(ChildProcessEvent::StdOut(String::new()));
        let _ = sender.send(ChildProcessEvent::StdOut(String::from(
            r"OBJECTIVE 5
ROUTE 1 1 2 3 4 1
ROUTE 2 2 3 4 1 19000000
ROUTE 3 1 700000 7 9 32 1
        ",
        )));
        let _ = sender.send(ChildProcessEvent::StdOut(String::new()));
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
                    string_buffer.push_str(&String::from_utf8_lossy(&bytes_buffer[0..n]));
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    // Reading would block. Ignore
                    // println!("child std out blocked");
                }
                Err(err) => {
                    // A genuine error occured.
                    send_err |= sender.send(ChildProcessEvent::Error(err)).is_err();
                }
            }

            // Check for lines and send them
            while let Some(linebreak) = string_buffer.find('\n') {
                send_err |= sender
                    .send(ChildProcessEvent::StdOut(
                        string_buffer[..linebreak].to_owned(),
                    ))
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
                    if !string_buffer.is_empty() {
                        let _ = sender.send(ChildProcessEvent::StdOut(string_buffer));
                    }
                    let _ = sender.send(ChildProcessEvent::Exit(exit_status));
                    break;
                }
                Ok(None) => (),
                Err(err) => panic!("{err}"),
            }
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
