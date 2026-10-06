# Driving Claude Code from Dossier (research, verified against claude 2.1.291 on 2026-10-06)

## Headless flags (from `claude --help`)
`-p`, `--output-format text|json|stream-json`, `--input-format text|stream-json`, `--verbose` (required with stream-json),
`--resume <id>`, `--session-id <uuid>`, `--fork-session`, `--permission-mode acceptEdits|auto|bypassPermissions|manual|dontAsk|plan`,
`--permission-prompts host|none`, `--allowedTools`, `--disallowedTools`, `--tools`, `--add-dir`, `--append-system-prompt[-file]`,
`--model fable|opus|sonnet|<full id>`, `--fallback-model`, `--effort`, `--max-budget-usd`, `--json-schema`,
`--include-partial-messages`, `--include-hook-events`, `--no-session-persistence`, `--bare`, `-n/--name`, `-w/--worktree`.
Documented but not in `--help`: `--max-turns N` (result subtype `error_max_turns`), `--permission-prompt-tool <mcp-tool|stdio>`.

Do NOT use `--bare` for user agents (drops CLAUDE.md, hooks, skills, memory, OAuth). Use `acceptEdits` by default; Dossier answers
other tool permissions itself. Never default to bypassPermissions.

## stream-json events (one JSON object per stdout line)
- `{"type":"system","subtype":"init","session_id","model","tools":[],"mcp_servers":[{name,status}],"permissionMode","capabilities":[…]}`
- `{"type":"assistant","session_id","message":{content:[{type:"text",text}|{type:"thinking"}|{type:"tool_use",id,name,input}]},"parent_tool_use_id":null|id}`
- `{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id","content"}]},"parent_tool_use_id"}`
- `{"type":"stream_event",…}` partial deltas when `--include-partial-messages` (optional; ignore unknown types)
- `{"type":"result","subtype":"success"|"error_max_turns"|"error_during_execution"|"error_max_budget_usd","session_id","duration_ms","is_error","num_turns","result":"<final text>","total_cost_usd","usage":{input_tokens,output_tokens,cache_creation_input_tokens,cache_read_input_tokens},"permission_denials":[{tool_name,tool_use_id,tool_input}],"errors"?:[]}`
- Other `system` subtypes: `api_retry`, `permission_denied`, `compact_boundary`, `hook_*`, `status`, `task_notification`.
Parse with serde using an untagged/`#[serde(other)]` fallback: unknown event types must be stored raw, never crash.

## stdin (with `--input-format stream-json`)
- User turn: `{"type":"user","message":{"role":"user","content":"…"}}`
- Permission prompt (with `--permission-prompt-tool stdio`), CLI → host:
  `{"type":"control_request","request_id":"…","request":{"subtype":"can_use_tool","tool_name","input","tool_use_id","permission_suggestions","blocked_path","decision_reason"}}`
- Host → CLI answer:
  `{"type":"control_response","response":{"subtype":"success","request_id":"…","response":{"behavior":"allow","updatedInput":{…}}}}`
  or `{"behavior":"deny","message":"…"}`.
- `AskUserQuestion` arrives as `can_use_tool` with `input.questions[{question,header,options[{label,description}],multiSelect}]`;
  answer allow with `updatedInput: {questions, answers: {"<question>": "<label>"}}`.
- Host-initiated: `{"type":"control_request","request_id","request":{"subtype":"interrupt"}}` (also set_permission_mode, set_model).
This control protocol is undocumented (taken from the Agent SDK bundle 0.3.291): tolerate unknown fields, feature-detect via
`init.capabilities`, and fall back to `--permission-prompts none` (unattended, edits only) if it breaks.
Cancel: send interrupt; if no result within 5 s, SIGINT; then SIGTERM after a further grace period.

## Prompting from claude.ai
- `claude remote-control --spawn worktree --capacity N --permission-mode acceptEdits --name <repo>` run in a repo makes it
  reachable from claude.ai/code and mobile; sessions spawn under `<repo>/.claude/worktrees/<name>` (a `WorktreeCreate` hook can
  redirect). Needs Pro/Max OAuth and a live process — Dossier supervises it per repo (opt-in toggle).
- Ingest those sessions via Claude Code HTTP hooks (`{"type":"http","url":"http://127.0.0.1:<port>/hooks"}`) for `Stop`
  (`last_assistant_message`), `SessionEnd`, `Notification`, `PermissionRequest`, `PostToolUse`; and `claude agents --json`
  (unverified for remote-control sessions). Transcripts: `~/.claude/projects/<cwd-slug>/<session>.jsonl` (internal format).
- Cloud sessions (`claude --cloud`), routines and GitHub Actions push `claude/*` branches/PRs → poll with `gh`.
- Headless `-p` runs cannot be steered from claude.ai (`--remote-control` is interactive-only).

## Prior art worth copying
T3 Code (Electron + Agent SDK): SQLite event store, thread → runs → states, inline diff comments fed back to the agent,
checkpoints. Berth (Tauri + Go daemon, by a Cal.com engineer): Home composer with repo/worktree/agent pickers, "needs you"
inbox, review queue, automations. Conductor: per-repo setup script on worktree creation. Sculptor: explicit "sync back".

## Usage limits in stream-json (read from the installed 2.1.296 bundle on 2026-10-12)

Claude usage limits are per account and shared with every other Claude Code session the owner runs, so Dossier cannot work out usage from its own runs. It relies on what the CLI reports. Everything below was read statically from the compiled CLI (`~/.local/bin/claude` → `~/.local/share/claude/versions/2.1.296`, a Bun-compiled Mach-O; inspected with `grep -abo` and `dd` only, nothing executed). No live `rate_limit_event` or usage-limit result has been observed in a Dossier run yet: the events table had none, and the local transcripts in `~/.claude/projects` do not record stream-json events.

**`rate_limit_event`** is a top-level stream-json message, described in the SDK schema as "Rate limit event emitted when rate limit info changes": `{"type":"rate_limit_event","rate_limit_info":{…},"uuid","session_id"}`. It is only built when the CLI has rate-limit headers to report (`function KVo(e,s,n){let r=Lrr(e,n);if(!r)return;return{type:"rate_limit_event",rate_limit_info:r,uuid:…,session_id:s}}`), which means a claude.ai subscription login. The schema says the per-window fields are "always absent for API-key, Bedrock, and Vertex sessions". The CLI dedupes these events and emits a new one when a window's rounded percentage or reset time moves, not only on status changes.

`rate_limit_info` (schema `Akr`, "Rate limit information for claude.ai subscription users"):

| field | type | notes |
|---|---|---|
| `status` | `"allowed" \| "allowed_warning" \| "rejected"` | always present |
| `resetsAt` | int, unix **seconds** | optional |
| `rateLimitType` | `five_hour \| seven_day \| seven_day_opus \| seven_day_sonnet \| seven_day_overage_included \| overage` | the currently limiting window |
| `utilization` | number, fraction **0–1** (can exceed 1) | optional; describes the limiting window |
| `unifiedWindows` | `{five_hour?, seven_day?, seven_day_overage_included?: {utilization, resetsAt}}` | marked `@internal`; both windows tracked on every observation |
| `overageStatus` | same enum as `status` | plus `overageResetsAt`, `overageDisabledReason`, `isUsingOverage`, `overageInUse`, `overageEnabled` |
| `surpassedThreshold` | number | optional |
| `rateLimitGraceActive`, `limitScope`, `errorCode` | misc | ignored by Dossier |

**A turn refused by a usage limit** shows up twice. First as an assistant message that wraps the API error: `"error":"rate_limit"` (enum `authentication_failed | … | rate_limit | overloaded | …`), `"is_api_error_message":true`, `"api_error_status":429`, `"api_error":"usage_limit_reached"` and `"api_error_params":{"rate_limit_info":{…}}`. The schema text says usage_limit_reached means "the request was refused by the account's own usage limit, a plan limit (session, weekly or per-model) or a spend cap on usage credits; api_error_params.rate_limit_info says which and when it resets", and that this info "is that refusal's record and is never updated, so compare resetsAt with the clock before calling the limit current". Other 429s (org policy, server throttle, API-key limits) share `error:"rate_limit"` but never carry `usage_limit_reached`. Then the turn ends with a `result` of `subtype:"success"` and `is_error:true`, plus `api_error_status` (nullable int) and `api_error` (the same enum, "the API error that ended the turn"). The interactive UI's copy for this is "Usage limit reached · continuing automatically {when}" and "You've hit your … limit · resets …"; the CLI's own auto-continue (`quota-auto-resume`) is an interactive feature and does not apply to `-p`.

**What Dossier does with it** (`agents/stream.rs`, `agents/usage.rs`, `agents/guard.rs`):
- `rate_limit_event` and the assistant's `api_error_params.rate_limit_info` are parsed into `LimitInfo` (status, type, utilization, resetsAt, overageStatus) and stored as the single row of `agents_usage`. The status bar shows "Usage 72% · resets 4:10pm", amber at or above the threshold or on `allowed_warning`, red when `rejected`. A stored state whose `resetsAt` has passed is treated as stale.
- A result is a usage limit when `api_error == "usage_limit_reached"`; as a fallback for older CLIs, an error result with status 429 (or none) whose text mentions a usage limit. The run moves to `paused_limit` (not failed), keeps its worktree and session, and gets `resume_at = max(resetsAt, now) + 120 s`. If no reset time is known, Dossier assumes 30 minutes so a refusal can never hold the queue forever.
- Queued runs are held while the last state is `rejected`, or while utilization is at or above `agents.usageThresholdPct` (default 85), until `resetsAt`. "Run anyway" sets `usage_override` on that run.
- The supervisor checks every 30 s for due paused runs (when `agents.autoResume` is on) and requeues them. The resumed run starts `claude -p --resume <session-id>` and sends "Continue where you left off."; costs and turns from both processes are summed on the run.

## Path guard hook (read from the installed 2.1.296 bundle on 2026-10-13)

Dossier must keep every run inside its worktree (read + write) and the repository's original checkout (read only) in every permission mode, including `auto`, where reads never raise a permission prompt. It does this with a PreToolUse hook passed per run, read statically from the compiled CLI (`grep -abo` and `dd` only; nothing was executed and no `claude -p` was run).

**Passing hooks per run.** `--settings <file-or-json>` accepts inline JSON (the loader labels it `--settings (inline JSON)`), and its hooks are added to the user's and project's hooks rather than replacing them. Dossier passes:

```json
{"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","timeout":60,
  "command":"curl -sS --fail --noproxy '*' --connect-timeout 5 --max-time 30 -X POST -H 'Content-Type: application/json' -H 'Expect:' --data-binary @- 'http://127.0.0.1:<port>/guard/<run token>' || { echo 'Dossier path guard did not answer, so this tool call is refused. Try again in a moment.' >&2; exit 2; }"}]}]},
 "permissions":{"additionalDirectories":[]}}
```

Matcher `*` (or empty) matches every tool, MCP tools included. The run token is random per process and only valid while that process runs. `additionalDirectories` arrays merge across settings sources, so the empty list documents intent but cannot clear a user's own list; the hook is what enforces the boundary.

**Hook input and output.** PreToolUse input is `{session_id, transcript_path, cwd, permission_mode, hook_event_name:"PreToolUse", tool_name, tool_input, tool_use_id, agent_id?, agent_type?}`; `agent_id` is present when the call comes from a subagent, so hooks also fire inside subagents. Output `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"…"}}` refuses the call and shows the reason to the model. Dossier never answers `allow` (that would skip normal permission checks); it answers `{}` to defer.

**Failure modes (why a command hook, not an HTTP hook).** In the hook runner, an `http` hook whose POST fails (connection refused, error, non-2xx) yields `hook_non_blocking_error` and the tool call proceeds: HTTP hooks fail open. The only exception is a cloud session that withholds the request. A `command` hook that exits 2 yields a blocking error (its stderr goes to the model); other exit codes are non-blocking, and a hook that times out is `hook_cancelled`, which also lets the call through. So the curl command exits 2 on any failure, and curl's `--max-time 30` is below the hook's `timeout: 60` so curl always gives up first. An HTTP hook can also be skipped when `allowedHttpHookUrls` does not match or when proxy settings differ; a command hook avoids both.

**What switches hooks off entirely.** `disableAllHooks: true` in any settings file (user, project, local, `--settings`), managed `allowManagedHooksOnly`, managed hooks restricted to plugins, `--bare` (`CLAUDE_CODE_SIMPLE`) and `--safe-mode` (`CLAUDE_CODE_SAFE_MODE`). Dossier never passes `--bare` or `--safe-mode`, removes both variables from the run's environment, refuses to start a run when `~/.claude/settings{,.local}.json`, the worktree's `.claude/settings{,.local}.json` or the managed settings file sets `disableAllHooks` or `allowManagedHooksOnly`, and refuses agent writes to the worktree's `.claude/settings*.json`. As a last net, the driver remembers the guarded tool calls (Read, Write, Edit, MultiEdit, NotebookEdit, Glob, Grep, LS, Bash) in each assistant message; if a successful `tool_result` arrives for one the guard never answered, hooks are not running, so the run is stopped and failed. That net acts after one call has already run.

**Known gaps of the Bash check.** It reads command text, not what programs do: a script or binary the agent writes and runs can compute any path; paths can be laundered through pipes (`pwd | xargs dirname | xargs ls`) or files (a here-doc body is data and is not checked); a variable holding an original-checkout path can be used as a write target; process side effects of tools (git writing to `<origin>/.git` for worktree commits, package managers writing caches under `~`) are allowed because they never appear as paths. When in doubt it refuses (unknown `$VAR`, `eval`, a path built from `$(…)`, `cd -`, words such as `rg "/api/"` that look like absolute paths). Claude Code's OS sandbox, enabled for every run since 2026-10-14 (next section), closes the program gap for Bash.


## OS sandbox for every run (read from the installed 2.1.296 bundle on 2026-10-14)

The path guard checks tool calls, but a program or script an agent runs through Bash can still read anything and write wherever the owner can, and tool caches write under `~`. Dossier therefore turns on Claude Code's own sandbox (Seatbelt through `/usr/bin/sandbox-exec` on macOS, bubblewrap + socat on Linux/WSL2) in the same inline `--settings` JSON as the guard hook. Everything below was read statically from `~/.local/share/claude/versions/2.1.296` with `grep -abo`, `dd` and `tr`; nothing was executed and no `claude -p` was run. Byte offsets are into that file; the readable JS source copy sits around 186–227 MB (the earlier hits near 80 MB are the bytecode string table).

**Schema** (zod object `Z2n`, offset ≈188 368 300, `.passthrough()`):

| key | type / default | behaviour (quoted from `.describe(…)`) |
|---|---|---|
| `enabled` | bool, default false | "Run Bash commands inside the sandbox." Only Bash (and the shells it starts) is sandboxed; Read/Edit/Write/Grep/Glob run in-process (the path guard covers those). |
| `failIfUnavailable` | bool, default false | "Exit with an error at startup if sandbox.enabled is true but the sandbox cannot start (missing dependencies or unsupported platform). When false (default), a warning is shown and commands run unsandboxed." |
| `autoAllowBashIfSandboxed` | bool, default **true** (`Qn()?.sandbox?.autoAllowBashIfSandboxed??!0`, ≈192 963 000) | sandboxed Bash is auto-approved without a prompt. |
| `allowUnsandboxedCommands` | bool, default true | "Allow commands to run outside the sandbox via the dangerouslyDisableSandbox parameter. When false, the dangerouslyDisableSandbox parameter is completely ignored and all commands must run sandboxed." When `--settings` (or managed) sets it false, project settings can no longer widen the sandbox: project `excludedCommands`, `filesystem.allowWrite`/`allowRead`, `Edit(…)` allow rules and network allowances are dropped (`Wa()`, `ine()`, `one()` ≈192 963 000; log text "excludedCommands restricted to trusted settings tiers"). |
| `excludedCommands` | string[] | "Command patterns (Bash permission-rule syntax) that always run outside the sandbox. A convenience, not a security boundary." Merged across sources. In `shouldUseSandbox` (`Cy`, ≈198 521 700) an excluded command runs unsandboxed **even with `allowUnsandboxedCommands: false`**; only the trusted tiers' lists count then. |
| `network.allowedDomains` / `deniedDomains` | string[] | merged with `WebFetch(domain:…)` rules. `"*"` matches every host (`qqe(e,t){…if(t==="*")return!0;…}`, ≈192 027 900). Unknown hosts are otherwise prompted for (`SandboxNetworkAccess`; the auto-mode classifier decides in `auto`). |
| `network.allowLocalBinding` | bool | "macOS only: If true, sandboxed commands can bind to localhost ports." |
| `network.strictAllowlist`, `allowManagedDomainsOnly`, `allowUnixSockets`, `allowAllUnixSockets`, `allowMachLookup`, `httpProxyPort`, `socksProxyPort`, `tlsTerminate` | | not used by Dossier. |
| `filesystem.allowWrite` / `denyWrite` | string[] | "Additional paths to allow writing within the sandbox. Merged with paths from Edit(...) allow permission rules." / "…deny writing… Merged with paths from Edit(...) deny permission rules." |
| `filesystem.denyRead` / `allowRead` | string[] | "Additional paths to deny reading… Merged with paths from Read(...) deny permission rules." / "Paths to re-allow reading within denyRead regions. Takes precedence over denyRead for matching paths." |
| `filesystem.disabled` | bool | skips filesystem isolation (macOS/Linux); Dossier pins it false. |
| `credentials.files` / `envVars` | | masking/denying secrets; `mask` degrades to `deny` on macOS. Not used. |
| `enableWeakerNestedSandbox` | bool | "Linux only: Run without the fresh /proc mount… **Reduces security**." |
| `enableWeakerNetworkIsolation` | bool | macOS: allows `com.apple.trustd.agent`; "**Reduces security**". |
| `allowAppleEvents` | bool | macOS: lets sandboxed commands use `open`/`osascript`; "**Removes code-execution isolation**". |
| `ignoreViolations`, `ripgrep`, `bwrapPath`, `socatPath`, `enabledPlatforms` (managed only) | | not used. |

**Path syntax for `sandbox.filesystem.*`** (`Lce` → `Ymr` → `et`, ≈192 876 000 and ≈188 782 366): `~` and `~/…` are the home folder, an absolute path is used as is, `//x` is also absolute, and anything else is relative to the settings source's root. Permission rules (`Read(…)`/`Edit(…)`, `Kmr`) use the other convention (`/x` relative to the settings root, `//x` absolute), so Dossier only uses `sandbox.filesystem`.

**Defaults the sandbox runtime adds** (≈192 011 000): writable `/dev/stdout`, `/dev/stderr`, `/dev/null`, `/dev/tty`, `/dev/dtracehelper`, `/dev/autofs_nowait`, `/tmp/claude`, `/private/tmp/claude`, plus `~/.npm/_logs` and `~/.claude/debug` unless a `denyRead` covers them; the working folder (and folders the session `cd`s into) is writable; inside the sandbox `TMPDIR` is `$CLAUDE_CODE_TMPDIR`, else `$CLAUDE_TMPDIR`, else `/tmp/claude`. So Dossier does not add the system temp folder. Everything not denied is readable. For a session whose cwd is a git worktree, the CLI itself follows the `.git` file's `gitdir:` to the common `.git` and grants it (`FHn` / `Ru`, ≈192 947 000 and ≈192 905 000); Dossier also lists `<origin>/.git` explicitly. Claude Code's own `blockReadsOutsideWorkingDirectories` (≈192 909 000) shows which folders the Bash tool needs to read inside the sandbox when the home folder is denied: `~/.claude/shell-snapshots`, `~/.claude/session-env`, `skills`, `plugins`, `rules`, `agents`, `commands`, and the temp task-output folder (outside home).

**Settings precedence.** Booleans from `--settings` (`flagSettings`) override user, project and local settings; only managed policy wins over them, so pinning `false` for `allowAppleEvents`, the weaker-isolation switches and `filesystem.disabled` holds against user files. Arrays (`excludedCommands`, `allowWrite`, `allowRead`, `allowedDomains`) merge across sources and cannot be cleared from `--settings`.

**When the sandbox cannot start.** `getSandboxUnavailableReason()` (`Qre`, ≈192 965 000) returns "sandbox is enabled but dependencies are missing: … · see https://code.claude.com/docs/en/sandboxing" or "sandbox is enabled but <platform> is not supported (requires macOS, Linux, or WSL2)". In `-p` mode (≈222 318 900):
- with `failIfUnavailable: true`, stream-json gets `{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Sandbox required but unavailable: <reason>. Set sandbox.failIfUnavailable=false to allow unsandboxed execution."]}` (`FD`, ≈191 166 870; `ZDt="Sandbox required but unavailable"`), stderr gets "Error: sandbox required but unavailable: <reason> / sandbox.failIfUnavailable is set — refusing to start without a working sandbox.", and the process exits 1;
- without it, stderr gets "⚠ Sandbox disabled: <reason> / Commands will run WITHOUT sandboxing. Network and filesystem restrictions will NOT be enforced." and the run continues **unsandboxed (fail open)**.
- If initialisation fails later, each sandboxed command throws "Sandbox is required but failed to initialize…" when required (`lx`, ≈192 971 000); otherwise "Sandbox is enabled but failed to initialize… Sandboxing is disabled for the rest of this session" (fail open again).
- A managed `sandbox.enabledPlatforms` that excludes the platform turns the sandbox off without tripping `failIfUnavailable` (`xf()`).

**What Dossier passes** (`agents/sandbox.rs`, merged into the guard's `--settings` JSON by `path_hook::settings_json`):

```json
"sandbox": {
  "enabled": true, "failIfUnavailable": true,
  "autoAllowBashIfSandboxed": false, "allowUnsandboxedCommands": false, "excludedCommands": [],
  "enableWeakerNestedSandbox": false, "enableWeakerNetworkIsolation": false, "allowAppleEvents": false,
  "network": { "allowedDomains": ["*"], "allowLocalBinding": true },
  "filesystem": {
    "disabled": false,
    "denyRead": ["<home>"],
    "allowRead": ["<worktree>", "<origin>", "<agent cache>", "<home>/<each existing HOME_READS entry>"],
    "allowWrite": ["<worktree>", "<agent cache>", "<origin>/.git"],
    "denyWrite": ["<origin>/.git/hooks", "<origin>/.git/config"]
  }
}
```

`HOME_READS` are the toolchain and config folders builds need (`.cargo`, `.rustup`, `.nvm`, `.volta`, `.fnm`, `.local/share/fnm`, `.bun`, `.deno`, `.pyenv`, `.rbenv`, `.local/bin`, `.local/share/pnpm`, `Library/pnpm`, `.npm-global`, `go/bin`, `.gitconfig`, `.config/git`, `.gitignore_global`, `.gitignore`) plus the Claude Code folders the Bash tool reads (`.claude/shell-snapshots`, `session-env`, `skills`, `plugins`, `rules`, `agents`, `commands`, `local`); only those that exist are listed. Homebrew (`/opt/homebrew`, `/usr/local`), `/usr`, `/System`, `/Library`, `/Applications` and Xcode are outside the home folder and stay readable. `<origin>/.git` must be writable because a worktree's commits write objects, refs and logs into the main repository's `.git`; its `hooks` and `config` stay read-only because they run code later, outside any sandbox. `autoAllowBashIfSandboxed` is false so a thread's permission mode still decides Bash exactly as before.

**Fail closed in Dossier.** `driver_guard::setup` refuses to start a run when `/usr/bin/sandbox-exec` is missing on macOS, and `path_hook_check::preflight` refuses when user-level or managed settings set `sandbox.excludedCommands`, `sandbox.filesystem.allowWrite`/`allowRead`, an `Edit(…)`/`Write(…)` allow rule (all of which would widen the sandbox from a trusted tier) or a managed `enabledPlatforms` without this platform. Project-level copies are ignored by the CLI once `allowUnsandboxedCommands` is false in `--settings`, so they do not block. Anything else that stops the sandbox is caught by `failIfUnavailable`: the run fails with the CLI's `errors` text (the driver now uses a failed result's `errors` as the run error). The path guard also refuses any Bash call with `dangerouslyDisableSandbox: true` and says why, although the CLI would ignore the flag anyway.

**Tool caches** (`agents/agent_env.rs`). Each run's environment points caches at `~/Library/Caches/<bundle id>/agent-cache/` (created on demand, mode 700, shared by all runs): `npm_config_cache` (npm, and its `_logs`), `npm_config_store_dir` + `PNPM_STORE_DIR` (pnpm store), `npm_config_cache_dir`, `npm_config_state_dir` (pnpm metadata cache and state), `YARN_CACHE_FOLDER`, `YARN_GLOBAL_FOLDER`, `BUN_INSTALL_CACHE_DIR`, `COREPACK_HOME`, `DENO_DIR`, `PIP_CACHE_DIR`, `UV_CACHE_DIR`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `XDG_DATA_HOME`, `GOCACHE`, `GOMODCACHE`, `GOPATH`, `CARGO_HOME`, `TURBO_CACHE_DIR`, `GRADLE_USER_HOME`, `HOMEBREW_CACHE`; plus `NEXT_TELEMETRY_DISABLED=1`, `TURBO_TELEMETRY_DISABLED=1`, `HOMEBREW_NO_AUTO_UPDATE=1`, `npm_config_update_notifier=false`, `HISTFILE=/dev/null`. Deliberately not set: `CARGO_TARGET_DIR` (builds stay in the worktree's `target/`), `RUSTUP_HOME` (the owner's toolchains are read in place), `XDG_CONFIG_HOME` (git reads its config there). `CARGO_HOME` trade-off: the owner's `~/.cargo` is only read (its `bin/` proxies stay on PATH), so the first build downloads crates once into the shared agent cache and `~/.cargo/config.toml` and cargo credentials are not used. Settings → Repositories & agents shows the cache size and "Clear agent caches" (`agents_cache_info`, `agents_cache_clear`), which removes the cache's contents without following symlinks and is refused while any run is starting, working or waiting for the owner.

**Known gaps and unverified points.**
- Not observed live: no sandboxed Dossier run has been started yet, so the exact Seatbelt behaviour of `denyRead: [home]` + `allowRead` exceptions, and that every build tool works with the read set above, are unverified. A tool that needs another folder under `~` fails with a permission error until it is added to `HOME_READS`.
- Only Bash is sandboxed. Read/Edit/Write/Grep/Glob, MCP servers, hooks (including Dossier's own curl hook) and the CLI itself run outside it; the path guard covers the file tools, MCP tools are checked by input path keys only.
- Everything outside the home folder stays readable (`/Volumes`, `/Users/Shared`, other users' homes as far as Unix permissions allow, `/tmp`). `/tmp/claude` is writable and shared by all runs.
- `excludedCommands` from user or managed settings would run unsandboxed; Dossier refuses to start in that case rather than relying on the CLI. A user-level `Read(…)` deny or `sandbox.filesystem.denyRead` only narrows further and is allowed.
- Network is open (`"*"`), so a sandboxed command can still send what it can read (the worktree, the original checkout, toolchains) anywhere. Whether connections to localhost servers started inside the sandbox work with `allowLocalBinding` was not verified.
- The agent cache is shared, so one run can poison another run's cached packages; clearing it is the remedy.
- `rustup` cannot install a toolchain a `rust-toolchain.toml` asks for (`~/.rustup` is read-only), and `npm -g`/`brew install` fail (their prefixes are not writable). Both are intended.
- Repository rules (for example "never run xcodebuild" in iOS repositories) are unchanged and still come from the system prompt and the policy.
