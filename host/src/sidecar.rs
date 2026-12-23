mod job;

use std::{
    error::Error,
    ffi::OsString,
    fmt,
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::System::Threading::{
    QueryFullProcessImageNameW, CREATE_NO_WINDOW, CREATE_SUSPENDED, PROCESS_NAME_NATIVE,
};

use crate::local_path::PinnedPath;
use job::Job;

const POLL: Duration = Duration::from_millis(10);
const MAX_WAIT: Duration = Duration::from_secs(600);
const FORCED_WAIT: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 32 * 1024;

#[derive(Debug)]
pub enum SidecarError {
    InvalidConfiguration,
    Cancelled,
    TimedOut,
    Exited,
    InvalidFrame,
    RejectedHandshake,
    Io(io::Error),
}

impl fmt::Display for SidecarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidConfiguration => "invalid native service configuration",
            Self::Cancelled => "native service operation cancelled",
            Self::TimedOut => "native service deadline expired",
            Self::Exited => "native service exited",
            Self::InvalidFrame => "invalid native service frame",
            Self::RejectedHandshake => "native service handshake was rejected",
            Self::Io(_) => "native service could not complete the operation",
        };
        formatter.write_str(message)
    }
}

impl Error for SidecarError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for SidecarError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Select the amount of stdout used by the product after its handshake.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SidecarStdout {
    /// Every response is a bounded, newline-delimited control frame.
    #[default]
    Framed,
    /// Only readiness uses stdout framing. Drain later bytes without parsing.
    ReadinessThenDrain,
}

/// Construct this only from trusted, verified application inputs. It is
/// native setup, with no frontend-facing executable, environment or argv.
pub struct SidecarLaunch {
    executable: PathBuf,
    working_directory: PathBuf,
    pub args: Vec<OsString>,
    pub environment: Vec<(OsString, OsString)>,
    pub max_frame_bytes: usize,
    pub stdout_mode: SidecarStdout,
}

impl SidecarLaunch {
    pub fn new(executable: PathBuf, working_directory: PathBuf) -> Self {
        Self {
            executable,
            working_directory,
            args: Vec::new(),
            environment: Vec::new(),
            max_frame_bytes: MAX_FRAME,
            stdout_mode: SidecarStdout::Framed,
        }
    }
}

struct WriteFrame {
    bytes: Vec<u8>,
    result: SyncSender<Result<(), SidecarError>>,
}

/// Owns one job and both private control streams. Drop closes the
/// kill-on-close job even if graceful shutdown was not attempted.
pub struct Sidecar {
    job: Job,
    child: Child,
    outgoing: Option<SyncSender<WriteFrame>>,
    incoming: Receiver<Result<Vec<u8>, SidecarError>>,
    max_frame_bytes: usize,
    poisoned: bool,
}

pub struct ControlChannel<'a> {
    sidecar: &'a mut Sidecar,
    deadline: Instant,
    cancel: &'a AtomicBool,
}

#[derive(Debug)]
pub struct StopReport {
    pub root_status: ExitStatus,
    pub forced: bool,
}

fn start_deadline(timeout: Duration) -> Result<Instant, SidecarError> {
    if timeout.is_zero() || timeout > MAX_WAIT {
        return Err(SidecarError::InvalidConfiguration);
    }
    Ok(Instant::now() + timeout)
}

fn remaining(deadline: Instant, cancel: &AtomicBool) -> Result<Duration, SidecarError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(SidecarError::Cancelled);
    }
    match deadline.checked_duration_since(Instant::now()) {
        Some(left) if !left.is_zero() => Ok(left),
        _ => Err(SidecarError::TimedOut),
    }
}

fn ensure_running(child: &mut Child) -> Result<(), SidecarError> {
    match child.try_wait()? {
        None => Ok(()),
        Some(_) => Err(SidecarError::Exited),
    }
}

fn await_reply<T>(
    receiver: &Receiver<Result<T, SidecarError>>,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<T, SidecarError> {
    loop {
        let duration = remaining(deadline, cancel)?.min(POLL);
        match receiver.recv_timeout(duration) {
            Ok(reply) => {
                remaining(deadline, cancel)?;
                return reply;
            }
            // A pipe reader may still hold the child’s final frame after its root has exited.
            // Let pipe EOF or the original bounded deadline decide the result.
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(SidecarError::Exited),
        }
    }
}

fn read_line(reader: &mut BufReader<ChildStdout>, limit: usize) -> Result<Vec<u8>, SidecarError> {
    let mut bytes = Vec::with_capacity(1024);
    let count = reader
        .by_ref()
        .take(limit as u64 + 2)
        .read_until(b'\n', &mut bytes)?;
    if count == 0 {
        return Err(SidecarError::Exited);
    }
    if bytes.pop() != Some(b'\n') {
        return Err(SidecarError::InvalidFrame);
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.is_empty() || bytes.len() > limit || bytes.contains(&b'\r') {
        return Err(SidecarError::InvalidFrame);
    }
    Ok(bytes)
}

fn read_frames(
    stdout: ChildStdout,
    sender: SyncSender<Result<Vec<u8>, SidecarError>>,
    limit: usize,
    mode: SidecarStdout,
) {
    let mut reader = BufReader::new(stdout);
    if mode == SidecarStdout::ReadinessThenDrain {
        let line = read_line(&mut reader, limit);
        let can_drain = line.is_ok();
        if sender.send(line).is_ok() && can_drain {
            let _ = io::copy(&mut reader, &mut io::sink());
        }
        return;
    }
    loop {
        let message = read_line(&mut reader, limit);
        let failed = message.is_err();
        if sender.send(message).is_err() || failed {
            break;
        }
    }
}

fn write_frames(mut stdin: ChildStdin, receiver: Receiver<WriteFrame>) {
    for frame in receiver {
        let result = stdin.write_all(&frame.bytes).map_err(SidecarError::from);
        let failed = result.is_err();
        if frame.result.send(result).is_err() || failed {
            break;
        }
    }
}

fn confirm_child_image(child: &Child, approved: &PinnedPath) -> Result<(), SidecarError> {
    let mut image = vec![0u16; 32_768];
    let mut length = image.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            child.as_raw_handle().cast(),
            PROCESS_NAME_NATIVE,
            image.as_mut_ptr(),
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    if length == 0
        || length as usize >= image.len()
        || !approved.matches_native_path(&image[..length as usize])?
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "suspended child image differs from the pinned executable",
        )
        .into());
    }
    Ok(())
}

impl Sidecar {
    /// Authenticate readiness using bounded channel operations. The callback runs
    /// synchronously, so do not perform UI, network, or other blocking operations
    /// inside it. Complete such policy choices before launch or in a later
    /// separately bounded control exchange.
    pub fn launch_ready<T>(
        launch: &SidecarLaunch,
        timeout: Duration,
        cancel: &AtomicBool,
        handshake: impl FnOnce(&mut ControlChannel<'_>) -> Result<T, SidecarError>,
    ) -> Result<(Self, T), SidecarError> {
        if launch.max_frame_bytes == 0
            || launch.max_frame_bytes > MAX_FRAME
            || !launch
                .executable
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        {
            return Err(SidecarError::InvalidConfiguration);
        }
        let deadline = start_deadline(timeout)?;
        remaining(deadline, cancel)?;
        let executable = PinnedPath::open(&launch.executable, false)?;
        let directory = PinnedPath::open(&launch.working_directory, true)?;
        let job = Job::new()?;
        remaining(deadline, cancel)?;

        // Until assignment succeeds, the process is suspended and cannot
        // create a descendant outside the job.
        directory.confirm_directory_route()?;
        let mut child = Command::new(&executable.path)
            .current_dir(directory.stable_volume_path()?)
            .args(&launch.args)
            .env_clear()
            .envs(launch.environment.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;

        if let Err(error) = job.attach(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        // The drop guard is the job handle even when a pipe is missing or
        // the reader/writer thread could not be established.
        let stdin = child
            .stdin
            .take()
            .ok_or(SidecarError::InvalidConfiguration)?;
        let stdout = child
            .stdout
            .take()
            .ok_or(SidecarError::InvalidConfiguration)?;
        let (outgoing, writes) = mpsc::sync_channel(1);
        let (lines, incoming) = mpsc::sync_channel(1);
        let mut sidecar = Self {
            job,
            child,
            outgoing: Some(outgoing),
            incoming,
            max_frame_bytes: launch.max_frame_bytes,
            poisoned: false,
        };
        let limit = launch.max_frame_bytes;
        let mode = launch.stdout_mode;
        thread::Builder::new()
            .name("ait-sidecar-read".into())
            .spawn(move || read_frames(stdout, lines, limit, mode))?;
        thread::Builder::new()
            .name("ait-sidecar-write".into())
            .spawn(move || write_frames(stdin, writes))?;
        remaining(deadline, cancel)?;
        executable.confirm()?;
        confirm_child_image(&sidecar.child, &executable)?;
        directory.confirm_directory_route()?;
        job::resume_child(sidecar.pid())?;
        drop(executable);
        drop(directory);

        let ready = handshake(&mut ControlChannel {
            sidecar: &mut sidecar,
            deadline,
            cancel,
        })?;
        remaining(deadline, cancel)?;
        ensure_running(&mut sidecar.child)?;
        if sidecar.poisoned {
            return Err(SidecarError::RejectedHandshake);
        }
        Ok((sidecar, ready))
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Check whether the same owned root process still runs.
    pub fn is_running(&mut self) -> Result<bool, SidecarError> {
        Ok(self.child.try_wait()?.is_none())
    }

    pub fn control<'a>(
        &'a mut self,
        timeout: Duration,
        cancel: &'a AtomicBool,
    ) -> Result<ControlChannel<'a>, SidecarError> {
        if self.poisoned {
            return Err(SidecarError::Exited);
        }
        let deadline = start_deadline(timeout)?;
        Ok(ControlChannel {
            sidecar: self,
            deadline,
            cancel,
        })
    }

    fn settle(&mut self, wait: Duration) -> Result<Option<ExitStatus>, SidecarError> {
        let deadline = Instant::now() + wait;
        loop {
            if let Some(status) = self.child.try_wait()? {
                if self.job.is_empty()? {
                    return Ok(Some(status));
                }
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(None);
            };
            thread::sleep(left.min(POLL));
        }
    }

    pub fn stop(mut self, grace: Duration) -> Result<StopReport, SidecarError> {
        if grace > MAX_WAIT {
            return Err(SidecarError::InvalidConfiguration);
        }
        self.outgoing.take();
        if let Some(root_status) = self.settle(grace)? {
            return Ok(StopReport {
                root_status,
                forced: self.poisoned,
            });
        }
        self.job.terminate()?;
        let root_status = self.settle(FORCED_WAIT)?.ok_or(SidecarError::TimedOut)?;
        Ok(StopReport {
            root_status,
            forced: true,
        })
    }
}

impl ControlChannel<'_> {
    pub fn pid(&self) -> u32 {
        self.sidecar.pid()
    }

    fn interrupt_on_error<T>(
        &mut self,
        result: Result<T, SidecarError>,
    ) -> Result<T, SidecarError> {
        // A timed out or failed stream exchange cannot be retried against
        // the same queue. Poison the stream before a later reply can cross.
        if result.is_err() {
            self.sidecar.poisoned = true;
            self.sidecar.outgoing.take();
            let _ = self.sidecar.job.terminate();
        }
        result
    }

    pub fn send_frame(&mut self, bytes: &[u8]) -> Result<(), SidecarError> {
        if bytes.is_empty()
            || bytes.len() > self.sidecar.max_frame_bytes
            || bytes.contains(&b'\n')
            || bytes.contains(&b'\r')
        {
            return self.interrupt_on_error(Err(SidecarError::InvalidFrame));
        }
        let result = self.send_valid_frame(bytes);
        self.interrupt_on_error(result)
    }

    fn send_valid_frame(&mut self, bytes: &[u8]) -> Result<(), SidecarError> {
        remaining(self.deadline, self.cancel)?;
        let outgoing = self.sidecar.outgoing.as_ref().ok_or(SidecarError::Exited)?;
        let mut frame = Vec::with_capacity(bytes.len() + 1);
        frame.extend_from_slice(bytes);
        frame.push(b'\n');
        let (sender, receiver) = mpsc::sync_channel(1);
        outgoing
            .try_send(WriteFrame {
                bytes: frame,
                result: sender,
            })
            .map_err(|_| SidecarError::Exited)?;
        await_reply(&receiver, self.deadline, self.cancel)
    }

    pub fn read_frame(&mut self) -> Result<Vec<u8>, SidecarError> {
        let result = await_reply(&self.sidecar.incoming, self.deadline, self.cancel);
        self.interrupt_on_error(result)
    }
}
