#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
mod grant;
#[cfg(windows)]
mod local_path;
#[cfg(windows)]
mod sidecar;

#[cfg(windows)]
pub use grant::{DirectoryGrant, GrantError, ReadGrant};
#[cfg(windows)]
pub use sidecar::{
    ControlChannel, Sidecar, SidecarError, SidecarLaunch, SidecarStdout, StopReport,
};

pub mod webview2;
