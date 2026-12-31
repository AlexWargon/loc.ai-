# loc.ai Project Map

This file is a quick reference for the code structure. Use it to avoid studying the project from scratch on every edit.

## Overview

- **Stack**: Rust 2024 + eframe/egui
- **UI Language**: English (source strings), Russian (`src/ru.json`)
- **Root**: `desktop-src/`
- **Build output**: `..\build-cache\target\release\loc-ai.exe`

## File Structure

### Application Core

- **`src/main.rs`** — entry point, `App` struct, initialization, message send/receive, model management
- **`src/ui/mod.rs`** — main render loop (`eframe::App::update`), shared widgets (`section`, `row`, `disclosure`, sliders)

### UI Components (`src/ui/`)

- **`chrome.rs`** — window title bar (model icon + title + status + window controls), resizing, dockable panels
- **`sidebar.rs`** — left panel: chat list, search
- **`inspector.rs`** — right panel: model selection, generation parameters, context stats, settings
- **`header.rs`** — top bar: indicators (VRAM, RAM, Context, Speed), icons, update button, search
- **`composer.rs`** — message input field, attachments, message queue
- **`conversation.rs`** — message display, code/reasoning cards, reply status

### Coding Agent

- **`src/agent.rs`** — main agent loop, sessions, tool handling
- **`src/agent_tools.rs`** — tool definitions (read, write, search, commands), execution
- **`src/agent_ui.rs`** — agent step cards, action cancellation, confirmation
- **`src/agent_changes.rs`** — changes panel, diffs, rollback
- **`src/subagent/`** — orchestrator + ephemeral workers (the "Sub-agents" option):
  - `mod.rs` — the `Host` trait (`Session` implements it), `Reply`, context limits
  - `plan.rs` — `PlanState`, `TaskStep`, `StepStatus`, `StepSummary`; plan/decision JSON parsing
  - `orchestrator.rs` — planning, one worker per step, retry/split/next/fail, final report
  - `worker.rs` — one step in a clean context, max 10 turns, `search_replace` + `finish_step`
  - `guard.rs` — `LoopGuard` (blocks repeated calls), `Stagnation` (unchanged rustc errors)
  - `output.rs` — tolerant tool-argument parsing and schema checks, log tails
  - `repo_map.rs` — `RepoMapProvider`, the lexical map in the static prefix
  - `checkpoint.rs` — step snapshots without refs, rollback
- **`src/tui/`** — the text-mode interface (`loc.ai.exe --tui` or `LOCAI_TUI=1`):
  - `mod.rs` — entry, its own console window (the release exe has none), terminal, main loop
  - `app.rs` — `TuiApp`: chats, input, model, replies, agent approvals, settings; keys and events
  - `view.rs` — drawing with ratatui; `text.rs` — wrapping, input editing, chat → lines
  - `anim.rs` — the moving marks of agent actions, by the time since the answer began
  - `markdown.rs` — an answer's Markdown → styled lines (headings, lists, tables, code)

### Utility Modules

- **`src/theme.rs`** — color palettes (14 themes), sizes, Density
- **`src/code.rs`** — syntax highlighting, code cards
- **`src/icons.rs`** — drawn icons
- **`src/context.rs`** — token estimation, context breakdown
- **`src/checkpoint.rs`** — git snapshots before agent tasks
- **`src/memory.rs`** — agent learning: lessons and skills in `.agent/`
- **`src/model.rs`** — models, chats, messages
- **`src/storage.rs`** — data persistence
- **`src/service.rs`** — HTTP client for Strata
- **`src/backends.rs`** — backend integration (Strata, LM Studio)
- **`src/downloads.rs`** — model downloads
- **`src/strata_catalog.py`** — Strata and Hugging Face catalog bridge
- **`src/attachments.rs`** — attachments (images, files)
- **`src/clipboard.rs`** — clipboard
- **`src/find.rs`** — search within a conversation
- **`src/layout.rs`** — panel layout
- **`src/window_state.rs`** — window state
- **`src/reply_state.rs`** — reply states
- **`src/history_layout.rs`** — message history
- **`src/motion.rs`** — animations
- **`src/clock.rs`** — timers
- **`src/emoji.rs`**, **`src/color_emoji.rs`** — emoji
- **`src/image_viewer.rs`** — image viewer
- **`src/resources.rs`** — resources
- **`src/update.rs`** — updates
- **`src/i18n.rs`** — localization (`tr`, `lformat!`; Russian texts in `src/ru.json`)
- **`src/evals.rs`** — test tasks for the agent

### Tests

- **`src/ui/tests.rs`** — UI tests
- Tests in each module (inline `tests` module)

### Assets

- **`assets/`** — app icon:
  - `app-icon.svg` — source
  - `app.ico` — for exe (via `build.rs`)
  - `app-icon-256.png` — window icon

### Configuration

- **`Cargo.toml`** — dependencies, binaries
- **`.cargo/config.toml`** — build cache config (`..\build-cache\target`)
- **`AGENTS.md`** — rules for coding agents
- **`README.md`** — documentation

## Key Structures

### `App` (in `src/main.rs`)

Main application state:
- chats, messages, model
- UI state (panels, sizes)
- agent state (actions, pending)
- connection, service

### `Palette` (in `src/theme.rs`)

Theme colors:
```rust
pub struct Palette {
    pub bg: Color32,        // background
    pub panel: Color32,     // panels
    pub surface: Color32,   // surfaces (code, widgets)
    pub line: Color32,      // lines, dividers
    pub text: Color32,      // main text
    pub muted: Color32,     // muted text
    pub accent: Color32,    // accent (buttons, highlights)
    pub green: Color32,     // green (code, success)
    pub selection: Color32, // selection
    pub user: Color32,      // user message background
    pub assistant: Color32, // assistant message background
    pub error: Color32,     // errors
    pub link: Color32,      // links
    pub danger: Color32,    // dangerous actions
}
```

### `Theme` (in `src/theme.rs`)

14 available themes:
- Bench (Graphite Gold)
- Strata
- Gruber
- Graphite
- Midnight
- Nebula
- Terra
- Abyss
- Monokai
- Gruvbox Dark
- Dracula
- Nord
- Tokyo Night
- Catppuccin Mocha

## Working with Code

### Search

- **`search_files`** — text search (faster than reading files)
- **`find_symbol`** — declaration search (functions, structs, classes)
- **`file_outline`** — list declarations in file with line numbers

### Editing

- **New files**: `create_file`
- **Existing files**: `edit_file` with exact `old_text` from `read_file`

### Tests

```powershell
cargo test --offline                    # all tests
cargo test --offline theme::tests       # specific module
cargo build --release --offline         # release build
```

### Compilation Check

Run `cargo check --offline --all-targets` from `desktop-src`.

## Features

### Agent

- Works in "plan first" or "long run" mode
- Creates git checkpoints before tasks
- Can learn from verified solutions (saves lessons in `.agent/lessons.md`)
- Tools: read, write, search, commands, window snapshots

### Themes

- All themes are dark
- Colors applied via `Theme::apply(ctx)`
- Palette accessible via `theme::current(ctx)`

### Panels

- Dockable (can be dragged)
- Two dockable panels, Chats and Inspector. The composer stays at the bottom.
- Panel layout is part of the store. `window_state.rs` tracks the application window.

## Common Tasks

### Add a New Theme

1. Add variant to `enum Theme` (in `src/theme.rs`)
2. Increment `Theme::ALL` by 1
3. Add to `label()` and `palette()`
4. Menu and ComboBox pick it up automatically

### Add a New Agent Tool

1. Define in `src/agent_tools.rs` (function `definitions`)
2. Implement execution in `execute`
3. Add UI in `src/agent_ui.rs`

### Change Color/Size

- Colors: `src/theme.rs` (Palette)
- Sizes: `src/theme.rs` (size module)

### Add a Test

- Next to the code (in the same file, `tests` module)
- Or in `src/ui/tests.rs` for UI tests

## Build Commands

```powershell
# Tests
cargo test --offline

# Release build
cargo build --release --offline

# Specific test
cargo test --offline test_name -- --nocapture
```

## Important Paths

- **Project root**: `desktop-src/`
- **Build cache**: `..\build-cache\target\`
- **Release exe**: `..\build-cache\target\release\loc-ai.exe`
- **App data**: `runtime\native-gui-test\` (for test builds)
- **Icons**: `assets/`

## Dependencies

Main:
- `eframe` / `egui` — GUI
- `serde` / `serde_json` — serialization
- `tokio` — async
- `reqwest` — HTTP
- `arboard` — clipboard

Full list in `Cargo.toml`.
