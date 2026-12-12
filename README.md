# AI Game Builder

A small Windows program (written in Rust) that keeps a **local AI** working on your game
projects around the clock, with no usage limits. One window, several games.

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

## Planner AI

Open the **Planner AI** tab, choose Claude Code or Codex, then press Install, Log in and
Test connection. Needs a paid Claude plan (Claude Code) or a ChatGPT plan (Codex).
It is limited to a number of requests per day that you set.

## Status

Early software, built for one person's setup first. The quality gate in `loop.ps1`
currently targets Godot projects. No game files, accounts or secrets are stored in this repo.

Build: `cargo zigbuild --release --target x86_64-pc-windows-gnu`
