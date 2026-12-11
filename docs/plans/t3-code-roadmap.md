# T3 Code feature roadmap for Dossier (Nov 27; owner: "have all of their features", rewritten in Rust, credited)
Inventory: Opus survey of t3code docs/user + code vs Dossier (summary here).
In flight: typed transcript items + paging + retention (perf/transcript), phase C refresh cuts (perf/refresh), session-allow, reply-to-deny, --match-head-commit, safer restart resume (perf/ux). About/credits + THIRD_PARTY_NOTICES (perf/idle 615169b).

Wave 1 — thread polish (S): rename + LLM title/regenerate; pin threads; per-thread drafts; ArrowUp prompt recall; background start; default permission-mode setting; send-key setting + model/mode shortcuts; keep Mac awake while agents run; Dock badge; tool-call visibility modes (all / hide successful / zen); find in thread; Mermaid.
Wave 2 — transcript + composer (S–M): plan card + implement plan; subagent timeline + labelled approvals; queue/steer UI (edit/remove/send now); image+file attachments (big paste → file); cite from reply; /clear divider + /compact; / and skills menu; thread details card; effort picker.
Wave 3 — checkpoints + diffs (M–L): git snapshot ref per run start/end; per-turn diff + Turn/Uncommitted/Branch/Commits picker; find in diff + diff settings; rewind with revert files; fork thread + side chat via --fork-session.
Wave 4 — git loop + lifecycle (S–M): commit button with AI message; PR watch wakes on review comments/conflicts; auto-merge; settle/snooze + auto-settle + undo; worktree auto-cleanup + settle scripts; base-branch picker; Work on PR; thread from GitHub issue; auto-pull default branch.
Wave 5 — bigger optional: scheduled tasks UI over inbox; PTY terminal + file viewer; import Claude Code sessions + welcome flow; loopback dossier CLI/MCP; SnapShots; triage thread.
Wave 6 — phone access (low priority; build only when asked): authenticated Rust HTTP server bound to the Tailscale address only, per-device pairing tokens in keychain with scopes read/approve/operate; small mobile web page (home-screen PWA): running threads, approve/deny, help requests, follow-ups. No App Store app, no relay. Native app possible later on the same server.
Option (not now): other providers — when the transcript backend lands, put the Claude driver behind a Rust provider trait (like t3code ProviderAdapter) so Codex etc. can plug in later.
Dropped (owner): guest links, non-GitHub hosts.
Parked (scope/infra conflicts): T3-style relay + native mobile app (replaced by wave 6), web client, multi-machine, Linear/Jira, 1Password, agent secret cards, custom themes, MDM, device streaming, Chromium preview browser, HTML/MCP-app renders, main-checkout + multi-repo threads (path guard), multi-model fan-out.
Order: finish + ship current batch → Wave 1 → …; each wave its own worktrees, verified + shipped.
