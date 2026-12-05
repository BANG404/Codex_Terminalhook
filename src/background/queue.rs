use crate::bridge;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{process::Command, time::timeout};

const CLI_TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT_LIMIT: u64 = 16 * 1024;

pub(super) enum Error {
    BeforeLaunch(String),
    Uncertain(String),
}

struct Output {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

impl Output {
    fn detail(&self) -> String {
        let diagnostics = self.stderr.trim();
        if diagnostics.is_empty() {
            self.status.to_string()
        } else {
            format!("{}: {diagnostics}", self.status)
        }
    }
}

pub(super) async fn verify() -> Result<(), String> {
    let output = invoke(&["queue", "--help"], "check for codex queue")
        .await
        .map_err(|error| match error {
            Error::BeforeLaunch(message) | Error::Uncertain(message) => message,
        })?;
    if !output.status.success()
        || !output.stdout.contains("--thread")
        || !output.stdout.contains("--message")
    {
        return Err(format!(
            "TerminalHook needs a Codex CLI with 'codex queue --thread --message' support: {}",
            output.detail()
        ));
    }
    Ok(())
}

pub(super) async fn send(thread_id: &str, task_id: &str) -> Result<String, Error> {
    // Codex treats queue messages as user input. Keep process output in get_task.
    let message = format!(
        "TerminalHook task {task_id} finished. Call TerminalHook get_task once with task_id {task_id} to read the saved result. Report the result without rerunning the command."
    );
    let thread_id = uuid::Uuid::parse_str(thread_id)
        .map_err(|error| Error::BeforeLaunch(format!("Invalid Codex thread ID: {error}")))?
        .to_string();
    let output = invoke(
        &["queue", "--thread", &thread_id, "--message", &message],
        "queue the TerminalHook completion",
    )
    .await?;
    if !output.status.success() {
        return Err(Error::Uncertain(format!(
            "codex queue did not confirm admission: {}",
            output.detail()
        )));
    }
    let suffix = format!(" for thread {thread_id}.");
    output
        .stdout
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Queued message ")?
                .strip_suffix(&suffix)
        })
        .filter(|id| uuid::Uuid::parse_str(id).is_ok())
        .map(str::to_owned)
        .ok_or_else(|| Error::Uncertain("codex queue returned an unrecognized receipt".into()))
}

async fn invoke(args: &[&str], operation: &str) -> Result<Output, Error> {
    let (program, source) =
        bridge::codex_bin(|key| std::env::var_os(key)).map_err(Error::BeforeLaunch)?;
    let before_launch = |error: std::io::Error| {
        Error::BeforeLaunch(format!(
            "Cannot {operation} using {program:?} ({source}): {error}"
        ))
    };
    let mut stdout = tempfile::tempfile().map_err(before_launch)?;
    let mut stderr = tempfile::tempfile().map_err(before_launch)?;
    // Use files so inherited output handles cannot hold up CLI completion.
    let mut command = Command::new(&program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout.try_clone().map_err(before_launch)?))
        .stderr(Stdio::from(stderr.try_clone().map_err(before_launch)?))
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().map_err(before_launch)?;
    let status = timeout(CLI_TIMEOUT, child.wait())
        .await
        .map_err(|_| Error::Uncertain(format!("{operation} timed out using {program:?}")))?
        .map_err(|error| {
            Error::Uncertain(format!("Cannot {operation} using {program:?}: {error}"))
        })?;
    let read_error = |error| {
        Error::Uncertain(format!(
            "Cannot read output for {operation} using {program:?}: {error}"
        ))
    };
    Ok(Output {
        status,
        stdout: read_tail(&mut stdout).map_err(read_error)?,
        stderr: read_tail(&mut stderr).map_err(read_error)?,
    })
}

fn read_tail(file: &mut File) -> std::io::Result<String> {
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(OUTPUT_LIMIT)))?;
    let mut bytes = Vec::new();
    file.take(OUTPUT_LIMIT).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
