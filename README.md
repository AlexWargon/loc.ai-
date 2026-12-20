# loc.ai

loc.ai is a native Windows chat client and coding agent for local language models. It runs entirely on your machine: no browser, no cloud service. It talks to a local [Strata](#strata-models) engine or to models installed in LM Studio.

It is written in Rust. The window is built with eframe/egui, and there is also a text-mode interface for the terminal.

## Features

- **Local chat** with streaming replies, a stop button, reply versions, attachments (images and files), message queue, find in conversation and one JSON file per chat.
- **Two interfaces, one state.** The window (GUI) and the text mode (TUI, `loc.ai.exe --tui`) share the same chats, models and settings. Switch between them from the header or with F4; the loaded model stays loaded. The TUI has its own layouts (Focus, Workspace, Developer), themes, mouse support and font scale (Ctrl + wheel).
- **Coding agent.** Pick a project folder and the agent reads, searches, edits and runs commands in it. Every edit and command is offered for your confirmation, with a git checkpoint taken before each task so changes can be rolled back.
- **Sub-agents mode.** An orchestrator plans the task, and a fresh worker with a small context does each step, with loop guards, retries and rollback.
- **Agent memory.** Lessons and skills learned from solutions that passed their checks are kept per project and globally.
- **Live statistics.** Tokens per second, time to first token, input and output tokens, KV-cache reuse, context use, VRAM and RAM.
- **Model management.** Add your own GGUF models as Strata profiles, switch between Strata and LM Studio models, and tune temperature, top-p, max tokens, context size and thinking.
- **Updates from the agent's own builds.** When a newer build exists, an **Update** button appears in both the window and the TUI; chats and the loaded model are kept.

## Requirements

- Windows 10 or later.
- A local model backend: Strata (set up by this folder) or LM Studio.
- To build from source: a recent stable Rust toolchain (edition 2024).

## Build and run

Run all commands in `desktop-src`:

```powershell
cargo build --release --offline
..\build-cache\target\release\loc-ai.exe          # the window
..\build-cache\target\release\loc-ai.exe --tui     # the text mode
```

A build that is not `..\desktop\loc.ai.exe` starts as a **test build**: it keeps its own chats in `runtime\native-gui-test`, so it can run next to the installed app without touching your data. The installed app shows an **Update** button when a newer build is available.

See `AGENTS.md` for notes for coding agents and `PROJECT_MAP.md` for the code structure.

## Project search

In agent mode you can ask, for example: "Find the declaration of `UpdateMovement`, its call sites and the related assemblies". The agent has the `find_symbol` tool, which needs the exact, case-sensitive name and optionally a directory relative to the project root. For searching a phrase or a code fragment it uses `search_files`.

The index is built in memory on first use. On a repeated request the agent checks file sizes and modification times and takes new and deleted files into account. Changing the search scope or restarting the app drops the index. Nothing is written to the project directory.

Search tells identifiers in source code apart from ordinary comments and string literals. It does not resolve method overloads and may show symbols with the same name from different namespaces. For C# the agent finds the nearest parent Unity assembly through the `.asmdef` file and shows direct references by name and by GUID from `.asmdef.meta`.

One index covers up to 12,000 source files, 96 MiB of text and 3 million identifier occurrences, with a limit of 2 MiB per file. If the index is reported as incomplete, narrow the search scope to a directory, for example `Assets/Scripts`.

## Reusing the Strata context

For long text requests the agent marks the unchanged start of the history through `strata_prefix`. When the history is shortened, the three latest tool results are kept in full. For requests with images the agent does not ask to pin a prefix.

In **Context → Generation statistics**, the "Task KV cache" figure is the sum of reused tokens divided by the sum of input tokens over requests that have both measurements. The agent steps show the values for each request. A new project, changed instructions or a model restart may require the text to be processed again.

## Checks

Run in `desktop-src`. The last three commands need a loaded local Strata model.

```powershell
cargo test --offline
cargo test --offline measure_index -- --ignored --nocapture
cargo test --offline measure_strata_compaction -- --ignored --nocapture
cargo test --offline evals::tests::run -- --ignored --nocapture
```

## Strata models

Under the model list in Settings, open **Strata models…**. Choose any part of a local GGUF; the other parts must lie next to it. The app finds the first part, suggests a name and a preparation folder, and tries to detect the build from the Strata catalog. If the build is unknown, set the family and build by hand under "Family, build and data folder".

Profiles can be hidden and restored without deleting the weights; unload the model first. The list shows context size, MTP and Vision to tell profiles apart.

Unload the current model and press **Prepare and add**. Preparation runs in the background with a log; Strata may download helper files and create additional data. The source GGUF files are kept. The new profile appears in the common list; load it with the usual button. Before preparing you can enable MTP and Vision: Strata prepares the required layer and projector, and engine limits and errors appear in the log. For an already added model, press **Configure MTP and Vision…** in the Strata models window, unload the model, change the switches and prepare again: the profile is updated and keeps its identifier and chat settings. The context size can be changed per selected profile in the usual **Context** section.

An already prepared configuration can be added with **Add prepared profile JSON…**. It needs an existing engine and tokenizer, context arguments and port 8081. The app keeps its own copy of the configuration, with a separate model identifier, in `runtime/native-gui/strata-models`.
