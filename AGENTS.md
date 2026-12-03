# gpui-screenshots

Headless GPUI screenshot runner, interaction driver, and CLI harness for GPUI applications.

## Commands

- Prepare dependencies: `just setup`.
- Full read-only validation: `just check` (`fmt-check`, `lint`, `test`).
- Tests: `just test [filter]`; narrower layers: `just test-unit [filter]`, `just test-headless [filter]`, `just test-doc`.
- Impact-selected tests: `just test-affected [base]`.
- Coverage gate (90% line and function coverage): `just coverage`.
- Demo example: `just example list`, `just example capture .tmp/demo --manifest`, `just example live overview`.
- Use the demo runner for rendered evidence, then use `agent-snip image diff` to compare matching PNGs before and after changes. Use `agent-snip window list` and `agent-snip screen capture --window <id>` for live window evidence.
- On Linux, run Cargo commands through `just` so `scripts/link-linux-libs.sh` supplies `libxkbcommon` and `libxkbcommon-x11` when `-dev` packages are absent.

## Contracts

- Keep the crate decoupled from component libraries: never add `ely-core` or app-specific UI dependencies. Callers supply `AssetSource`, `init`, and `on_appearance`.
- Keep open `"0.3"` version ranges on `gpui-pre` and `gpui-pre-platform` in `Cargo.toml` (never `=0.3.x` pins). Only call GPUI APIs available in `gpui-pre 0.3.10` through current `0.3.x` so consumers locked to `0.3.10` (such as `ely-core 0.2.0` apps) unify cleanly.
- Keep headless GPUI integration tests in `tests/headless.rs` (`harness = false`) so `gpui_platform::current_platform(true)` runs on the OS main thread on macOS as well as Linux.
- Keep every public item documented (`#![deny(missing_docs)]`) and keep `README.md` synchronized with any public API or CLI change.
- Route all printed paths and diagnostics through `~/` home-directory folding while keeping absolute paths in written files and JSON metadata (`CaptureRecord.path`).
- Behavioral changes require updated tests and must pass `just check` and `just coverage` (>= 90% line and function coverage across non-test `src/`).
- Never commit or push private internal domains, hostnames, or credentials.
