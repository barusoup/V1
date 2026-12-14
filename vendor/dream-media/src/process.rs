//! Bounded child processes and live decoder streams.

use crate::error::{Error, Result};
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Diagnostics kept from a decoder. The pipe is always drained; only this
/// much is retained for an error message.
pub(crate) const STDERR_CAP: usize = 16 * 1024;

/// A command that never flashes a console window on Windows.
pub(crate) fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// What a bounded run produced.
pub(crate) struct Run {
    pub status: std::process::ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    /// The child produced more stdout than the cap and was killed. Only the
    /// C sidecar path can set this; the Rust path truncates and keeps
    /// draining instead, so it never overflows.
    pub overflowed: bool,
}

/// Run `cmd` with a deadline, draining both pipes so the child cannot block.
///
/// With the `v1proc` feature the bounded capture goes through the C sidecar
/// (`v1proc_run_capture`) when the call is representable there: program and
/// arguments are UTF-8, no custom environment or working directory is set,
/// and the deadline fits in milliseconds. Anything else falls back to
/// [`run_rust`] for that call. See [`run_v1proc`] for the return-code
/// mapping and the stderr divergence.
#[cfg(all(feature = "v1proc", windows))]
pub(crate) fn run(cmd: Command, deadline: Duration, stdout_cap: usize) -> std::io::Result<Run> {
    match run_v1proc(&cmd, deadline, stdout_cap) {
        Some(result) => result,
        None => run_rust(cmd, deadline, stdout_cap),
    }
}

/// Run `cmd` with a deadline, draining both pipes so the child cannot block.
#[cfg(not(all(feature = "v1proc", windows)))]
pub(crate) fn run(cmd: Command, deadline: Duration, stdout_cap: usize) -> std::io::Result<Run> {
    run_rust(cmd, deadline, stdout_cap)
}

/// The original `std::process` implementation. Always compiled: it is the
/// default path without the feature and the per-call fallback with it.
fn run_rust(mut cmd: Command, deadline: Duration, stdout_cap: usize) -> std::io::Result<Run> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take().map(|pipe| drain(pipe, stdout_cap));
    let stderr = child.stderr.take().map(|pipe| drain(pipe, STDERR_CAP));
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    Ok(Run {
        status,
        stdout: join(stdout),
        stderr: join(stderr),
        timed_out,
        overflowed: false,
    })
}

/// Bounded capture through the C sidecar (`native/csidecar/v1proc.c`).
///
/// Returns `None` when this call cannot be represented there, so the caller
/// falls back to [`run_rust`]: a non-UTF-8 program or argument (Windows
/// paths may be non-UTF-8; the ffmpeg paths this crate builds are UTF-8 in
/// practice), a custom environment or working directory (the sidecar child
/// inherits the parent environment and directory unchanged), a zero
/// deadline (0 means "wait forever" to the sidecar), or a cap that does not
/// fit in `u32`. No current caller sets env vars or a working directory.
///
/// Return-code mapping: 0 -> the child's real exit status, `timed_out` and
/// `overflowed` false; 1 (spawn failed) -> an `io` error of kind
/// [`std::io::ErrorKind::NotFound`], mirroring a failed `Command::spawn`;
/// 2 (timeout) -> a run with `timed_out` set, which [`failure`] reports
/// exactly as on the Rust path; 3 (stdout exceeded the cap, child killed)
/// -> a run with `overflowed` set and stdout truncated to the cap. -1 and
/// any unexpected code fall back to the Rust path.
///
/// Divergences from [`run_rust`]: the sidecar drains and *discards* stderr,
/// so `Run.stderr` is always empty here and a [`failure`] message loses
/// ffmpeg's first diagnostic line (it falls back to "the decoder reported
/// no reason"); and on overflow the child is killed where the Rust path
/// truncates and lets it finish. Overflow is therefore reported through
/// `overflowed` and `failure`, not as truncation. The capture buffer handed
/// to the sidecar is `cap + 1` bytes so a child producing exactly `cap`
/// bytes still succeeds; stdout is then truncated to `cap` to match the
/// Rust path.
#[cfg(all(feature = "v1proc", windows))]
fn run_v1proc(
    cmd: &Command,
    deadline: Duration,
    stdout_cap: usize,
) -> Option<std::io::Result<Run>> {
    use std::ffi::{c_char, c_int, c_uchar};
    use std::mem::MaybeUninit;
    use std::os::windows::process::ExitStatusExt;

    unsafe extern "C" {
        fn v1proc_run_capture(
            argv: *const *const c_char,
            timeout_ms: u32,
            out: *mut c_uchar,
            out_cap: u32,
            out_len: *mut u32,
            exit_code: *mut i32,
        ) -> c_int;
    }

    if cmd.get_current_dir().is_some() {
        return None;
    }
    if cmd.get_envs().any(|(_, value)| value.is_some()) {
        return None;
    }
    let timeout_ms = u32::try_from(deadline.as_millis()).ok()?.max(1);
    if deadline.as_millis() == 0 {
        return None;
    }
    let alloc = u32::try_from(stdout_cap.checked_add(1)?).ok()?;

    let mut owned: Vec<std::ffi::CString> = Vec::new();
    let program = cmd.get_program().to_str()?;
    owned.push(std::ffi::CString::new(program).ok()?);
    for arg in cmd.get_args() {
        owned.push(std::ffi::CString::new(arg.to_str()?).ok()?);
    }
    let mut argv: Vec<*const c_char> = owned.iter().map(|s| s.as_ptr()).collect();
    argv.push(std::ptr::null());

    // Uninitialized capture buffer: the sidecar writes only the bytes it
    // reports in `out_len`, and only those are read back below.
    let mut storage: Vec<MaybeUninit<u8>> = Vec::with_capacity(alloc as usize);
    let out_ptr = storage.spare_capacity_mut().as_mut_ptr() as *mut c_uchar;
    let mut out_len: u32 = 0;
    let mut exit_code: i32 = -1;
    let code = unsafe {
        v1proc_run_capture(
            argv.as_ptr(),
            timeout_ms,
            out_ptr,
            alloc,
            &mut out_len,
            &mut exit_code,
        )
    };

    let kept = (out_len as usize).min(alloc as usize).min(stdout_cap);
    // SAFETY: same layout as Vec<u8>; the first `kept` bytes were written by
    // the sidecar. Dropping spare capacity is Vec's normal behavior.
    let mut stdout = unsafe {
        let mut spare = Vec::from_raw_parts(
            storage.as_mut_ptr() as *mut u8,
            kept,
            storage.capacity(),
        );
        std::mem::forget(std::mem::take(&mut storage));
        spare.truncate(kept);
        spare
    };
    stdout.truncate(stdout_cap);

    let synthetic = |code: u32| std::process::ExitStatus::from_raw(code);
    Some(match code {
        0 => Ok(Run {
            status: synthetic(exit_code.max(0) as u32),
            stdout,
            stderr: Vec::new(),
            timed_out: false,
            overflowed: false,
        }),
        1 => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("failed to spawn {program}"),
        )),
        2 => Ok(Run {
            status: synthetic(1),
            stdout,
            stderr: Vec::new(),
            timed_out: true,
            overflowed: false,
        }),
        3 => Ok(Run {
            status: synthetic(1),
            stdout,
            stderr: Vec::new(),
            timed_out: false,
            overflowed: true,
        }),
        _ => return None,
    })
}

fn join(handle: Option<std::thread::JoinHandle<Vec<u8>>>) -> Vec<u8> {
    handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default()
}

fn drain(mut pipe: impl Read + Send + 'static, cap: usize) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        // A first guess at the payload size: a decoded still is megabytes, and
        // growing from zero costs half a dozen copies to get there.
        let mut kept = Vec::with_capacity(cap.min(1024 * 1024));
        let mut buffer = [0u8; 16 * 1024];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    let room = cap.saturating_sub(kept.len());
                    kept.extend_from_slice(&buffer[..read.min(room)]);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        kept
    })
}

/// First non-empty stderr line, shortened for display.
pub(crate) fn stderr_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("the decoder reported no reason")
        .chars()
        .take(300)
        .collect()
}

/// Turn a failed process into the error the caller sees.
pub(crate) fn failure(what: &str, source: &Path, run: &Run) -> Error {
    if run.timed_out {
        return Error::msg(format!("{what} timed out for {}", source.display()));
    }
    if run.overflowed {
        return Error::msg(format!(
            "{what} exceeded the output limit for {}",
            source.display()
        ));
    }
    Error::msg(format!(
        "{what} failed for {}: {}",
        source.display(),
        stderr_line(&run.stderr)
    ))
}

/// A long-lived decoder process with a live stdout. Dropping it kills and
/// reaps the child, so a seek or a closed player never leaves a decoder
/// running behind it.
///
/// This stays on the Rust path even under the `v1proc` feature:
/// `v1proc_run_capture` is a blocking bounded capture with no live stdout
/// pipe to hand to a reader thread, and it discards stderr, which
/// `stream_failure` surfaces as the decoder's failure reason.
pub(crate) struct Stream {
    child: Child,
    stdout: Option<ChildStdout>,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl Stream {
    pub(crate) fn spawn(mut cmd: Command) -> Result<Self> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take();
        let stderr = Arc::new(Mutex::new(Vec::new()));
        if let Some(pipe) = child.stderr.take() {
            let sink = Arc::clone(&stderr);
            std::thread::spawn(move || {
                let mut pipe = pipe;
                let mut buffer = [0u8; 4096];
                loop {
                    match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => {
                            let mut kept = sink.lock().unwrap_or_else(|poison| poison.into_inner());
                            let room = STDERR_CAP.saturating_sub(kept.len());
                            kept.extend_from_slice(&buffer[..read.min(room)]);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            });
        }
        Ok(Self {
            child,
            stdout,
            stderr,
        })
    }

    /// The decoder's output pipe. Taken rather than borrowed so a reader
    /// thread can own it.
    pub(crate) fn stdout(&mut self) -> Option<ChildStdout> {
        self.stdout.take()
    }

    pub(crate) fn stderr_text(&self) -> String {
        let kept = self
            .stderr
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        String::from_utf8_lossy(&kept).trim().to_string()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn cmd_line(parts: &[&str]) -> Command {
        let mut cmd = command(Path::new(&parts[0]));
        cmd.args(&parts[1..]);
        cmd
    }

    #[test]
    fn captures_stdout_and_a_zero_exit() {
        let run = run(
            cmd_line(&["cmd", "/C", "echo", "hello-v1proc"]),
            Duration::from_secs(10),
            1024,
        )
        .expect("echo runs");
        assert!(run.status.success(), "exit: {:?}", run.status);
        assert!(!run.timed_out);
        assert!(!run.overflowed);
        let text = String::from_utf8_lossy(&run.stdout);
        assert!(text.contains("hello-v1proc"), "stdout: {text:?}");
    }

    #[test]
    fn a_nonzero_exit_is_reported() {
        let run = run(
            cmd_line(&["cmd", "/C", "exit", "7"]),
            Duration::from_secs(10),
            1024,
        )
        .expect("cmd runs");
        assert!(!run.status.success());
        assert_eq!(run.status.code(), Some(7));
    }

    #[test]
    fn a_missing_program_is_a_spawn_error() {
        let result = run(
            cmd_line(&["v1-no-such-program-xyz"]),
            Duration::from_secs(10),
            1024,
        );
        assert!(result.is_err(), "missing program must not run");
    }

    #[test]
    fn the_deadline_kills_a_long_child() {
        let run = run(
            cmd_line(&["cmd", "/C", "ping", "-n", "30", "127.0.0.1"]),
            Duration::from_millis(300),
            1024,
        )
        .expect("ping starts");
        assert!(run.timed_out, "status: {:?}", run.status);
    }
}
