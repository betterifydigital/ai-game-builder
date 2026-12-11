# AI Game Builder

A small Windows program (Rust) that runs a local AI loop on several game projects.
It starts and watches the loop and planner scripts of each game, shows open, done and blocked
tasks, the live log, and lets you add tasks.

- `AI-Game-Builder.exe` is the newest build. The program updates itself from it.
- `version.txt` holds the newest build number.
- `src/` is the source. Build for Windows with `cargo zigbuild --release --target x86_64-pc-windows-gnu`.

No game files or secrets are stored here.
