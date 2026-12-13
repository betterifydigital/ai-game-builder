# AI Game Builder

A small Windows program (written in Rust) that keeps an AI team working on your game
projects around the clock. The builder is either a **local AI** (free, no usage limits) or
**Claude** (uses your Claude plan). One window, several games.

For each game it shows whether the AI loop is running, the open, done and blocked tasks,
the live log, and lets you add tasks. A **planner AI** (Claude Code or Codex) writes new
small tasks whenever the list runs empty, so the work never stops. The local model does
the coding; the planner only reads the project and writes task lines.

## Download

Download `AI-Game-Builder.exe` from this repo and put it in its own folder, for example
`C:\Games\LocalAI`. The app updates itself (bottom of the left panel).
Windows may show a blue "protected your PC" warning because the app is not signed:
choose **More info**, then **Run anyway**.

## What it runs

The app is the control panel. Each game folder needs a `loop.ps1` that does the actual work
(it asks a local model through Ollama and Aider to do one task, runs your tests, and commits
only when they pass), plus `HANDOFF.md` (rules for the AI) and `TASKS.md` (the task list).
The setup tab shows what is missing and can copy those files from a game that already works.

Tasks are one line each in `TASKS.md`:

    - [ ] Create scripts/core/foo.gd with a class Foo that ... FILES: scripts/core/foo.gd, read:scripts/core/bar.gd

## AI team (Claude)

Open the **AI team** tab to choose who builds. With Claude as the builder the roles are:

- **Builder (Haiku by default):** does one task at a time, two tries, every try checked by
  loading the project in Godot and running the test file the task touches.
- **Supervisor (Sonnet):** takes over a task when the builder failed twice, and also runs
  the reviewer and QA helpers that read the finished work and add fix tasks.
- **Director (Opus):** plans new tasks when the list runs empty.

The local builder (the game's `loop.ps1`) stays available. Changing the builder takes
effect after Stop and Start. If your Claude limit is reached the builder waits and leaves
the task open. The Performance tab shows tokens per model and per task.

## Planner AI

Open the **Planner AI** tab, choose Claude Code or Codex, then press Install, Log in and
Test connection. Needs a paid Claude plan (Claude Code) or a ChatGPT plan (Codex).
It is limited to a number of requests per day that you set.

## Status

Early software, built for one person's setup first. The quality gate in `loop.ps1`
currently targets Godot projects. No game files, accounts or secrets are stored in this repo.

Build: `cargo zigbuild --release --target x86_64-pc-windows-gnu`
