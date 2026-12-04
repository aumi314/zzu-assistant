# Project instructions

- Keep the ZZU campus portal client in `crates/campus` and the headless entry point in `crates/cli`.
- Keep the Tauri app in `src-tauri` and its static frontend in `ui`.
- Validate the gateway and use HTTPS for login. Keep credentials in the platform credential store or the service credential directory. Use synthetic credentials in tests and examples.
- Verify authentication changes with `cargo test -p zzu-campus -p zzu-campus-cli`. Desktop and packaging changes also require `cargo check -p zzu-campus-desktop` and the relevant build or UI verification.
