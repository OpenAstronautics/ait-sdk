use std::{
    error::Error,
    fmt,
    io::{self, Read},
    path::Path,
    time::{Duration, Instant},
};

use crate::local_path::PinnedPath;

const MAX_LEASE: Duration = Duration::from_secs(600);
const MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug)]
pub enum GrantError {
    InvalidPolicy,
    WrongSubject,
    Expired,
    TooLarge,
    Io(io::Error),
}

impl fmt::Display for GrantError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidPolicy => "invalid selected-file grant policy",
            Self::WrongSubject => "selected-file grant denied for this subject",
            Self::Expired => "selected-file grant expired",
            Self::TooLarge => "selected file exceeds the grant size limit",
            Self::Io(_) => "selected file could not be opened or verified",
        };
        formatter.write_str(message)
    }
}

impl Error for GrantError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for GrantError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A native, single-use read grant for the file selected by the trusted picker.
/// Create it in the native picker callback. Authenticate the subject in the
/// product before issuing or redeeming this grant.
pub struct ReadGrant {
    selected: PinnedPath,
    subject: String,
    limit: usize,
    deadline: Instant,
}

impl ReadGrant {
    pub fn from_native_picker(
        path: &Path,
        subject: &str,
        valid_for: Duration,
        max_bytes: usize,
    ) -> Result<Self, GrantError> {
        let deadline = grant_deadline(subject, valid_for)?;
        if max_bytes == 0 || max_bytes > MAX_BYTES {
            return Err(GrantError::InvalidPolicy);
        }
        let selected = PinnedPath::open(path, false)?;
        selected.require_single_link()?;
        if selected.file.metadata()?.len() > max_bytes as u64 {
            return Err(GrantError::TooLarge);
        }
        Ok(Self {
            selected,
            subject: subject.to_owned(),
            limit: max_bytes,
            deadline,
        })
    }

    pub fn read_for(self, subject: &str) -> Result<Vec<u8>, GrantError> {
        verify_use(&self.selected, &self.subject, subject, self.deadline)?;
        self.selected.require_single_link()?;
        let size = self.selected.file.metadata()?.len();
        if size > self.limit as u64 {
            return Err(GrantError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(size as usize);
        let mut file = &self.selected.file;
        file.by_ref()
            .take(self.limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > self.limit {
            return Err(GrantError::TooLarge);
        }
        if Instant::now() >= self.deadline {
            return Err(GrantError::Expired);
        }
        self.selected.confirm()?;
        self.selected.require_single_link()?;
        Ok(bytes)
    }
}

/// A native, single-use directory selection. The callback borrows the selected
/// path on its pinned local volume while all verified directory handles remain
/// open. Use it synchronously for the selected operation. A product should
/// reauthorize any later operation under its own workspace policy.
pub struct DirectoryGrant {
    selected: PinnedPath,
    subject: String,
    deadline: Instant,
}

impl DirectoryGrant {
    pub fn from_native_picker(
        path: &Path,
        subject: &str,
        valid_for: Duration,
    ) -> Result<Self, GrantError> {
        let deadline = grant_deadline(subject, valid_for)?;
        let selected = PinnedPath::open(path, true)?;
        Ok(Self {
            selected,
            subject: subject.to_owned(),
            deadline,
        })
    }

    pub fn use_for<T>(
        self,
        subject: &str,
        consume: impl FnOnce(&Path) -> Result<T, GrantError>,
    ) -> Result<T, GrantError> {
        verify_use(&self.selected, &self.subject, subject, self.deadline)?;
        let result = consume(&self.selected.stable_volume_path()?)?;
        verify_use(&self.selected, &self.subject, subject, self.deadline)?;
        Ok(result)
    }
}

fn grant_deadline(subject: &str, valid_for: Duration) -> Result<Instant, GrantError> {
    if subject.is_empty() || subject.len() > 128 || valid_for.is_zero() || valid_for > MAX_LEASE {
        return Err(GrantError::InvalidPolicy);
    }
    Ok(Instant::now() + valid_for)
}

fn verify_use(
    selected: &PinnedPath,
    expected: &str,
    current: &str,
    deadline: Instant,
) -> Result<(), GrantError> {
    if expected != current {
        return Err(GrantError::WrongSubject);
    }
    if Instant::now() >= deadline {
        return Err(GrantError::Expired);
    }
    selected.confirm()?;
    Ok(())
}
