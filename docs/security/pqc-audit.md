# Dossier post-quantum crypto audit (Dec 3, 2026)

Read-only audit with live handshake tests, plus one approved fix (X25519MLKEM768 preferred in rustls, commit feb6cb4). Dossier is not "quantum-safe". This lists what the repo shows and, separately, what depends on vendors.

## Executive summary
- **Fixed today:** every HTTPS and Postgres connection Dossier makes itself (rustls 0.23.46 on aws-lc-rs) now offers X25519MLKEM768 first. A test proves it, `core::http::tests::tls_offers_post_quantum_key_exchange_first`. Live tests: Google (accounts, www.googleapis, oauth2), Vercel (api and the connector) and Cloudflare negotiate it.
- **Main remaining exposure to harvest-now-decrypt-later:** GitHub over HTTPS. github.com and api.github.com do not support the hybrid (handshake failure when it is forced), so `gh`, Dossier's GitHub API calls and git over HTTPS stay on X25519. Apple's system curl (LibreSSL 3.3.6), which git uses for HTTPS remotes, is classical even with servers that support the hybrid. All 8 repo remotes are HTTPS.
- **No broken classical crypto in Dossier's code:** no MD5/SHA-1/AES-128/RSA-<2048 use and no hand-rolled crypto. MD5 and HMAC are compiled in only through postgres-protocol, for Postgres password auth negotiation.

## CBOM (long-lived first)
| Component | File:Line | Algorithm / library | Protects | Tier | PQ replacement | Action |
|---|---|---|---|---|---|---|
| App code signing | scripts/ship.sh:42 | Apple Development cert (Apple CA, RSA/ECDSA) | Keychain trust and integrity of the app | P0 (long-lived root, vendor) | ML-DSA, once Apple offers it | Wait for Apple |
| Keychain secrets (Google refresh tokens, connector push secret, ASC .p8, control token…) | src-tauri/src/core/secrets.rs:110-112 | macOS Keychain (AES-256, Secure Enclave) | All long-lived credentials at rest | No known PQ exposure at rest | none needed | Keep. They cross the network only inside TLS (rows below) |
| Outbound HTTPS (Google, Vercel, connector, GitHub API, Anthropic usage…) | src-tauri/Cargo.toml:33, :63 | reqwest 0.13.5 + rustls 0.23.46 + aws-lc-rs; kx X25519MLKEM768 → X25519; ECDSA/RSA WebPKI certs | Tokens and data in transit (HNDL) | Was P0, **FIXED** (prefer-post-quantum) | ML-KEM hybrid (done); ML-DSA certs (vendors/CAs) | Done; certs wait for CA/browser rollout |
| Neon Postgres import (Training) | src-tauri/src/modules/workouts/import/neon.rs:22-29 | tokio-postgres-rustls + aws-lc-rs default provider | Workout history in transit | **FIXED** (same provider) | ML-KEM hybrid | Done, if Neon supports it (unverified) |
| GitHub over HTTPS (gh, git remotes, Dossier's GitHub calls) | outside the repo (gh 2.92.0, Apple git 2.50.1 / curl LibreSSL 3.3.6) | X25519 only (server and system curl) | Code, PR data, tokens in transit | P0 HNDL, vendor | ML-KEM hybrid | Wait for GitHub; option now: git remotes over SSH |
| App Store Connect API token | src-tauri/src/modules/integrations/appstore/jwt.rs:14, :66 | ES256 (ECDSA P-256 via ring 0.17.14, Cargo.toml:42) | 20-minute API JWT signed with a long-lived .p8 key | P2 (short-lived signature) | ML-DSA | Wait for Apple. The .p8 key is in the Keychain and never sent |
| Google OAuth | src-tauri/src/modules/integrations/google/oauth.rs:64 | PKCE S256 (SHA-256) + Google-issued tokens over TLS | Account access | P2 / vendor | Google's rollout | No action. TLS to Google is now PQ hybrid |
| Connector push auth | src-tauri/src/modules/connector/push.rs:77 | Bearer secret (symmetric) over TLS | Study/calendar snapshot upload | No known PQ exposure (TLS now hybrid with Vercel) | — | Optional: rotate the push secret once now that transport is hybrid |
| Local control API token | src-tauri/src/modules/agents/control/http.rs:200, control/mod.rs:113 | 244-bit random token, constant-time compare, loopback HTTP | Local API access | No known PQ exposure | — | None |
| Agent hooks/MCP run tokens | src-tauri/src/modules/agents/hooks_http.rs:28-33 | Random per-run token, loopback HTTP | Path guard and help MCP | No known PQ exposure | — | None |
| SSH (owner's machine) | ~/.ssh / system OpenSSH 10.6p2 | KexAlgorithms default mlkem768x25519-sha256, sntrup761x25519 | git over SSH (none of the repos use it yet) | Already PQ for key exchange | — | None needed; Ed25519/ECDSA user keys stay (auth, not HNDL) |
| WebView TLS (anything the window loads) | Apple WKWebView / Network.framework (macOS 26.2) | Apple's TLS stack | Embedded web content | Vendor | Apple | Wait for Apple |
| Claude CLI (agent runs) | ~/.local/bin/claude 2.1.335 (native arm64) | Unknown TLS stack | Prompts and code to Anthropic | Unverified | — | Ask/verify vendor; not checkable from the repo |

## Old-crypto cleanup (separate)
- **MD5 / SHA-1 in Dossier's code:** none. The only mention is src-tauri/src/modules/agents/path_guard_bash.rs:29, which lists `md5`/`sha1sum` as allowed read-only shell commands, not as crypto use.
- **MD5 + HMAC via postgres-protocol 0.6.12** (dependency): MD5 password auth is compiled in for Postgres servers that ask for it. Neon uses SCRAM-SHA-256, so it is not used in practice. Cleanup would need an upstream feature flag: wait for library.
- **AES-128:** none found in Dossier's code (no aes crate in the lock).
- **TLS < 1.2:** impossible; rustls supports only 1.2 and 1.3 (`tls12` feature kept for older servers).

## P1 agility notes
- **Pinned certs:** none. webpki-roots plus the system trust store; no pinned public keys.
- **Algorithm choice is centralised:** one rustls provider config, so hybrid and later pure ML-KEM are a dependency or feature change, not a rewrite.
- **Size limits:** stored tokens are TEXT in SQLite; no fixed-size buffers for keys or signatures. ML-DSA-65's 3.3 KB signatures would fit.

## Phase plan
1. **Done (Dec 3):** prefer X25519MLKEM768 for every rustls client, with a test. Shipped as feb6cb4.
2. **Owner choice, now:**
   - Switch GitHub git remotes to SSH. OpenSSH 10.6 already uses ML-KEM hybrid, and per another session's check GitHub's SSH negotiates it. This covers git clone/push traffic only, not `gh` API calls.
   - Optionally rotate the connector push secret.
3. **Vendors to watch:**
   - GitHub HTTPS/API hybrid support.
   - Apple: ML-DSA code signing and App Store Connect keys; curl/LibreSSL update.
   - Neon: confirm hybrid support.
   - Anthropic: Claude CLI TLS.
   - ML-DSA WebPKI certificates generally.

## Update (Dec 3): git remotes moved to SSH
All 9 GitHub remotes (8 agent repositories plus Dossier's own) now use ssh://git@ssh.github.com:443/<owner>/<repo>.git. A verified fetch negotiated `kex: algorithm: mlkem768x25519-sha256` and authenticated with the owner's id_ed25519. git clone/fetch/push are now ML-KEM hybrid. `gh` and Dossier's GitHub API calls stay HTTPS/X25519 until GitHub adds hybrid TLS.
