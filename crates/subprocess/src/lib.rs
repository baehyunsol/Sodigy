use std::io::{Error as IoError, Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,

    // This might be inaccurate if the process finishes quickly.
    pub elapsed_ms: u64,
}

impl Output {
    pub fn success(&self) -> bool {
        self.status.success()
    }

    pub fn code(&self) -> Option<i32> {
        self.status.code()
    }
}

#[derive(Debug)]
pub enum SubprocessError {
    Timeout,
    NonzeroStatus { code: Option<i32> },
    IoError(IoError),
}

// It always captures stdout/stderr. If `dump_output` is set, it dumps the
// captured output to the current process' stdout/stderr.
pub fn run(
    binary: &str,
    args: &[&str],
    cwd: &str,
    timeout: f32,  // seconds
    dump_output: bool,
    check_nonzero_status: bool,
) -> Result<Output, SubprocessError> {
    let timeout = (timeout * 1000.0) as u128;
    let mut child_process = Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut child_stdout = child_process.stdout.take().unwrap();
    let mut child_stderr = child_process.stderr.take().unwrap();

    let stdout_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = child_stdout.read_to_end(&mut buf);
        buf
    });
    let stderr_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = child_stderr.read_to_end(&mut buf);
        buf
    });

    let started_at = Instant::now();
    let mut sleep_for = 1;

    let status: Result<ExitStatus, SubprocessError> = loop {
        if Instant::now().duration_since(started_at).as_millis() > timeout {
            child_process.kill()?;
            child_process.wait()?;
            break Err(SubprocessError::Timeout);
        }

        match child_process.try_wait()? {
            Some(status) => {
                break Ok(status);
            },
            None => {
                thread::sleep(Duration::from_millis(sleep_for));
                sleep_for = (sleep_for * 2).min(128);
            },
        }
    };

    let elapsed_ms = Instant::now().duration_since(started_at).as_millis() as u64;
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();

    if dump_output {
        std::io::stdout().write_all(&stdout)?;
        std::io::stderr().write_all(&stderr)?;
    }

    let status = status?;

    if check_nonzero_status && !status.success() {
        // println!("{}", String::from_utf8_lossy(&stdout));
        // eprintln!("{}", String::from_utf8_lossy(&stderr));
        return Err(SubprocessError::NonzeroStatus { code: status.code() });
    }

    Ok(Output {
        status,
        stdout,
        stderr,
        elapsed_ms,
    })
}

impl From<IoError> for SubprocessError {
    fn from(e: IoError) -> SubprocessError {
        SubprocessError::IoError(e)
    }
}

