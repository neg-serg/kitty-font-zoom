//! Subprocess helper preserving the original argv and stdio behavior.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::process::{Child, Command, Stdio};

use crate::env;

#[derive(Clone, Copy)]
pub enum Sink {
    Inherit,
    Null,
    Capture,
}

#[derive(Clone, Copy)]
pub struct Diag<'a> {
    pub program: &'a [u8],
    pub line: u32,
}

pub struct Cmd<'a> {
    tool: &'a [u8],
    args: Vec<OsString>,
    stdout: Sink,
    stderr: Sink,
    diag: Option<Diag<'a>>,
}

pub struct Outcome {
    pub code: i32,
    pub stdout: Vec<u8>,
}

impl<'a> Cmd<'a> {
    pub fn new(tool: &'a str) -> Self {
        Self {
            tool: tool.as_bytes(),
            args: Vec::new(),
            stdout: Sink::Inherit,
            stderr: Sink::Inherit,
            diag: None,
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn arg_bytes(mut self, arg: &[u8]) -> Self {
        self.args.push(env::os_string(arg));
        self
    }

    pub fn stdout(mut self, sink: Sink) -> Self {
        self.stdout = sink;
        self
    }

    pub fn stderr(mut self, sink: Sink) -> Self {
        self.stderr = sink;
        self
    }

    pub fn diag(mut self, program: &'a [u8], line: u32) -> Self {
        self.diag = Some(Diag { program, line });
        self
    }

    fn spawn_child(self) -> Result<Child, Outcome> {
        let mut command = Command::new(std::ffi::OsStr::from_bytes(self.tool));
        command.args(&self.args);
        command.stdin(Stdio::inherit());
        match self.stdout {
            Sink::Inherit => command.stdout(Stdio::inherit()),
            Sink::Null => command.stdout(Stdio::null()),
            Sink::Capture => command.stdout(Stdio::piped()),
        };
        match self.stderr {
            Sink::Inherit => command.stderr(Stdio::inherit()),
            Sink::Null => command.stderr(Stdio::null()),
            Sink::Capture => command.stderr(Stdio::piped()),
        };
        command.spawn().map_err(|error| {
            let code = match error.raw_os_error() {
                Some(2) => 127,
                Some(13) => 126,
                _ if error.kind() == std::io::ErrorKind::NotFound => 127,
                _ => 126,
            };
            if let Some(diag) = self.diag {
                let message = if self.tool.contains(&b'/') {
                    env::path_failure_message(diag.program, diag.line, self.tool, &error)
                } else {
                    env::not_found_message(diag.program, diag.line, self.tool)
                };
                match self.stderr {
                    Sink::Inherit => env::err(&message),
                    Sink::Null | Sink::Capture => {}
                }
            }
            Outcome {
                code,
                stdout: Vec::new(),
            }
        })
    }

    pub fn run(self) -> Outcome {
        let child = match self.spawn_child() {
            Ok(child) => child,
            Err(outcome) => return outcome,
        };
        match child.wait_with_output() {
            Ok(output) => Outcome {
                code: env::status_code(output.status),
                stdout: output.stdout,
            },
            Err(_) => Outcome {
                code: 1,
                stdout: Vec::new(),
            },
        }
    }
}
