# AIT SDK Repository Instructions

- Keep product-specific business logic, UI components, credentials, and build outputs out of this repository.
- Retain reproducible npm and Cargo lockfiles and verify changes with `npm test` and `cargo test --manifest-path host/Cargo.toml --locked`.

## AIT-4L Ownership

This repository owns **PLATFORM** capability contracts (`@ait/ait-sdk`) and reusable Windows **HOST** primitives (`ait-sdk-host`) under the pinned [AIT-4L v0.3.0 standard](https://github.com/OpenAstronautics/AITSoftwareCollection/blob/26a4ace93a57af8e35d4872b6b0fd541b0fd33d2/standards/FOUR-LAYER-APPLICATION-ARCHITECTURE.md). See [ARCHITECTURE.md](ARCHITECTURE.md). Keep product protocols, authentication tokens, and domain authorization inside each product repository.
