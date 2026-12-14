# Project instructions

- Keep the ZZU campus portal client in `crates/campus` and the headless entry point in `crates/cli`.
- Keep the unified authentication (CAS) and campus card / payment clients in `crates/zzu-cas`; that crate must stay free of Tauri and UI dependencies.
- Keep the Tauri app in `src-tauri` and its static frontend in `ui`.
- Keep the MCP stdio server in `crates/zzu-mcp`; it exposes only read-only tools, reuses the CLI's session archive instead of storing credentials, and must never register money-moving, mail-sending, course-selection write or unconfirmed booking operations (seat book/cancel require an explicit `confirm=true`).
- Validate the gateway and use HTTPS for login. Keep credentials in the platform credential store or the service credential directory. Use synthetic credentials in tests and examples. Never persist payment passwords.
- Money-moving calls must stay two-phase: stage a short-lived ticket, show the amount, then confirm. Treat an unreadable response as "result unknown" and never auto-retry a debit.
- Verify authentication changes with `cargo test -p zzu-campus -p zzu-campus-cli -p zzu-cas -p zzu-campus-mcp`. Desktop and packaging changes also require `cargo check -p zzu-campus-desktop` and the relevant build or UI verification.
- Campus online-session lookups are per access controller: each AC only reports the sessions in its own segment, so `online_sessions` must merge every reachable candidate instead of returning the first hit, and the CLI must not present one AC's count as the account total.
- `third_party/libzzu` is a read-only vendored snapshot of <https://github.com/Illustar0/libzzu> (MIT OR Apache-2.0), kept for protocol reference only. It is excluded from the workspace, is not a dependency, and must not be edited, built, or tested from this repo. Its own `AGENTS.md` / `CLAUDE.md` describe upstream and do not apply here; see `third_party/libzzu/VENDOR.md`.
- **桌面端读命令**：一律经 `cached_json`（`src-tauri/src/app.rs`）走快照缓存，不要直接 `ensure_*` 后裸调；新增读命令时给 `force: Option<bool>`，手动刷新传 `true`。写命令（充值、发信）永不缓存。
- **CAS 登录节流**：CAS 对短时高频登录返回 `401 这个账户已经被锁住了。`，实测 5–30 分钟自动解除。任何“每条命令都重新取票”的批量脚本都会踩到；命令要复用 `session.json` / `sports_token.json` 的缓存令牌，测试与验证时不要用 shell 循环调 CLI，失败不要立刻重试（重试会延长锁窗口）。
