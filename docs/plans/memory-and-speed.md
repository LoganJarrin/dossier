# Dossier memory and speed plan (Nov 27)

Measured: Rust core 47 MB footprint (74 MB peak). DB 19.3 MB + 4.3 MB WAL, of which agents_events is 12.7 MB (66%, ~226 KB per run). Main JS bundle 1.54 MB eager; NoteEditor 981 KB is the only lazy chunk. Webview memory not measured (WebKit runs as a system process; measuring needs a machine-wide process listing).
Survey: Opus agent, read-only, file:line evidence; top claims spot-checked (HOVER_POLL 120 ms loop with no visibility check; notch + capture load index.html; single Vite entry).

## Phase A — idle CPU and wakeups (low risk, no owner decision)
1. Notch hover poll: 120 ms main-thread hop forever (~720k wakeups/day) even when hidden/disabled → tracking area, or poll only while visible (notch_macos.rs:29, 257-285).
2. Chart rAF loops never stop (bar-canvas, cartesian-canvas) → stop when settled, restart on data/hover/resize.
3. Ambient spinner 500 ms, supervisor 30 s, help 45 s, ambient refresh 60 s → only while something is live.

## Phase B — memory: smaller windows (biggest memory win)
4. Notch and capture get their own Vite entries (mount only NotchView / CaptureView); capture panel created on first shortcut; notch only when enabled. Est. 60–120 MB less (two WebContent processes not loading the full app).
5. Lazy routes per module (Agents, Storage, Study, Training, Settings, /week) → smaller first load.

## Phase C — fewer pointless refreshes
6. Net probe cached ~60 s; jobs check "anything to do?" before the probe; integrations/remote emit only when rows changed; pr_checks only when PR threads exist.
7. Narrow invalidations: calendar event → events/status only; staleTime 15 s → 60 s; pause queries while the main window is hidden; Training set write invalidates the day + affected stats only.

## Phase D — lock time and long lists
8. Agent transcript: append in place, fold incrementally (no re-parse of every event per line), virtualize the list, page past 2,000 events (currently silently truncated).
9. Connector: build snapshot rows in db.call, hash/serialize outside; watch study/calendar writes, not every write.
10. SQLite: mmap_size 64–128 MB; second read-only connection for queries (WAL allows concurrent readers); JSON serialization out of the lock (exports, storage save, home brief).
11. Workouts Dataset: cache keyed by a workouts data version; narrow loads for day/range views. Cheap today (53 rows), matters after a year of logging.

## Needs owner decision
12. [OWNER: 30 days] agents_events retention: keep full transcripts for the last N runs per thread or 30 days, trim tool-result payloads after that, VACUUM occasionally. Saves most of the DB growth; old transcripts lose detail.
13. Storage scan hard-link set (up to ~40–50 MB during a scan) → lower cap.

Order: A → B → C → D, each phase its own worktree, verified and shipped as a checkpoint.

## Phase D rework from t3code (pingdotgg/t3code, MIT; ideas re-implemented, notice only if code copied)
Measured transcript bytes by kind: user (tool results) 3.68 MB, assistant 3.19 MB, system/init 1.18 MB (54 rows, ~22 KB each), hook_response 1.03 MB, thinking_tokens 0.65 MB. Longest run 806 events (2,000 cap not hit yet).
D1 (S) Cap tool_result bodies at head+tail ~8 KB before insert; one-off rewrite of old rows + VACUUM. Store system/init once per session, not its full tool list per run.
D2 (S) Retention per owner: full raw events 30 days, then prune; keep init + guard rows.
D3 (M) Typed agents_items table written in Rust (message/tool rows updated in place; tool_result updates its tool_use row). UI reads items, not raw lines.
D4 (S-M) Client: append/patch one item per event (no full re-sort/re-parse), stable row keys + memo; virtualize the open run.
D5 (S-M) List without result bodies; fetch body on expand (agents_item_result).
D6 (S) Page properly: newest N + "Load earlier" (fixes silent 2,000 cap).
Extras (agents UX, separate from perf): "Allow for this session" via permission_suggestions; reply-while-pending = deny with feedback; merge with --match-head-commit; safer restart-resume prompt; interrupt only after the turn started; per-run checkpoints in refs/dossier/runs/* with per-run diff (undo later); phone access over Tailscale with scoped tokens (L, after D3).
