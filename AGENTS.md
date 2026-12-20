# loc.ai — notes for coding agents

Rust 2024 + eframe/egui desktop chat client. Sources in `src/`, UI strings
in English, with Russian translations in `src/ru.json`.

## Where things are

- `src/main.rs` — `App` state, startup, sending and receiving replies.
- `src/ui/` — the window, one file per area (each has `impl App` with its
  part of the drawing code):
  - `mod.rs` — shared widgets (`section`, `row`, `disclosure`, sliders) and
    the frame loop (`eframe::App::update`);
  - `chrome.rs` — title bar, window resizing, dockable panels;
  - `sidebar.rs` — left panel: chat list;
  - `inspector.rs` — right panel: model, generation settings, context
    breakdown, settings page;
  - `header.rs` — top bar: instruments, header icons, update button, find;
  - `composer.rs` — message box, attachments, queue;
  - `conversation.rs` — messages, code/reasoning cards, reply status;
  - `tests.rs` — tests of the window.
- `src/agent.rs`, `src/agent_tools.rs`, `src/agent_ui.rs`,
  `src/agent_changes.rs` — the coding agent: loop, tools, step cards, changes panel.
- `src/subagent/` — the "Sub-agents" mode: an orchestrator plans the task
  (`plan.rs` holds its state), a fresh worker with a small context does each
  step (`worker.rs`), `guard.rs` blocks repeated calls and stops stagnation,
  `repo_map.rs` makes the static project map. It reaches the agent only
  through the `Host` trait, which `Session` in `agent.rs` implements.
- `src/tui/` — the text-mode interface, `loc.ai.exe --tui`: the same chats,
  models, chat and agent modes and settings in a terminal (ratatui). `app.rs`
  holds the state and handles keys and events, `view.rs` only draws it, so
  test `app.rs` with keys and events and `view.rs` with ratatui's
  `TestBackend`.
- `src/checkpoint.rs` — git snapshot of the project before each agent task
  (refs under `refs/locai/checkpoints/`), and putting the project back.
- `src/memory.rs` — what the agent learns from solutions that passed their
  check: lessons (`lessons.md`) and skills (`skills/*.md`, opened with the
  `read_skill` tool), in `.agent/` of the project and in the data folder.
- `assets/` — the app icon: `app-icon.svg` is the source; `app.ico` (put
  into the exe by `build.rs`) and `app-icon-256.png` (the window icon) are
  rendered from it. Change all three together.
- `src/code.rs` — code blocks and highlighting; `src/icons.rs` — drawn icons;
  `src/context.rs` — token estimates; `src/theme.rs` — palettes and sizes.

Find a function with `search_files` (`fn name`) instead of reading whole
files. New items used from another `ui/` file need `pub(crate)`.

## Control tasks

`src/evals.rs` holds a fixed set of small tasks on the test project
`evals/project`, judged by hidden tests. Do not change the tasks or the
project to make a run look better. The user runs them on the loaded model:
`cargo test --offline evals::tests::run -- --ignored --nocapture`.

## Checking your edits

Use the `check` tool, not `run_command`, to see whether the code compiles: it
returns only the errors as `file:line:column: message`. It runs by itself
after every edit of a `.rs` file. Fix the first error before anything else,
and read the lines around it first. Run the full tests once at the end.

## Build and test (Windows PowerShell 5.1)

Run cargo in `desktop-src` (where `Cargo.toml` is), not in a parent folder.
`.cargo\config.toml` sends every build to `..\build-cache\target`, so no
`target` folder appears inside `desktop-src`. Chain commands with `;`,
never `&&`. The crates of the text mode (ratatui, crossterm) are in the cargo
cache `..\build-cache\cargo`: the agent's commands already use it; in a
terminal of your own, set `$env:CARGO_HOME = "..\build-cache\cargo"` first:

```powershell
cargo test --offline
cargo build --release --offline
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

- New UI text: `tr("English text")` plus an entry in `src/ru.json` (English key, Russian value); formatted text: `lformat!("Text {0} {1:.1}", a, b)` with the same template as the key
  (JSON must stay valid).
- Colours come from `theme.rs` palettes; sizes from `theme::size`.
- Add a test next to the code you change; all tests must pass.
