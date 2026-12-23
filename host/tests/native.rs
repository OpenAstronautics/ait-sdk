#![cfg(windows)]

use std::{
    env, fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    str,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use ait_sdk_host::{
    ControlChannel, DirectoryGrant, GrantError, ReadGrant, Sidecar, SidecarError, SidecarLaunch,
    SidecarStdout,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
};

const READY: Duration = Duration::from_secs(5);
const MESSAGE: Duration = Duration::from_secs(2);
const SHORT: Duration = Duration::from_millis(500);
const LEASE: Duration = Duration::from_secs(3);
const AITC_HELLO: &[u8] =
    br#"{"protocol":1,"version":"0.3.0-rc.1","editor":"synthetic-editor","observer":"synthetic-observer"}"#;

fn observed(pid: u32) -> OwnedHandle {
    let ptr = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(
        !ptr.is_null(),
        "cannot observe launched PID {pid}: {}",
        io::Error::last_os_error()
    );
    unsafe { OwnedHandle::from_raw_handle(ptr.cast()) }
}

fn stopped(process: &OwnedHandle) {
    let result = unsafe { WaitForSingleObject(process.as_raw_handle().cast(), 5000) };
    assert_eq!(result, WAIT_OBJECT_0, "owned process did not exit");
}

fn fixture(mode: &str) -> SidecarLaunch {
    let binary =
        env::var_os("AIT_SDK_TEST_PYTHON").expect("set an exact synthetic Python runtime path");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures");
    let mut launch = SidecarLaunch::new(PathBuf::from(binary), source.clone());
    launch.args = vec![
        "-I".into(),
        "-B".into(),
        source.join("sidecar.py").into_os_string(),
        mode.into(),
    ];
    if let Some(root) = env::var_os("SystemRoot") {
        launch.environment.push(("SystemRoot".into(), root));
    }
    launch
}

fn verify_aitc(wire: &mut ControlChannel<'_>) -> Result<u32, SidecarError> {
    wire.send_frame(AITC_HELLO)?;
    let ready = wire.read_frame()?;
    let expected = format!(
        "{{\"protocol\":1,\"version\":\"0.3.0-rc.1\",\"edition\":\"engineering\",\"pid\":{},\"port\":18123,\"project_id\":null,\"source\":\"synthetic\"}}",
        wire.pid()
    );
    if ready != expected.as_bytes() {
        return Err(SidecarError::RejectedHandshake);
    }
    Ok(wire.pid())
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn aitc_ready_and_graceful_exit() {
    let cancel = AtomicBool::new(false);
    let (child, pid) =
        Sidecar::launch_ready(&fixture("aitc"), READY, &cancel, verify_aitc).unwrap();
    let process = observed(pid);
    let report = child.stop(MESSAGE).unwrap();
    assert_eq!(report.root_status.code(), Some(0));
    assert!(!report.forced);
    stopped(&process);
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn sc_multi_exchange_and_lifetime() {
    let cancel = AtomicBool::new(false);
    let (mut child, ()) = Sidecar::launch_ready(&fixture("sc"), READY, &cancel, |wire| {
        wire.send_frame(br#"{"op":"start","version":"0.13.0-rc.7","protocol":1,"directory":null}"#)?;
        assert_eq!(wire.read_frame()?, br#"{"legacy":true}"#);
        wire.send_frame(br#"{"op":"legacy","accept":false}"#)?;
        let ready = format!(
            "{{\"version\":\"0.13.0-rc.7\",\"protocol\":1,\"port\":18124,\"key\":\"{}\",\"workspace\":\"{}\"}}",
            "a".repeat(43),
            "b".repeat(64),
        );
        assert_eq!(wire.read_frame()?, ready.as_bytes());
        Ok(())
    }).unwrap();
    let process = observed(child.pid());
    let mut wire = child.control(MESSAGE, &cancel).unwrap();
    wire.send_frame(br#"{"op":"ping"}"#).unwrap();
    assert_eq!(wire.read_frame().unwrap(), br#"{"ok":true}"#);
    let report = child.stop(MESSAGE).unwrap();
    assert_eq!(report.root_status.code(), Some(0));
    assert!(!report.forced);
    stopped(&process);
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn receives_final_frame_after_normal_process_exit() {
    let cancel = AtomicBool::new(false);
    let (mut child, process) = Sidecar::launch_ready(&fixture("sc"), READY, &cancel, |wire| {
        wire.send_frame(
            br#"{"op":"start","version":"0.13.0-rc.7","protocol":1,"directory":null}"#,
        )?;
        assert_eq!(wire.read_frame()?, br#"{"legacy":true}"#);
        wire.send_frame(br#"{"op":"legacy","accept":false}"#)?;
        assert!(wire
            .read_frame()?
            .starts_with(br#"{"version":"0.13.0-rc.7","#));
        Ok(observed(wire.pid()))
    })
    .unwrap();

    child
        .control(MESSAGE, &cancel)
        .unwrap()
        .send_frame(br#"{"op":"finish"}"#)
        .unwrap();
    stopped(&process);
    assert!(!child.is_running().unwrap());
    let final_frame = child
        .control(MESSAGE, &cancel)
        .unwrap()
        .read_frame()
        .unwrap();
    assert_eq!(final_frame, br#"{"stored":true}"#);
    let report = child.stop(MESSAGE).unwrap();
    assert_eq!(report.root_status.code(), Some(0));
    assert!(!report.forced);
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn kill_job_removes_descendant_after_root_graceful_exit() {
    let cancel = AtomicBool::new(false);
    let (child, (parent_process, descendant_process)) =
        Sidecar::launch_ready(&fixture("descendant"), READY, &cancel, |wire| {
            wire.send_frame(AITC_HELLO)?;
            let reply = wire.read_frame()?;
            let text = str::from_utf8(&reply).unwrap();
            let root = format!("{{\"root_pid\":{},\"child_pid\":", wire.pid());
            let pid = text
                .strip_prefix(&root)
                .unwrap()
                .strip_suffix('}')
                .unwrap()
                .parse()
                .unwrap();
            Ok((observed(wire.pid()), observed(pid)))
        })
        .unwrap();
    let report = child.stop(SHORT).unwrap();
    assert_eq!(report.root_status.code(), Some(0));
    assert!(report.forced);
    stopped(&parent_process);
    stopped(&descendant_process);
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn wrong_version_deadline_crash_and_oversized_output_close_owned_children() {
    let cancel = AtomicBool::new(false);
    for (mode, timeout) in [
        ("aitc-wrong", READY),
        ("silent", SHORT),
        ("crash", READY),
        ("oversized", READY),
    ] {
        let mut process = None;
        let outcome = Sidecar::launch_ready(&fixture(mode), timeout, &cancel, |wire| {
            process = Some(observed(wire.pid()));
            if mode == "aitc-wrong" {
                return verify_aitc(wire).map(|_| ());
            }
            if mode == "crash" {
                wire.send_frame(b"exit")?;
            }
            wire.read_frame().map(|_| ())
        });
        match (mode, outcome) {
            ("aitc-wrong", Err(SidecarError::RejectedHandshake))
            | ("silent", Err(SidecarError::TimedOut))
            | ("crash", Err(SidecarError::Exited))
            | ("oversized", Err(SidecarError::InvalidFrame)) => {}
            (mode, Err(err)) => panic!("wrong error for {mode}: {err:?}"),
            (mode, Ok(_)) => panic!("unexpected ready value for {mode}"),
        }
        stopped(&process.expect("owned process handle"));
    }
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn cancelled_exchange_terminates_child_and_pre_cancel_never_calls_handshake() {
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        Sidecar::launch_ready(&fixture("silent"), READY, &cancel, |_| {
            panic!("must not call a pre-cancelled handshake");
            #[allow(unreachable_code)]
            Ok(())
        }),
        Err(SidecarError::Cancelled)
    ));

    cancel.store(false, Ordering::Relaxed);
    let mut process = None;
    let outcome = Sidecar::launch_ready(&fixture("silent"), READY, &cancel, |wire| {
        process = Some(observed(wire.pid()));
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(80));
                cancel.store(true, Ordering::Relaxed);
            });
            wire.read_frame().map(|_| ())
        })
    });
    assert!(matches!(outcome, Err(SidecarError::Cancelled)));
    stopped(&process.expect("owned process handle"));
}

#[test]
#[ignore = "requires scoped Windows native execution and AIT_SDK_TEST_PYTHON"]
fn rejected_or_dropped_ready_guard_terminates_both_owned_processes() {
    let cancel = AtomicBool::new(false);
    for accept in [false, true] {
        let mut observed_processes = None;
        let result = Sidecar::launch_ready(&fixture("descendant"), READY, &cancel, |wire| {
            wire.send_frame(AITC_HELLO)?;
            let response = wire.read_frame()?;
            let text = str::from_utf8(&response).unwrap();
            let root = format!("{{\"root_pid\":{},\"child_pid\":", wire.pid());
            let pid = text
                .strip_prefix(&root)
                .unwrap()
                .strip_suffix('}')
                .unwrap()
                .parse()
                .unwrap();
            observed_processes = Some((observed(wire.pid()), observed(pid)));
            if accept {
                Ok(())
            } else {
                Err(SidecarError::RejectedHandshake)
            }
        });
        if accept {
            drop(result.unwrap());
        } else {
            assert!(matches!(result, Err(SidecarError::RejectedHandshake)));
        }
        let (root, descendant) = observed_processes.expect("both processes were created");
        stopped(&root);
        stopped(&descendant);
    }
}

fn state() -> PathBuf {
    PathBuf::from(env::var_os("AIT_SDK_TEST_ROOT").expect("supply an isolated writable root"))
}

#[test]
#[ignore = "requires task-local path fixtures in AIT_SDK_TEST_ROOT"]
fn file_grants_enforce_handle_subject_size_time_and_path_policy() {
    let root = state();
    let sample = root.join("sample.txt");
    let renamed = root.join("renamed.txt");
    fs::write(&sample, b"synthetic grant").unwrap();

    assert!(matches!(
        ReadGrant::from_native_picker(&sample, "editor", LEASE, 4),
        Err(GrantError::TooLarge)
    ));
    let grant = ReadGrant::from_native_picker(&sample, "editor", LEASE, 4096).unwrap();
    assert!(
        fs::rename(&sample, &renamed).is_err(),
        "a pinned file must not be renameable"
    );
    assert!(
        fs::write(&sample, b"replace").is_err(),
        "a pinned file must not be writable"
    );
    assert_eq!(grant.read_for("editor").unwrap(), b"synthetic grant");
    let wrong = ReadGrant::from_native_picker(&sample, "editor", LEASE, 4096).unwrap();
    assert!(matches!(
        wrong.read_for("observer"),
        Err(GrantError::WrongSubject)
    ));
    let expired =
        ReadGrant::from_native_picker(&sample, "editor", Duration::from_millis(120), 4096).unwrap();
    thread::sleep(Duration::from_millis(150));
    assert!(matches!(
        expired.read_for("editor"),
        Err(GrantError::Expired)
    ));
    fs::rename(&sample, &renamed).unwrap();

    let verbatim_root = root.canonicalize().unwrap();
    let ambiguous = PathBuf::from(format!("{}/folder/inside.txt", verbatim_root.display()));
    assert!(ReadGrant::from_native_picker(&ambiguous, "editor", LEASE, 4096).is_err());

    let outside = root.join("junction").join("inside.txt");
    assert!(
        outside.is_file(),
        "fixture must traverse an actual junction"
    );
    for bad in [
        PathBuf::from("sample.txt"),
        root.join("folder").join("..").join("renamed.txt"),
        root.join("NUL.txt"),
        root.join("renamed.txt:other"),
        root.join("folder"),
        outside,
        PathBuf::from(r"\\server\share\sample.txt"),
        PathBuf::from(r"\\?\UNC\server\share\sample.txt"),
        PathBuf::from(r"\\.\NUL"),
    ] {
        assert!(
            ReadGrant::from_native_picker(&bad, "editor", LEASE, 4096).is_err(),
            "unsafe file candidate was accepted: {}",
            bad.display(),
        );
    }
}

#[test]
#[ignore = "requires Windows synthetic Python and AIT_SDK_TEST_PYTHON"]
fn readiness_then_drain_allows_logs_and_graceful_control() {
    let mut launch = fixture("aitc-drain");
    launch.stdout_mode = SidecarStdout::ReadinessThenDrain;
    let cancel = AtomicBool::new(false);
    let (mut child, pid) = Sidecar::launch_ready(&launch, READY, &cancel, verify_aitc).unwrap();
    assert!(child.is_running().unwrap());
    let process = observed(pid);
    child
        .control(MESSAGE, &cancel)
        .unwrap()
        .send_frame(b"quit")
        .unwrap();
    let report = child.stop(MESSAGE).unwrap();
    assert!(!report.forced);
    assert_eq!(report.root_status.code(), Some(0));
    stopped(&process);
}

#[test]
#[ignore = "requires a task-local directory in AIT_SDK_TEST_ROOT"]
fn selected_directory_holds_ancestry_and_read_grants_reject_link_aliases() {
    let root = state();
    let ancestor = root.join("selected-root");
    let selection = ancestor.join("selected-folder");
    let renamed = root.join("moved-selected-root");
    fs::create_dir_all(&selection).unwrap();
    let original = selection.join("synthetic-original.bin");
    let alias = selection.join("synthetic-alias.bin");
    fs::write(&original, b"same image identity").unwrap();
    fs::hard_link(&original, &alias).unwrap();

    let wrong = DirectoryGrant::from_native_picker(&selection, "editor", LEASE).unwrap();
    assert!(matches!(
        wrong.use_for("observer", |_| panic!("unauthorized callback ran")),
        Err::<(), _>(GrantError::WrongSubject)
    ));
    // Native Windows APIs also return the verbatim spelling of a local drive.
    let canonical_selection = selection.canonicalize().unwrap();
    let held = DirectoryGrant::from_native_picker(&canonical_selection, "editor", LEASE).unwrap();
    held.use_for("editor", |path| {
        assert!(
            fs::rename(&ancestor, &renamed).is_err(),
            "ancestor moved while scoped"
        );
        assert_eq!(
            fs::read(path.join("synthetic-original.bin"))?,
            b"same image identity"
        );
        assert!(ReadGrant::from_native_picker(&alias, "editor", LEASE, 128).is_err());
        Ok(())
    })
    .unwrap();
    fs::rename(&ancestor, &renamed).unwrap();
}
