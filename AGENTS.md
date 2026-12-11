# loc.ai — notes for coding agents

Rust 2024 + eframe/egui desktop chat client. Sources in `src/`, UI strings
in Russian with English translations in `src/en.json`.

## Checking your edits

Use the `check` tool, not `run_command`, to see whether the code compiles: it
returns only the errors as `file:line:column: message`. It runs by itself
after every edit of a `.rs` file. Fix the first error before anything else,
and read the lines around it first. Run the full tests once at the end.

## Build and test (Windows PowerShell 5.1)

Chain commands with `;`, never `&&`. Use the shared build cache, so no second
`target` folder appears inside `desktop-src`:

```powershell
$env:CARGO_TARGET_DIR="..\build-cache\target"; $env:CARGO_HOME="..\build-cache\cargo"; cargo test --offline
$env:CARGO_TARGET_DIR="..\build-cache\target"; $env:CARGO_HOME="..\build-cache\cargo"; cargo build --release --offline
```

Output: `..\build-cache\target\release\loc-ai.exe`. Cargo prints progress to
stderr; judge the result by the exit code and the `test result:` line.
Builds take a few minutes: pass `timeout_seconds` of 600.

## Running a build

Run `..\build-cache\target\release\loc-ai.exe` directly. Any copy that is not
`..\desktop\loc.ai.exe` starts as a **test build**: its title says so and it
keeps its own chats in `runtime\native-gui-test`, so it runs next to the open
loc.ai without touching the user's data.

## Installing a build

You run inside loc.ai, so you cannot replace its exe. You do not need to:
after a successful `cargo build --release`, the running loc.ai shows an
**«Обновить»** button in its title bar. Tell the user to press it: the app
restarts on the new build and keeps the chats and the loaded model. Do not
write install scripts.

Do not:
- change how `main.rs` finds the Strata2 folder (`strata_root`) or the binary
  name in `Cargo.toml` (`[[bin]]` sections included);
- copy builds into `..\desktop\` or the Strata2 root;
- stop or restart the running loc.ai or the model.

## Conventions

- New files: `create_file`. Existing files: `edit_file` with `old_text`
  copied exactly from `read_file`.

- New UI text: `tr("Русский текст")` plus an entry in `src/en.json`
  (JSON must stay valid).
- Colours come from `theme.rs` palettes; sizes from `theme::size`.
- Add a test next to the code you change; all tests must pass.
