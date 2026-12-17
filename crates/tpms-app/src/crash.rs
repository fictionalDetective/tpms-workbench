// SPDX-License-Identifier: Apache-2.0

//! Crash reporting (P0-18): an out-of-process minidump monitor and the panic hook.
//!
//! Writing a dump from inside a sick process is unreliable, so the work happens in a tiny
//! monitor process: at startup the app launches a copy of itself with
//! `--crash-monitor <socket> <dumps-dir>`, which listens on a per-session local socket
//! (`%LOCALAPPDATA%\TPMSWorkbench\run\crash-<pid>.sock`). The app's panic hook logs the
//! panic location, message and backtrace, asks the monitor for a minidump over that socket
//! and waits for the acknowledgement, then runs the default hook. The monitor writes
//! `%LOCALAPPDATA%\TPMSWorkbench\crashes\tpms-workbench-<UTC>-<pid>.dmp`. Dumps stay on
//! disk: nothing is uploaded and there is no telemetry of any kind.
//!
//! The monitor uses `minidumper`'s server and the app uses its client, both from the same
//! crate the guide names. `crash-handler` (the companion in-process exception handler) is
//! deliberately not used: installing it needs `unsafe` (`CrashEvent` is an unsafe trait and
//! `make_crash_event` is an unsafe function), which the workspace forbids in every crate,
//! and a Rust `panic!` does not raise a Windows structured exception for it to catch
//! anyway. A native access violation is therefore not dumped in Phase 0; the panic hook
//! covers the forced-panic acceptance check and every ordinary Rust panic.
//!
//! The panic hook is installed even when the monitor could not start: the log entry is the
//! part that must never be lost.

use std::any::Any;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use crash_context::CrashContext;
use minidumper::{Client, LoopAction, MinidumpBinary, Server, ServerHandler, SocketName};

/// Hidden flag that starts this executable in monitor mode.
pub const MONITOR_FLAG: &str = "--crash-monitor";
/// Hidden flag that forces a panic once logging and the crash reporter are up.
pub const PANIC_TEST_FLAG: &str = "--panic-test";
/// Prefix of crash dump file names: `tpms-workbench-<UTC>-<pid>.dmp`.
pub const DUMP_FILE_PREFIX: &str = "tpms-workbench";
/// How long the app waits for the monitor to accept its socket connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Pause between connection attempts while the monitor starts.
const CONNECT_RETRY: Duration = Duration::from_millis(10);
/// `CREATE_NO_WINDOW`: the monitor never gets a console window of its own.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The arguments of the hidden monitor mode: `--crash-monitor <socket> <dumps-dir>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Local socket the monitor listens on (a Unix-domain socket, `AF_UNIX` on Windows).
    pub socket: PathBuf,
    /// Directory the `.dmp` file is written to.
    pub dumps_dir: PathBuf,
}

/// Recognise the hidden monitor invocation in the command line (without the program name).
pub fn monitor_from_args(args: &[String]) -> Option<Monitor> {
    let index = args.iter().position(|arg| arg == MONITOR_FLAG)?;
    let socket = args.get(index + 1)?;
    let dumps_dir = args.get(index + 2)?;
    Some(Monitor {
        socket: PathBuf::from(socket),
        dumps_dir: PathBuf::from(dumps_dir),
    })
}

/// Run the monitor until the app disconnects or a dump has been written. Returns the
/// process exit code: 0 on a clean exit, non-zero for setup failures.
pub fn run_monitor(spec: &Monitor) -> i32 {
    if let Some(parent) = spec.socket.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return 2;
    }
    if fs::create_dir_all(&spec.dumps_dir).is_err() {
        return 2;
    }
    let Ok(mut server) = Server::with_name(SocketName::from(spec.socket.as_path())) else {
        return 3;
    };
    let shutdown = AtomicBool::new(false);
    let handler = Box::new(MonitorHandler {
        dumps_dir: spec.dumps_dir.clone(),
    });
    match server.run(handler, &shutdown, None) {
        Ok(()) => 0,
        Err(_) => 4,
    }
}

/// Minimal monitor state: where to create dump files. Everything else uses the defaults.
struct MonitorHandler {
    dumps_dir: PathBuf,
}

impl ServerHandler for MonitorHandler {
    fn create_minidump_file(&self) -> io::Result<(File, PathBuf)> {
        fs::create_dir_all(&self.dumps_dir)?;
        let name = dump_file_name(epoch_secs_now(), std::process::id());
        let path = self.dumps_dir.join(name);
        let file = File::create(&path)?;
        Ok((file, path))
    }

    fn on_minidump_created(
        &self,
        _result: Result<MinidumpBinary, minidumper::Error>,
    ) -> LoopAction {
        // One monitored app is one dump at most; stop after the attempt either way.
        LoopAction::Exit
    }

    fn on_message(&self, _kind: u32, _buffer: Vec<u8>) {}

    fn on_client_disconnected(&self, num_clients: usize) -> LoopAction {
        // The app exited without crashing (or was killed): nothing left to monitor.
        if num_clients == 0 {
            LoopAction::Exit
        } else {
            LoopAction::Continue
        }
    }
}

/// Owns the crash monitor for the lifetime of the app and keeps the panic hook installed.
pub struct Reporter {
    _guard: Option<Guard>,
    attached: bool,
}

impl Reporter {
    /// Install the panic hook and, when the data directories are available, start the
    /// monitor process and connect to it. Never fails: a missing monitor only means no
    /// `.dmp` on panic; the log entry is still written.
    pub fn start(crash_dir: Option<&Path>, run_dir: Option<&Path>) -> Self {
        let connected = match (crash_dir, run_dir) {
            (Some(crash_dir), Some(run_dir)) => match start_monitor(crash_dir, run_dir) {
                Ok((client, guard)) => Some((Arc::new(client), guard)),
                Err(err) => {
                    tracing::warn!(target: "crash", "crash monitor unavailable: {err}");
                    None
                }
            },
            _ => None,
        };
        let (client, guard) = match connected {
            Some((client, guard)) => (Some(client), Some(guard)),
            None => (None, None),
        };
        let attached = client.is_some();
        install_panic_hook(client);
        Self {
            _guard: guard,
            attached,
        }
    }

    /// Whether the out-of-process monitor is connected and will write a `.dmp` on panic.
    pub fn attached(&self) -> bool {
        self.attached
    }
}

/// Owns the monitor child process; dropping it stops the monitor and removes its socket.
struct Guard {
    child: Child,
    socket: PathBuf,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.socket);
    }
}

/// Launch the monitor copy of this executable and connect to its socket.
fn start_monitor(crash_dir: &Path, run_dir: &Path) -> io::Result<(Client, Guard)> {
    fs::create_dir_all(run_dir)?;
    fs::create_dir_all(crash_dir)?;
    let socket = crash_socket_path(run_dir, std::process::id());
    let _ = fs::remove_file(&socket);

    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command
        .arg(MONITOR_FLAG)
        .arg(&socket)
        .arg(crash_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // The monitor is a background helper: never give it a console window.
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;

    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match Client::with_name(SocketName::from(socket.as_path())) {
            Ok(client) => return Ok((client, Guard { child, socket })),
            Err(err) => {
                // A monitor that already exited will never accept; do not wait out the timeout.
                if let Ok(Some(status)) = child.try_wait() {
                    let _ = fs::remove_file(&socket);
                    return Err(io::Error::other(format!(
                        "crash monitor exited before connecting ({status})"
                    )));
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&socket);
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("crash monitor did not accept a connection: {err}"),
                    ));
                }
                std::thread::sleep(CONNECT_RETRY);
            }
        }
    }
}

/// Per-session socket path in the run directory, unique by process id.
fn crash_socket_path(run_dir: &Path, pid: u32) -> PathBuf {
    run_dir.join(format!("crash-{pid}.sock"))
}

/// `tpms-workbench-YYYYMMDDTHHMMSSZ-<pid>.dmp` (UTC, so names sort by time).
fn dump_file_name(epoch_secs: u64, pid: u32) -> String {
    let stamp = crate::diagnostics::format_utc(epoch_secs).replace(':', "");
    format!("{DUMP_FILE_PREFIX}-{stamp}-{pid}.dmp")
}

/// Current Unix time in whole seconds; 0 if the clock is before the epoch.
fn epoch_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Replace the panic hook: log the location, message and backtrace, request the minidump
/// from the monitor (when attached), then run the previous hook so stderr keeps its
/// familiar panic output in debug builds.
fn install_panic_hook(client: Option<Arc<Client>>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("<unnamed>");
        let location = info
            .location()
            .map_or_else(|| "unknown location".to_owned(), ToString::to_string);
        let message = panic_message(info.payload());
        let backtrace = std::backtrace::Backtrace::force_capture();
        tracing::error!(
            target: "panic",
            "panic in thread '{thread}' at {location}: {message}\n{backtrace}"
        );
        let outcome = request_minidump(client.as_deref());
        tracing::error!(target: "panic", "crash reporter: {outcome}");
        previous(info);
    }));
}

/// The human-readable part of a panic payload, for the log.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

/// Ask the monitor for a minidump. With no exception pointers the dump is a snapshot of
/// this process at the panic and carries no exception stream; the panic details are in the
/// log. The call blocks until the monitor acknowledges that the dump is written.
#[cfg(windows)]
fn request_minidump(client: Option<&Client>) -> String {
    let Some(client) = client else {
        return "no crash monitor attached".to_owned();
    };
    let context = CrashContext {
        exception_pointers: std::ptr::null(),
        exception_code: 0,
        process_id: std::process::id(),
        thread_id: 0,
    };
    match client.request_dump(&context) {
        Ok(()) => "minidump written by the monitor".to_owned(),
        Err(err) => format!("minidump request failed: {err}"),
    }
}

/// Panic output on platforms other than Windows: the log entry is still written.
#[cfg(not(windows))]
fn request_minidump(client: Option<&Client>) -> String {
    if client.is_some() {
        "minidump request is only implemented on Windows".to_owned()
    } else {
        "no crash monitor attached".to_owned()
    }
}

/// Force a panic for the `--panic-test` live check of the log entry and the `.dmp`.
#[cold]
pub fn force_panic() {
    panic!("forced panic: {PANIC_TEST_FLAG}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn the_monitor_invocation_needs_the_flag_and_both_paths() {
        assert_eq!(monitor_from_args(&args(&[])), None);
        assert_eq!(monitor_from_args(&args(&["--cpu-only"])), None);
        assert_eq!(monitor_from_args(&args(&[MONITOR_FLAG])), None);
        assert_eq!(monitor_from_args(&args(&[MONITOR_FLAG, "sock"])), None);
        let parsed = monitor_from_args(&args(&["--other", MONITOR_FLAG, "sock", "dumps"]))
            .expect("monitor spec");
        assert_eq!(parsed.socket, PathBuf::from("sock"));
        assert_eq!(parsed.dumps_dir, PathBuf::from("dumps"));
    }

    #[test]
    fn dump_file_names_carry_the_utc_time_and_monitor_pid() {
        assert_eq!(
            dump_file_name(1_797_469_323, 4242),
            "tpms-workbench-2026-12-17T010203Z-4242.dmp"
        );
        assert_eq!(
            dump_file_name(0, 1),
            "tpms-workbench-1970-01-01T000000Z-1.dmp"
        );
    }

    #[test]
    fn the_monitor_socket_is_unique_per_process() {
        let base = Path::new("C:\\data\\run");
        assert_eq!(
            crash_socket_path(base, 4242),
            PathBuf::from("C:\\data\\run\\crash-4242.sock")
        );
        assert_ne!(crash_socket_path(base, 1), crash_socket_path(base, 2));
    }

    #[test]
    fn panic_payloads_turn_into_log_text() {
        let borrowed: &str = "plain";
        assert_eq!(panic_message(&borrowed), "plain");
        assert_eq!(panic_message(&String::from("owned")), "owned");
        assert_eq!(panic_message(&42_u32), "non-string panic payload");
    }
}
