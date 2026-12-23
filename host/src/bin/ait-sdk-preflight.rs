use std::{env, process::ExitCode};

use ait_sdk_host::webview2::{preflight, Status, Version};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let minimum = match args.as_slice() {
        [] => None,
        [help] if help == "--help" => {
            println!("Usage: ait-sdk-preflight [--minimum version]");
            println!("Checks local Windows WebView2 Evergreen registration.");
            return ExitCode::SUCCESS;
        }
        [flag, raw] if flag == "--minimum" => {
            match raw.to_str().and_then(|text| text.parse::<Version>().ok()) {
                Some(version) => Some(version),
                None => {
                    eprintln!("Use a four-part numeric minimum version.");
                    return ExitCode::from(64);
                }
            }
        }
        _ => {
            eprintln!("Usage: ait-sdk-preflight [--minimum version]");
            return ExitCode::from(64);
        }
    };

    let code = match preflight(minimum) {
        Status::Registered { version, scope } => {
            println!("REGISTERED {version} {scope:?}");
            0
        }
        Status::NotRegistered => {
            println!("NOT_REGISTERED. Ask the administrator to provision the approved offline WebView2 Evergreen Runtime.");
            2
        }
        Status::BelowMinimum { version, scope } => {
            println!("BELOW_MINIMUM {version} {scope:?}. Ask the administrator to provision the approved WebView2 version.");
            3
        }
        Status::Indeterminate => {
            println!("INDETERMINATE. Check access to the local WebView2 registration.");
            4
        }
        Status::UnsupportedPlatform => {
            println!("UNSUPPORTED_PLATFORM. This preflight is for Windows.");
            5
        }
    };
    ExitCode::from(code)
}
