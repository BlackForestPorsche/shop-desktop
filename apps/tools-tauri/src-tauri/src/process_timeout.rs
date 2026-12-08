//! Fail-soft process helpers — never wait forever on CUPS/npm/PrintTo.

use std::io;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Run `command`, killing it if it exceeds `timeout`. Returns exit status or error.
pub fn status_with_timeout(command: &mut Command, timeout: Duration) -> io::Result<ExitStatus> {
    command.stdin(Stdio::null());
    let mut child = command.spawn()?;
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
