# Dossier

Dossier is a local-first personal command center for the Mac. It started as one person's control room and is published here as a portfolio piece, so it is opinionated about how its author works, but everything personal now lives in a config file you write yourself, and a fresh clone runs on a fictional example.

Its center is a set of coding agents. Dossier runs Claude Code headlessly, one process per task, each in its own git worktree, and shows you the transcript, the diff and the pull request as they happen. Every run is fenced twice: a path guard checks each tool call and refuses reads or writes outside the run's worktree, and Claude Code's own OS sandbox confines whatever programs the agent starts. Around the agents sit the other things a busy day needs: a study planner with a weekly timetable and test tracking, a training log with programs and progress charts, your calendars, a filed mail digest, a neutral AI news briefing, block-based notes, a storage explorer that finds what is safe to delete, and daily database backups. Everything is stored in one SQLite database on your machine, and secrets stay in the macOS keychain.

## Screenshots

Screenshots will be added here.

## Stack

The app is built with Tauri 2. The backend is Rust, with one SQLite database (through rusqlite) and every network call, process and timer owned by Rust. The frontend is React 19 with Vite, Tailwind CSS v4, shadcn/ui and TanStack Query, and it talks to the backend only through typed commands and events that are generated from the Rust code.

## Running it

You need a Mac with the Xcode Command Line Tools, Rust 1.90 or newer (through rustup), Node.js (22.x from 22.23.4, 24.x from 24.22.1, or 26.12.1 and later, as `engines` in `package.json` requires) and pnpm 10. The agent features also need the [Claude Code](https://docs.anthropic.com/en/docs/claude-code) CLI installed and signed in, and the GitHub features use the `gh` CLI. These instructions, the agent sandbox setup, the notch panel and the signing guide all assume macOS.

1. Install the JavaScript dependencies from the repository root.

   ```sh
   pnpm install
   ```

2. Optionally, write your personal config. Without it Dossier uses the fictional example in `personal.example.toml`, so this step can wait until you want your own name, repositories, study plan and training program. The file goes in the app data folder, which is named after the app's bundle identifier (the `identifier` in `src-tauri/tauri.conf.json`, unless you override it as described in [docs/SIGNING.md](docs/SIGNING.md)).

   ```sh
   APP_DIR="$HOME/Library/Application Support/<bundle id>"
   mkdir -p "$APP_DIR"
   cp personal.example.toml "$APP_DIR/personal.toml"
   ```

   Then edit it. The comments in the example explain every field. Dossier reads the file once at startup; if it is invalid, the app logs why and falls back to the example instead of refusing to start. The lists in it only seed the database, so later edits you make inside the app are kept.

3. Run the app from source. The first Rust build takes a while, partly because cargo is capped at two parallel jobs (`src-tauri/.cargo/config.toml`) so that it fits on an 8 GB machine; raise that if you have more memory.

   ```sh
   pnpm tauri dev
   ```

4. Connect what you want under **Settings**: a Google OAuth desktop client for calendars, mail and backups to Drive, an Anthropic API key (otherwise AI features use the `claude` CLI on your subscription), and the repositories your agents should work in.

To install a release build, run `pnpm ship`. It builds the app, signs it, replaces `/Applications/Dossier.app` and relaunches it. Signing matters because the keychain trusts apps by signature, and an unsigned rebuild loses access to the logins the previous build saved. The script signs with the identity named in `DOSSIER_SIGN_IDENTITY` (or in the git-ignored `personal/signing.env`), falls back to a self-signed "Dossier Local Signing" certificate, and merges a git-ignored `src-tauri/tauri.local.conf.json` when you want your own bundle identifier. [docs/SIGNING.md](docs/SIGNING.md) walks through all three.

The test suites run with `pnpm test:rs` for Rust and `pnpm test:ts` for TypeScript, and `npx tsc --noEmit -p .` type-checks the frontend.

## How it is put together

Each feature is a module with a Rust folder under `src-tauri/src/modules/` and a React folder under `src/modules/`, and it owns its own tables, commands, events, settings and screens. Shared infrastructure such as the database handle, the keychain wrapper, the LLM client and the personal config lives in `src-tauri/src/core/`. The documents below go deeper.

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) covers the rules every module follows and summarises each module, including how agent runs are driven, guarded and sandboxed.
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) is the practical guide, listing every file you touch for each common kind of change.
- [docs/DESIGN.md](docs/DESIGN.md) is the visual and writing brief.
- [docs/SIGNING.md](docs/SIGNING.md) explains code signing and the bundle identifier.
- [docs/research/](docs/research/) holds the notes on driving Claude Code and on the integrations' APIs, and [docs/security/](docs/security/) holds the post-quantum TLS audit.

## Credits

Many of the agent features, such as typed transcript items, paged history, session-wide approvals, head-checked merges and restart-safe resumes, are inspired by [T3 Code](https://github.com/pingdotgg/t3code) and rewritten in Rust and React for Dossier. Its MIT license and notice are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), and any file that adapts its code says so.

## License

License: TBD by the author.
