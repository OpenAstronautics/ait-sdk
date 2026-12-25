# AIT SDK (`@ait/ait-sdk` & `ait-sdk-host`)

English · [简体中文](README.zh-CN.md)

Shared platform capability contracts (`@ait/ait-sdk`) and Windows native host primitives (`ait-sdk-host`) for **AIT Software Collection** applications under [OpenAstronautics](https://github.com/OpenAstronautics).

## Status

Public release **v0.1.1** (`Apache-2.0`), supplying `@ait/ait-sdk@0.1.1` (`.tgz`) and `ait-sdk-host@0.1.1` (`.crate`) via [GitHub Releases](https://github.com/OpenAstronautics/ait-sdk/releases) with SHA-256 verification.

## TypeScript adapter (`@ait/ait-sdk`)

`@ait/ait-sdk` is a zero-runtime-dependency ESM package with TypeScript declarations providing `createPlatformAdapter`, role-scoped window adapters, system appearance observers, and duration helpers. See [DESKTOP.md](DESKTOP.md) for desktop window integration.

```bash
npm ci --ignore-scripts
npm test
npm pack --ignore-scripts --pack-destination ./dist-pack
```

## Windows native host (`ait-sdk-host`)

`ait-sdk-host` is a Rust crate providing:

- `SidecarLaunch`: suspended child launch assigned to an unnamed Windows kill-on-close Job Object before resume, image path verification, and bounded framed readiness exchange.
- `ReadGrant` and `DirectoryGrant`: single-use, local-fixed-drive handle-pinned file and directory grants for native pickers.
- `ait-sdk-preflight`: non-GUI Evergreen WebView2 registration check.

```bash
cargo test --manifest-path host/Cargo.toml --locked
cargo run --manifest-path host/Cargo.toml --locked --bin ait-sdk-preflight -- --help
cargo package --manifest-path host/Cargo.toml --locked
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE) and [PROVENANCE.md](PROVENANCE.md).

## Assistant 0.3

Use `assistantProviders` for DeepSeek on a private IPv4 network, the official DeepSeek API, OpenAI Responses and compatible chat endpoints. Supply the transport to `createAssistantSession`. Validate endpoints again in the host, disable redirects and pass credentials only for the current request. When a key, model or destination changes, or context sharing is turned off, earlier messages are excluded from the next request. Clear the session on close.
