# AIT SDK Architecture

- **Layers:** PLATFORM (`@ait/ait-sdk`) and reusable HOST primitives (`ait-sdk-host`)
- **Repository:** `https://github.com/OpenAstronautics/ait-sdk`
- **License:** Apache-2.0
- **AIT-4L standard commit:** `dc5ba6feebb8302187e3bece629d9853be0b6353` ([AIT-4L v0.3.0](https://github.com/OpenAstronautics/AITSoftwareCollection/blob/dc5ba6feebb8302187e3bece629d9853be0b6353/standards/FOUR-LAYER-APPLICATION-ARCHITECTURE.md))

## Source mapping

| Path | Layer | Responsibility |
| --- | --- | --- |
| `src/index.ts` | PLATFORM | Typed platform adapter factory, capability checks, input/output validation, structured error codes, and cancellation semantics. |
| `src/desktop.ts` | PLATFORM | Window caption/role allowlist adapters, system color observer, duration formatting, and scoped preference identifiers. |
| `host/src/sidecar.rs`, `host/src/sidecar/job.rs` | HOST | Verified suspended child launch with Windows kill-on-close Job Object ownership and bounded framed readiness exchange. |
| `host/src/grant.rs`, `host/src/local_path.rs` | HOST | Single-use native picker `ReadGrant` and `DirectoryGrant` pinned against local fixed drives. |
| `host/src/webview2.rs`, `host/src/bin/ait-sdk-preflight.rs` | HOST | Non-GUI Windows Evergreen WebView2 registration check and standalone preflight binary. |
| `tools/qualification/` | Verification | Process-tree inspection utilities for Windows native lifecycle testing. |
