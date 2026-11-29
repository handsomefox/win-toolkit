//! The background worker: a single thread that runs operations and tails their
//! captured output, talking to the UI over channels. The UI thread never blocks
//! on a running operation.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use eframe::egui;
use toolkit_core::{
    CommandLine, Elevation, Execution, Operation, POWERSHELL, SystemInfo, compact_lines,
    console_lines, elevated_cmd_parameters, looks_like_utf16le, system_program_path,
};
use toolkit_platform::{ExecError, launch, run_capture, run_elevated};

/// How often the worker re-reads the output file while an operation runs.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) enum Command {
    /// Run an operation, capturing its output.
    Run(Operation),
}

pub(crate) enum Event {
    /// The latest full set of output lines captured so far (replaces the
    /// previous set in the UI).
    Output { lines: Vec<String> },
    /// The operation finished (or could not be launched).
    Finished(Outcome),
}

/// How a run ended.
pub(crate) enum Outcome {
    /// The command exited with status zero.
    Success,
    /// The command exited with a non-zero status.
    Failed(i32),
    /// The user dismissed the UAC prompt.
    Declined,
    /// The operation could not be launched or polled.
    Error(String),
}

impl Outcome {
    fn from_exit_code(code: i32) -> Self {
        if code == 0 {
            Outcome::Success
        } else {
            Outcome::Failed(code)
        }
    }
}

pub(crate) struct Worker {
    commands: Sender<Command>,
    events: Receiver<Event>,
}

impl Worker {
    /// Hands `command` to the worker thread. Returns false if the thread has
    /// stopped.
    pub(crate) fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    /// The next waiting event. `Disconnected` means the worker thread has
    /// stopped and every event it sent has been read.
    pub(crate) fn try_recv(&self) -> Result<Event, TryRecvError> {
        self.events.try_recv()
    }

    /// A worker whose thread has already stopped.
    #[cfg(test)]
    pub(crate) fn stopped() -> Self {
        let (commands, _) = crossbeam_channel::unbounded();
        let (_, events) = crossbeam_channel::bounded(1);
        Worker { commands, events }
    }
}

/// Spawns the worker thread. It holds a clone of the egui context so every event
/// is followed by a repaint request.
pub(crate) fn spawn(ctx: egui::Context) -> Worker {
    let (command_tx, command_rx) = crossbeam_channel::unbounded::<Command>();
    // Bound retained output if the UI is stalled. Child output goes to disk,
    // so backpressure here cannot fill a pipe and deadlock the child process.
    let (event_tx, event_rx) = crossbeam_channel::bounded::<Event>(4);

    std::thread::Builder::new()
        .name("toolkit-worker".to_owned())
        .spawn(move || run(&ctx, &command_rx, &event_tx))
        .expect("failed to spawn worker thread");

    Worker {
        commands: command_tx,
        events: event_rx,
    }
}

/// Collects the Overview's system information on a new thread, then repaints.
///
/// It gets its own thread rather than the worker's queue, because an operation
/// such as `sfc` keeps the worker busy for many minutes. If the thread cannot
/// start or panics, the receiver disconnects with nothing in it.
pub(crate) fn collect_system_info(ctx: egui::Context) -> Receiver<SystemInfo> {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let spawned = std::thread::Builder::new()
        .name("toolkit-sysinfo".to_owned())
        .spawn(move || {
            let _ = sender.send(toolkit_platform::system_info());
            ctx.request_repaint();
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start collecting system information");
    }
    receiver
}

fn run(ctx: &egui::Context, commands: &Receiver<Command>, events: &Sender<Event>) {
    let emit = |event: Event| {
        let _ = events.send(event);
        ctx.request_repaint();
    };
    while let Ok(command) = commands.recv() {
        match command {
            Command::Run(operation) => run_operation(&operation, &emit),
        }
    }
}

fn run_operation(operation: &Operation, emit: &impl Fn(Event)) {
    let system_dir = toolkit_platform::system_directory();
    let system_dir = system_dir.to_string_lossy();
    match &operation.execution {
        Execution::Launch { target, args } => {
            // A bare name such as `dxdiag` would be looked up in the app's
            // folder and the working directory first.
            let target = system_program_path(target, &system_dir).unwrap_or_else(|| target.clone());
            run_launch(operation, &target, args, emit);
        }
        Execution::Capture(command) => {
            let powershell = toolkit_platform::windows_powershell();
            let command = command.with_program_path(POWERSHELL, &powershell.to_string_lossy());
            if operation.elevation == Elevation::Administrator {
                run_elevated_capture(operation, &command, emit);
            } else {
                // `Command` looks a bare name up in the app's own folder
                // first. The elevated `cmd.exe` starts in the system
                // directory, so its lookup finds the real tool.
                let command = command.with_system_directory(&system_dir);
                run_unelevated_capture(operation, &command, emit);
            }
        }
    }
}

/// Opens a program/file/folder without capturing output.
fn run_launch(operation: &Operation, target: &str, args: &[String], emit: &impl Fn(Event)) {
    tracing::info!(operation = operation.id, target, "launching target");
    match launch(target, args) {
        Ok(()) => emit(Event::Finished(Outcome::Success)),
        Err(err) => {
            tracing::warn!(operation = operation.id, "launch failed: {err}");
            emit(Event::Finished(Outcome::Error(err.to_string())));
        }
    }
}

/// Runs a quick unelevated command to completion and reports its output.
fn run_unelevated_capture(operation: &Operation, command: &CommandLine, emit: &impl Fn(Event)) {
    let CommandLine::Program(spec) = command else {
        emit(Event::Finished(Outcome::Error(
            "this operation requires elevation to run".to_owned(),
        )));
        return;
    };
    tracing::info!(operation = operation.id, "running unelevated command");
    match run_capture(&spec.program, &spec.args) {
        Ok(result) => {
            emit(Event::Output {
                lines: compact_lines(&console_lines(&result.output)),
            });
            tracing::info!(
                operation = operation.id,
                code = result.code,
                "command finished"
            );
            emit(Event::Finished(Outcome::from_exit_code(result.code)));
        }
        Err(err) => {
            tracing::warn!(operation = operation.id, "command failed: {err}");
            emit(Event::Finished(Outcome::Error(err.to_string())));
        }
    }
}

/// Launches an elevated child, tailing its captured output until it exits.
fn run_elevated_capture(operation: &Operation, command: &CommandLine, emit: &impl Fn(Event)) {
    let Some(output_path) = output_path(operation.id) else {
        emit(Event::Finished(Outcome::Error(
            "could not resolve the output directory".to_owned(),
        )));
        return;
    };
    if let Some(parent) = output_path.parent()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        emit(Event::Finished(Outcome::Error(format!(
            "could not create the output directory: {err}"
        ))));
        return;
    }
    if let Some(parent) = output_path.parent() {
        // Leave room for this run's log.
        prune_run_logs(parent, MAX_RUN_LOGS - 1);
    }

    let parameters = elevated_cmd_parameters(command, &output_path.to_string_lossy());
    tracing::info!(operation = operation.id, "launching elevated operation");
    // By full path: a bare `cmd.exe` would be looked up in the working
    // directory first, and whatever sits there under that name would run
    // elevated.
    let cmd = toolkit_platform::system_directory().join("cmd.exe");
    let child = match run_elevated(&cmd.to_string_lossy(), &parameters) {
        Ok(child) => child,
        Err(ExecError::Declined) => {
            tracing::info!(operation = operation.id, "elevation declined");
            emit(Event::Finished(Outcome::Declined));
            return;
        }
        Err(err) => {
            tracing::warn!(operation = operation.id, "launch failed: {err}");
            emit(Event::Finished(Outcome::Error(err.to_string())));
            return;
        }
    };

    let mut tail = LogTail::default();
    loop {
        std::thread::sleep(POLL_INTERVAL);
        if let Some(lines) = tail.read(&output_path) {
            emit(Event::Output { lines });
        }
        match child.try_exit_code() {
            Ok(Some(code)) => {
                // A final read captures anything written between the last poll
                // and exit.
                if let Some(lines) = tail.read(&output_path) {
                    emit(Event::Output { lines });
                }
                tracing::info!(operation = operation.id, code, "operation finished");
                emit(Event::Finished(Outcome::from_exit_code(code)));
                return;
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(operation = operation.id, "polling failed: {err}");
                emit(Event::Finished(Outcome::Error(err.to_string())));
                return;
            }
        }
    }
}

/// How many logs of elevated runs the `runs` folder keeps.
const MAX_RUN_LOGS: usize = 50;

/// The format of the time stamp in a run log's name.
const RUN_STAMP: &str = "%Y%m%d-%H%M%S";

fn output_path(operation_id: &str) -> Option<PathBuf> {
    let stamp = jiff::ZonedDateTime::now().strftime(RUN_STAMP).to_string();
    toolkit_platform::runs_dir().map(|dir| dir.join(format!("{operation_id}-{stamp}.log")))
}

/// The time stamp in the name of a log [`output_path`] makes:
/// `<operation id>-YYYYMMDD-HHMMSS.log`, where the id is lowercase letters,
/// digits, and hyphens, and the time exists. `None` for any other name.
fn run_log_stamp(name: &str) -> Option<jiff::civil::DateTime> {
    let stem = name.strip_suffix(".log")?;
    let split = stem.len().checked_sub("-YYYYMMDD-HHMMSS".len())?;
    let id = stem.get(..split)?;
    let stamp = stem.get(split..)?.strip_prefix('-')?;
    let id_ok = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    let stamp_ok = stamp.bytes().enumerate().all(|(index, byte)| match index {
        8 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    if !id_ok || !stamp_ok {
        return None;
    }
    jiff::civil::DateTime::strptime(RUN_STAMP, stamp).ok()
}

/// Deletes the oldest of this app's run logs in `dir` beyond the newest
/// `keep`, by the time in their names. Other files are left alone.
fn prune_run_logs(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut logs: Vec<(jiff::civil::DateTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let stamp = run_log_stamp(entry.file_name().to_str()?)?;
            Some((stamp, entry.path()))
        })
        .collect();
    logs.sort();
    let excess = logs.len().saturating_sub(keep);
    for (_, path) in logs.into_iter().take(excess) {
        if let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!(%error, "could not delete the old run log {}", path.display());
        }
    }
}

const MAX_DISPLAY_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct LogTail {
    offset: u64,
    bytes: Vec<u8>,
    utf16: bool,
    clipped: bool,
}

impl LogTail {
    fn read(&mut self, path: &Path) -> Option<Vec<String>> {
        self.read_file(path).ok().flatten()
    }

    fn read_file(&mut self, path: &Path) -> std::io::Result<Option<Vec<String>>> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        if length == self.offset {
            return Ok(None);
        }
        if length < self.offset {
            *self = Self::default();
        }
        if self.offset < 64 {
            let mut sample = [0_u8; 64];
            let count = file.read(&mut sample)?;
            let sample = &sample[..count];
            self.utf16 = sample.starts_with(&[0xff, 0xfe]) || looks_like_utf16le(sample);
        }
        // Skip output older than the display window after a long pause. The
        // complete log stays on disk; each read and event has a fixed size cap.
        let mut start = self
            .offset
            .max(length.saturating_sub(MAX_DISPLAY_BYTES as u64));
        if self.utf16 && start % 2 != 0 {
            start += 1;
        }
        let end = if self.utf16 {
            length - length % 2
        } else {
            length
        };
        if start > self.offset {
            self.bytes.clear();
            self.clipped = true;
        }
        file.seek(SeekFrom::Start(start))?;
        let before = self.bytes.len();
        file.take(end.saturating_sub(start))
            .read_to_end(&mut self.bytes)?;
        self.offset = start + (self.bytes.len() - before) as u64;
        if self.bytes.len() > MAX_DISPLAY_BYTES {
            let remove = self.bytes.len() - MAX_DISPLAY_BYTES;
            self.bytes.drain(..remove);
            self.clipped = true;
        }
        let mut decode = Vec::new();
        let bytes = if self.utf16 && !self.bytes.starts_with(&[0xff, 0xfe]) {
            decode.extend_from_slice(&[0xff, 0xfe]);
            decode.extend_from_slice(&self.bytes);
            &decode
        } else {
            &self.bytes
        };
        let mut lines = compact_lines(&console_lines(bytes));
        if self.clipped {
            lines.insert(
                0,
                "Earlier output omitted. The complete log is saved on disk.".into(),
            );
        }
        Ok(Some(lines))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_exit_code_zero_is_success() {
        assert!(matches!(Outcome::from_exit_code(0), Outcome::Success));
        assert!(matches!(Outcome::from_exit_code(1), Outcome::Failed(1)));
    }

    #[test]
    fn run_log_names_parse_only_in_the_format_the_app_writes() {
        let stamp = run_log_stamp("sfc-scannow-20260102-030405.log").unwrap();
        assert_eq!(stamp, jiff::civil::date(2026, 1, 2).at(3, 4, 5, 0));
        assert!(run_log_stamp("dism-restorehealth-20251231-235959.log").is_some());
        for name in [
            "sfc-scannow-20260102-030405.txt",
            "-20260102-030405.log",
            "20260102-030405.log",
            "sfc_scannow-20260102-030405.log",
            "SFC-20260102-030405.log",
            "sfc-20261302-030405.log",
            "sfc-20260102-250405.log",
            "sfc-2026010-2030405.log",
            "sfc-20260102-030405 (kept).log",
            "sfc-2026010é-030405.log",
            "notes.log",
            ".log",
        ] {
            assert!(run_log_stamp(name).is_none(), "{name}");
        }
    }

    #[test]
    fn pruning_keeps_the_newest_run_logs_and_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let ids = ["sfc-scannow", "dism-restorehealth", "reset-tcpip"];
        let mut names = Vec::new();
        for minute in 0..52 {
            // Ids differ, so the names do not sort by time.
            let id = ids[minute % ids.len()];
            names.push(format!("{id}-20260102-03{minute:02}00.log"));
        }
        for name in names
            .iter()
            .chain(&["notes.txt".to_owned(), "kept.log".to_owned()])
        {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }

        prune_run_logs(dir.path(), MAX_RUN_LOGS - 1);

        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected: Vec<String> = names[3..].to_vec();
        expected.extend(["kept.log".to_owned(), "notes.txt".to_owned()]);
        expected.sort();
        assert_eq!(left, expected);
    }

    #[test]
    fn tail_reads_changes_and_handles_truncation() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut tail = LogTail::default();
        file.write_all(b"first\n10%").unwrap();
        assert_eq!(tail.read(file.path()).unwrap(), ["first", "10%"]);
        assert!(tail.read(file.path()).is_none());
        file.write_all(b"\r20%\n").unwrap();
        assert_eq!(tail.read(file.path()).unwrap(), ["first", "20%"]);
        std::fs::write(file.path(), b"new").unwrap();
        assert_eq!(tail.read(file.path()).unwrap(), ["new"]);
    }

    #[test]
    fn tail_bounds_large_logs_and_preserves_utf16() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&[0xff, 0xfe]).unwrap();
        for _ in 0..MAX_DISPLAY_BYTES {
            file.write_all(&[b'a', 0]).unwrap();
        }
        let mut tail = LogTail::default();
        let lines = tail.read(file.path()).unwrap();
        assert!(tail.bytes.len() <= MAX_DISPLAY_BYTES);
        assert!(tail.clipped);
        assert!(lines.last().unwrap().chars().all(|ch| ch == 'a'));
        assert!(tail.read(file.path()).is_none());
        file.write_all(b"b").unwrap();
        tail.read(file.path());
        file.write_all(&[0]).unwrap();
        assert!(
            tail.read(file.path())
                .unwrap()
                .last()
                .unwrap()
                .ends_with('b')
        );
    }
}
