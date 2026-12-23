use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io, iter,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

use windows_sys::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, VOLUME_NAME_GUID, VOLUME_NAME_NT,
};

// The Windows API reports a local, fixed drive as type 3.
const FIXED_DRIVE: u32 = 3;

pub(crate) struct PinnedPath {
    // Keep each directory handle alive until the leaf is no longer needed.
    directories: Vec<(PathBuf, File)>,
    pub(crate) path: PathBuf,
    pub(crate) file: File,
    is_directory: bool,
}

fn forbidden() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "path is outside the local regular-file policy",
    )
}

fn reserved_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    if let Some(suffix) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    {
        return matches!(
            suffix,
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        );
    }
    false
}

fn final_path(file: &File, volume: u32) -> io::Result<Vec<u16>> {
    let mut buffer = vec![0u16; 32_768];
    let result = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle().cast(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            volume,
        )
    } as usize;
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    if result >= buffer.len() {
        return Err(forbidden());
    }
    buffer.truncate(result);
    Ok(buffer)
}

fn same_windows_path(actual: &[u16], expected: &[u16]) -> bool {
    actual.len() == expected.len()
        && unsafe {
            CompareStringOrdinal(
                actual.as_ptr(),
                actual.len() as i32,
                expected.as_ptr(),
                expected.len() as i32,
                1,
            )
        } == CSTR_EQUAL
}

fn inspect_handle(file: &File, expected: &Path, directory: bool) -> io::Result<()> {
    let metadata = file.metadata()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (directory && !metadata.is_dir())
        || (!directory && !metadata.is_file())
    {
        return Err(forbidden());
    }

    // A DOS-format final path has the verbatim prefix followed by the drive route.
    let actual = final_path(file, 0)?;
    let actual = actual
        .strip_prefix(&[92, 92, 63, 92])
        .ok_or_else(forbidden)?;
    let expected: Vec<u16> = expected.as_os_str().encode_wide().collect();
    if !same_windows_path(actual, &expected) {
        return Err(forbidden());
    }
    Ok(())
}

fn pin_handle(path: &Path, directory: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if directory {
        options
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    } else {
        // Keep both the existing contents and the name reserved during the grant.
        options.share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path)?;
    inspect_handle(&file, path, directory)?;
    Ok(file)
}

impl PinnedPath {
    pub(crate) fn open(path: &Path, directory: bool) -> io::Result<Self> {
        let mut components = path.components();
        let drive = match components.next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
                _ => return Err(forbidden()),
            },
            _ => return Err(forbidden()),
        };
        if components.next() != Some(Component::RootDir) {
            return Err(forbidden());
        }

        let root = PathBuf::from(format!("{}:\\", char::from(drive)));
        let wide: Vec<u16> = root
            .as_os_str()
            .encode_wide()
            .chain(iter::once(0))
            .collect();
        if unsafe { GetDriveTypeW(wide.as_ptr()) } != FIXED_DRIVE {
            return Err(forbidden());
        }
        // Validate every component before opening anything below the drive root.
        let parts = components
            .map(|part| match part {
                Component::Normal(name) => {
                    let display = name.to_string_lossy();
                    if display.contains([':', '\0', '/'])
                        || display.ends_with(['.', ' '])
                        || reserved_device(&display)
                    {
                        Err(forbidden())
                    } else {
                        Ok(name)
                    }
                }
                _ => Err(forbidden()),
            })
            .collect::<io::Result<Vec<_>>>()?;
        if parts.is_empty() && !directory {
            return Err(forbidden());
        }

        let mut current = root;
        let mut directories = Vec::with_capacity(parts.len());
        for part in parts {
            let handle = pin_handle(&current, true)?;
            directories.push((current.clone(), handle));
            current.push(part);
        }
        let file = pin_handle(&current, directory)?;
        let pinned = Self {
            directories,
            path: current,
            file,
            is_directory: directory,
        };
        pinned.confirm()?;
        Ok(pinned)
    }

    pub(crate) fn stable_volume_path(&self) -> io::Result<PathBuf> {
        self.confirm()?;
        let path = final_path(&self.file, VOLUME_NAME_GUID)?;
        let prefix: Vec<u16> = "\\\\?\\Volume{".encode_utf16().collect();
        if !path.starts_with(&prefix) {
            return Err(forbidden());
        }
        Ok(PathBuf::from(OsString::from_wide(&path)))
    }

    pub(crate) fn matches_native_path(&self, observed: &[u16]) -> io::Result<bool> {
        let expected = final_path(&self.file, VOLUME_NAME_NT)?;
        Ok(same_windows_path(observed, &expected))
    }

    pub(crate) fn confirm_directory_route(&self) -> io::Result<()> {
        self.confirm()?;
        let reopened = pin_handle(&self.path, true)?;
        let intended = final_path(&self.file, VOLUME_NAME_NT)?;
        let observed = final_path(&reopened, VOLUME_NAME_NT)?;
        if !same_windows_path(&observed, &intended) {
            return Err(forbidden());
        }
        Ok(())
    }

    pub(crate) fn require_single_link(&self) -> io::Result<()> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(self.file.as_raw_handle().cast(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.nNumberOfLinks != 1 {
            return Err(forbidden());
        }
        Ok(())
    }

    pub(crate) fn confirm(&self) -> io::Result<()> {
        for (path, handle) in &self.directories {
            inspect_handle(handle, path, true)?;
        }
        inspect_handle(&self.file, &self.path, self.is_directory)
    }
}
