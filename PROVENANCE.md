# Dependency Provenance and Package Contents

`@ait/ait-sdk` and `ait-sdk-host` are published under the Apache License, Version 2.0 by OpenAstronautics (`https://github.com/OpenAstronautics/ait-sdk`).

## TypeScript package (`@ait/ait-sdk`)

- Zero runtime dependencies.
- Build-time compiler: TypeScript 6.0.3 (Apache-2.0), pinned by SHA-512 in `package-lock.json` and excluded from the published `.tgz` archive.

## Rust host crate (`ait-sdk-host`)

- Uses `windows-sys` 0.61.2 and its transitive `windows-link` 0.2.1 (MIT OR Apache-2.0), pinned in `host/Cargo.lock`, restricted to standard Win32 Job Objects, FileSystem, Registry, Security, ToolHelp, and Process/Threading APIs.
- Distributed as a source `.crate` archive generated via `cargo package` from a clean Git commit so `.cargo_vcs_info.json` binds the archive directly to the public commit SHA.
