use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version([u32; 4]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidVersion;

impl fmt::Display for InvalidVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected a four-part numeric version")
    }
}

impl std::error::Error for InvalidVersion {}

impl FromStr for Version {
    type Err = InvalidVersion;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut fields = input.split('.');
        let mut version = [0; 4];
        for value in &mut version {
            let next = fields.next().ok_or(InvalidVersion)?;
            if next.is_empty() || !next.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(InvalidVersion);
            }
            *value = next.parse().map_err(|_| InvalidVersion)?;
        }
        if fields.next().is_some() {
            return Err(InvalidVersion);
        }
        Ok(Self(version))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(formatter, "{a}.{b}.{c}.{d}")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Machine,
    CurrentUser,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Registered { version: Version, scope: Scope },
    BelowMinimum { version: Version, scope: Scope },
    NotRegistered,
    Indeterminate,
    UnsupportedPlatform,
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
enum Registration {
    Missing,
    Unreadable,
    Found(Version),
}

#[cfg(any(windows, test))]
fn interpret_version(value: &str) -> Registration {
    if value.is_empty() {
        return Registration::Missing;
    }
    match value.parse() {
        Ok(Version([0, 0, 0, 0])) => Registration::Missing,
        Ok(version) => Registration::Found(version),
        Err(_) => Registration::Unreadable,
    }
}

#[cfg(any(windows, test))]
fn choose(machine: Registration, user: Registration, minimum: Option<Version>) -> Status {
    let candidates = [(machine, Scope::Machine), (user, Scope::CurrentUser)];
    let best = candidates
        .iter()
        .filter_map(|(registration, scope)| match registration {
            Registration::Found(version) => Some((*version, *scope)),
            _ => None,
        })
        .max_by_key(|(version, _)| *version);
    let unknown = candidates
        .iter()
        .any(|(registration, _)| matches!(registration, Registration::Unreadable));
    match best {
        Some((version, scope)) if minimum.is_none_or(|min| version >= min) => {
            Status::Registered { version, scope }
        }
        _ if unknown => Status::Indeterminate,
        Some((version, scope)) => Status::BelowMinimum { version, scope },
        None => Status::NotRegistered,
    }
}

/// Read WebView2 Evergreen registration without launching a GUI or installer.
/// "Registered" confirms the local registry record and optional numeric
/// minimum. Product code still owns actual runtime/OS compatibility checks.
#[cfg(windows)]
pub fn preflight(minimum: Option<Version>) -> Status {
    use std::ptr::null_mut;

    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
            RRF_SUBKEY_WOW6432KEY,
        },
    };

    fn query(key: HKEY, view: u32) -> Registration {
        let product =
            "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let subkey: Vec<u16> = product.encode_utf16().chain(std::iter::once(0)).collect();
        let value = [b'p' as u16, b'v' as u16, 0];
        let mut buffer = [0u16; 64];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let read = unsafe {
            RegGetValueW(
                key,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ | view,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match read {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Registration::Missing,
            ERROR_SUCCESS => {}
            _ => return Registration::Unreadable,
        }
        let elements = bytes as usize / 2;
        if elements == 0 || elements > buffer.len() || bytes % 2 != 0 {
            return Registration::Unreadable;
        }
        let Some((&0, version)) = buffer[..elements].split_last() else {
            return Registration::Unreadable;
        };
        match String::from_utf16(version) {
            Ok(version) => interpret_version(&version),
            Err(_) => Registration::Unreadable,
        }
    }

    choose(
        query(HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY),
        query(HKEY_CURRENT_USER, 0),
        minimum,
    )
}

#[cfg(not(windows))]
pub fn preflight(_minimum: Option<Version>) -> Status {
    Status::UnsupportedPlatform
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_version_order() {
        assert!("101.2.0.0".parse::<Version>().unwrap() > "100.50.90.2".parse().unwrap());
        assert_eq!(
            "101.2.0.0".parse::<Version>().unwrap().to_string(),
            "101.2.0.0"
        );
        for value in [
            "101.2.0",
            "101.2.0.0.1",
            "101.2.-2.0",
            "+1.2.3.4",
            "1.2.3.4294967296",
            "",
        ] {
            assert!(value.parse::<Version>().is_err(), "{value}");
        }
    }

    #[test]
    fn missing_and_invalid_registrations_are_distinct() {
        assert_eq!(
            choose(interpret_version("0.0.0.0"), interpret_version(""), None),
            Status::NotRegistered,
        );
        assert_eq!(
            choose(
                interpret_version("0.0.0.0"),
                interpret_version("preview"),
                None
            ),
            Status::Indeterminate,
        );
    }

    #[test]
    fn checks_both_scopes_numerically_and_can_report_too_old() {
        let current = "150.2.0.0".parse().unwrap();
        assert_eq!(
            choose(
                interpret_version("148.9.0.0"),
                interpret_version("150.2.0.0"),
                Some(current)
            ),
            Status::Registered {
                version: current,
                scope: Scope::CurrentUser
            },
        );
        assert_eq!(
            choose(
                Registration::Missing,
                interpret_version("150.2.0.0"),
                Some("151.0.0.0".parse().unwrap())
            ),
            Status::BelowMinimum {
                version: current,
                scope: Scope::CurrentUser
            },
        );
        assert_eq!(
            choose(
                Registration::Unreadable,
                interpret_version("150.2.0.0"),
                Some("151.0.0.0".parse().unwrap())
            ),
            Status::Indeterminate,
        );
    }
}
