//! Fail-soft process helpers — never wait forever on CUPS/npm/PrintTo.

use std::io::{self, Read};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

/// On Windows a program started from a window app opens a black console window of its
/// own. This stops that (Electron `windowsHide`).
pub fn hide_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// How a program ended. `code` is 127 when it could not be started, and 1 when it was
/// stopped after its time limit (same as labels/shared/detect.mjs `run`).
#[derive(Debug, Clone)]
pub struct Ran {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    /// The first line the program had to say, for the person at the desk.
    pub fn reason(&self, fallback: &str) -> String {
        [&self.stderr, &self.stdout]
            .into_iter()
            .find(|text| !text.trim().is_empty())
            .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()))
            .unwrap_or(fallback)
            .to_string()
    }
}

/// Run `command` to its end and keep everything it printed.
pub fn run(command: &mut Command, timeout: Duration) -> Ran {
    fn collect(pipe: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<String> {
        let (done, text) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = done.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        text
    }
    hide_window(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return Ran { code: 127, stdout: String::new(), stderr: err.to_string() },
    };
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status.code().unwrap_or(1)),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let text = |from: std::sync::mpsc::Receiver<String>| {
        from.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
    };
    let (stdout, stderr) = (text(stdout), text(stderr));
    match code {
        Some(code) => Ran { code, stdout, stderr },
        None => Ran {
            code: 1,
            stdout,
            stderr: format!("No answer within {} seconds.\n{stderr}", timeout.as_secs()),
        },
    }
}

/// Run `command`, killing it if it exceeds `timeout`. Returns exit status or error.
pub fn status_with_timeout(command: &mut Command, timeout: Duration) -> io::Result<ExitStatus> {
    command.stdin(Stdio::null());
    let mut child = hide_window(command).spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) => return Ok(status),
            None => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("process exceeded {}s", timeout.as_secs()),
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Like `status_with_timeout`, but also returns what the command printed on stdout.
/// Stderr is dropped.
pub fn output_with_timeout(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = hide_window(command).spawn()?;
    // Read on a second thread: a full pipe would otherwise stop the command from exiting.
    let mut pipe = child.stdout.take();
    let (done, printed) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut stdout = Vec::new();
        if let Some(pipe) = pipe.as_mut() {
            let _ = pipe.read_to_end(&mut stdout);
        }
        let _ = done.send(stdout);
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("process exceeded {}s", timeout.as_secs()),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = printed
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}
