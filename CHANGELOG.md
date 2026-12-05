# Changelog

## v0.4.0

- Keep the bot running after command errors, handler deadlines, and uncertain
  message acknowledgments. Track the latest uncertain trigger separately from
  the processed cursor and preserve no-replay recovery.
- Resolve final room-member arguments as exact multiword nicknames. Report
  unavailable, partial, stale, ambiguous and missing matches without stopping
  other handlers. Expose sanitized invocation and outbound failures in the panel.
- Add permission-gated message hiding, deletion of own messages, native ban-list
  reads and removal, and typed hide, delete, edit and role observations. The SDK
  adds plain-text edit and an opt-in historical Live Talk metadata decoder.
- Load explicitly configured HTTP addons from standalone manifests. Reuse the
  existing bounded HTTP engine, with separate request, TLS and timeout errors
  and an environment-backed bearer-key option.

## v0.3.1

- Remove the panel’s KakaoTalk login cooldown and the rolling manual account
  admission quota. Preserve account locks and a separate, finite automatic
  reconnect budget.
- Make historical local latches and ordinary credential failures diagnostic.
  Require a distinct owner review for explicit provider restrictions, and
  preserve the original restriction until LOGINLIST verifies recovery.
- Show device consent and official-app confirmation separately, and require
  restoration of the original identity when an existing browser profile or
  recovery record survives a migration without that identity.

## v0.3.0

- Redesign the embedded web panel around Overview, Console, Rooms, Scripts,
  Account and Settings. Include square light and dark themes, local JetBrains
  Mono fonts, responsive navigation and English and Korean preferences.
- Use one administrative dispatcher for the browser and hosting consoles. Add
  a bounded sanitized activity view, command completion, session-only history,
  protocol filtering and diagnostic export.
- Present real session health, authorized rooms, compiler output, recovery
  diagnostics and verified update staging in the redesigned workspace.

## v0.2.1

- Install from GitHub Releases in root-owned Wings volumes and defer the
  ownership handoff to Wings. The compatibility probe and server runtime
  run as unprivileged users.

## v0.2.0

### Account session stabilization

- Keep a visible Account-page authentication result and read-only recovery
  diagnostics. Distinguish local cooldowns, durable restrictions and provider
  rejection. Track LOGINLIST writes separately from chat transport setup.

- Keep authenticated connections independent of room activation, script reload,
  and the web administrator cookie. A healthy transport can move between the
  web probe and the bot without logging in again.
- Run one bounded heartbeat per authenticated transport. Distinguish half-open
  connections, revocation, invalid protocol traffic, expiration, and rejection.
- Share account ownership and bounded recovery across the native CLI and web,
  including a private recovery circuit that survives process restarts.
- Apply the fallback age for undated credentials to new LOGINLIST admission.
  Existing verified connections remain active. Keep provider-reported expiry,
  explicit age limits, and one eligible renewal per credential generation.
- Preserve raw SDK event delivery and allow the managed SDK room to recover
  after a heartbeat timeout. Preserve terminal revocation through cleanup.

Restart-safe secret storage and synchronous addon isolation remain separate
future improvements. [Account recovery and upgrade notes](docs/recovery.md)

### Platform and tooling

- Set the workspace version to `v0.2.0`. Use immutable GitHub build identities,
  semantic version pins, generated release notes, and verified stable-release updates.
- Install and update the Hydrodactyl/Pterodactyl Egg from GitHub Releases using
  a shared startup script, atomic binary replacement, and console rollback.
- Install the Hydrodactyl/Pterodactyl Egg from verified GitHub release binaries
  on x86-64 and AArch64. Preserve panel volumes, semantic version pins and rollback while
  removing source compilation from panel installation.
- Share the CLI command registry with terminal and hosting-panel stdin.
  Support read-only bot lifecycle controls, script reload, authenticated
  browser password rotation, one-use console recovery and staged updates.
- Add verified Linux x86-64 and AArch64 distributions for successful `main`
  builds, with optional startup updates and code-only rollback for Hydrodactyl
  and Pterodactyl deployments.
- Add local web administrator password setup, reset and status commands, with
  hidden terminal input and explicit stdin support. Changes use the existing
  verifier and ownership lock while the web panel is stopped.
- Add optional native web management with administrator bootstrap, signed-out
  startup, browser account and device approval, staged room and message tests,
  and shared runtime activation and recovery.
- Add an English and Korean script editor with bounded file management,
  compiler diagnostics, atomic reload and sanitized protocol reporting.
- Add the Hydrodactyl/Pterodactyl Egg, persistent native release installer,
  non-root container recipe and Korean HTTPS setup guide.

- Add typed room, member, message and identifier values while preserving the
  legacy script expressions. Validate availability and event context during compilation.
- Add the built-in syntax catalog and JSON export, typed file options, collection
  loops, bounded text/math/time functions, static logs and command help metadata.
- Expose same-room structured mentions and quotes through the existing adapter.
  Add explicit offline membership, rejoin, bot-ready and bot-join fixtures.
- Add opt-in read-only member directory and in-memory room activity aggregates.
  Live membership handlers still need owner-authorized protocol validation.
- Add opt-in, paced multi-effect sending with an independent durable checkpoint
  per attempt and no replay after ambiguous delivery.
- Run configured room-scoped one-shot and repeating timers through the offline
  executable with the same compiled scheduled handlers.
- Store bounded local warning counts using exact room and member scope, with
  explicit room permission checks and no native moderation calls.
- Add bounded compile-time Unicode regex and typed local JSON inspection with
  exact signed integer access.

- Add explicit legacy GCM and tablet TLS Android contracts and bounded
  transport diagnostics.
- Compose room-bound mentions and actual quotes, inspect typed message
  metadata, and plan media assets with descriptor-relative path checks.
- Add partial room and member results, scoped member caches and blocklists,
  and a multi-room Rust session adapter.
- Add typed script arguments, quote effects, typed persistent state, scheduled
  event handlers, JSON compiler diagnostics, and live script reload.
- Update `url` and `form_urlencoded` after the November 28 RustSec review.
- Add a Unix executable live path with owner-gated authentication, exact command
  validation, bounded room recovery and durable write-attempt checkpoints.
- Add independent DNS/TCP and CONNECT preflight, stage reports, shared device
  ownership and a manual, private systemd startup on Ubuntu.
- Add opt-in batching for offline SQLite counter commits and a reproducible
  transaction/fsync benchmark. Live checkpoint durability uses per-event saves.
- Add direct TCP and retain explicit HTTP CONNECT routing for approved LOCO
  destinations. Submit historical basic text WRITE through an authenticated
  session with correlated receipts and explicit ambiguous delivery.
- Add selected-room bot source and outbound adapters plus an owner-confirmed,
  one-message validation command. Verify the SDK path with a local TLS peer.
- Decode quoted-message metadata and add read-only OpenChat link queries.
- Add typed script functions, checked arithmetic, bounded loops, list and map
  operations, global counters and cancellable handler waits.
- Run either script extension from a TOML-configured console with per-room
  prefixes, permissions, atomic reload and optional private SQLite state.
- Use patched SQLite, RSA and rustix releases. Preserve checkpoint formats
  and existing script and addon dispatch. Live compatibility awaits owner tests.

## Phase 11 — 2026-10-30

- Add a bounded typed Rust syntax registry for expressions, conditions, async
  effects and aliases/filters over existing bot event kinds.
- Resolve patterns at compilation, reject ambiguity/builtin conflicts, validate
  parameter/result types and retain only used native implementations.
- Add explicit host/registration grants, restricted expiring contexts and shared,
  latched metering for repeated native facility operations.
- Preserve existing dispatch, prefixes, permissions, limits and extension semantics;
  no dynamic loading, native sandbox, second dispatcher or live service claim.
- Add offline addon bot, tests, compiler/registration fuzz coverage, native/builtin/
  addon benchmarks, memory-retention checks, CI execution and documentation.

## Phase 10 — 2026-10-30

- Add `sculk-script`: one lexer/parser, typed AST, semantic compiler and bounded
  asynchronous instruction runtime shared by `.sculk` and `.sc`.
- Implement events, commands, conditions, local variables, exact integer/string/
  boolean expressions, compiled interpolation, reply/send/set/stop and diagnostics.
- Extend the existing bot registration with per-command string prefixes, a bounded
  longest-prefix trie and Unicode names/aliases; reuse arguments and permissions.
- Add explicit loading, size/depth/instruction/step/local/output/time limits,
  cancellation and typed failure reporting without script I/O or native execution.
- Add offline script-bot, tests, compiler fuzz target, native/script allocation and
  latency benchmarks, idle memory measurements, CI execution and full language docs.
- Preserve explicit live authorization/recovery and mock acknowledgment boundaries;
  no live WRITE adapter, second dispatcher, package publication or account test.

## Phase 9 — 2026-10-29

- Add `sculk-bot`: typed events/context, bounded FIFO dispatch without spawned
  tasks, startup commands/aliases, quoted arguments, permissions and error routing.
- Add bounded recent-ID suppression, explicit overflow/source/cleanup outcomes,
  cancellation during handlers/EOF drain and optional managed-client intake.
- Add checked manager shutdown and room/state observations; preserve explicit
  authentication/recovery policy without automatic login or command replay.
- Add offline ping/help bot with mock receipts, tests, synthetic benchmarks,
  public API documentation and CI execution; no live compatibility claim.
- Reserve the shared `.sculk`/`.sc` script host boundary without adding a language.

## 0.1.0 — unreleased

Phase 5:
- Audit auth/session/transport; fix cancellable consent, approval-code log routing,
  sensitive header redaction, credential lifetimes and expired-registration handling.
- Add required owner-verified RSA fingerprint, local dry-run, sanitized private reports,
  visible state/stages and cancellable optional read-only validation before shutdown.
- Add source-backed bounded room listing, metadata/member subsets and regressions.
- Upload the local implementation to GitHub only after fast-forward ancestry checks;
  no real account test, message send, package publication or release.

Phase 4:
- Add concrete optional Android HTTP login/approval/registration/refresh provider,
  explicit human registration gate, stable private device identity and exact account binding.
- Add hidden-password interactive native example, fixed HTTPS trust, bounded CONNECT
  proxy dialer, no automatic redirects/retries, and a network-free configuration check.
- Add source-generated HTTP auth fixtures, high-ID HTTP→TLS→GCM→LOGINLIST integration,
  lifecycle/error tests and actual secure-stream packet throughput measurement.
- Commit the previously uncommitted Phases 1–4 locally; no remote push or live login.

Phase 3:
- Add optional protocol-connect: TLS GETCONF, bounded server configuration parsing,
  explicit secure CHECKIN and initial LOGINLIST using authorized credentials.
- Add RSA-2048 OAEP/SHA-1 type-16/type-3 key setup and an async bounded GCM byte
  stream without per-record tasks, unsafe downgrade or skipped authentication tags.
- Add source-generated synthetic request fixtures, an independent Node crypto
  vector, full offline sequence/failure tests and encryption/key-setup benchmarks.
- Investigate Agent Messenger auth/refresh; no live login, registration or release.

Phase 2:
- Fix false cancellation-watch updates and late response deadline handling.
- Add optional verified TLS over supplied byte streams, without trust bypasses.
- Add explicit provider-driven session authentication, token/lease expiry,
  zeroizing token storage, cancellation guards and session cleanup.
- Add experimental LOGINLIST acknowledgment subset validation with account
  binding and duplicate-field rejection; no production request builder.
- Expand offline TLS/session integration coverage; current device login remains
  unsupported and no live KakaoTalk compatibility is claimed.

Phase 1:

- Add independent bounded historical LOCO/BSON framing and synthetic fixtures.
- Add async stream requests, response correlation, explicit overload/lag,
  timeouts, cancellation, shutdown, and finite cancellable connector retries.
- Add optional experimental AES-GCM records with a NIST known-answer test.
- Add offline TCP/mock tests, properties, fuzz target, synthetic benchmarks and CI.
- Document inspected reference snapshots and current authentication blockers.
- No live KakaoTalk compatibility, messaging, or moderation claim.

## Phase 6 — 2026-10-28

- Add optional consumer-side typed MSG events with exact identifiers/timestamps,
  zero-copy content/attachment access and raw unknown/malformed preservation.
- Add authenticated bounded reception with explicit lag, cancellation and expiry;
  keep the existing raw event API and default ring capacity compatible.
- Add offline text WRITE encoding and acknowledgment/rejection/unknown-delivery
  classification, including actual source-generated request bytes; no live sender.
- Add owner CLI receive-only window and static sanitized failure categories.
- Extend source research, integration tests, event ring benchmarks and decoder
  fuzzing through the message parser. No live compatibility claim.

## Phase 7 — 2026-10-28

- Add optional source-backed bounded SYNCMSG pages and read-only room watermarks,
  preserving Int64 IDs, unknown types/metadata and distinct history delivery.
- Add per-room deduplication, suspected/confirmed/unavailable gap evidence and
  processing acknowledgments with compare-and-swap checkpoints; no exactly-once claim.
- Add explicit single-session reconnect/resubscription with bounded full jitter,
  transient dial classification, terminal auth failures, page budgets and caller PING.
- Add optional private Unix checkpoint files using exclusive locks and atomic fsync/
  rename, without database/new runtime dependencies.
- Add selected-room receive-one owner validation with separate room consent and a
  redacted boolean outcome; no live account operation was performed.
- Fix explicit TLS shutdown, add sync/recovery/persistence integration coverage,
  extend fuzzing and benchmark parsing/state/reconnect plus total process RSS.

## Phase 8 — 2026-10-29

- Preserve recovered Phase 7 baseline; no live compatibility claim or account activity.
- Record separate typed validation milestones, sanitized numeric statuses and precise
  dial failure categories; never infer message reception from HTTP or LOGINLIST.
- Query selected-room CHATINFO before controlled reception and report checked local
  shutdown failures instead of silently calling every close successful.
- Add checksummed checkpoint format 2; refuse unprotected legacy state without
  automatic migration, and cover abrupt process restart/orphan temporary records.
- Add concrete local TLS validation, Unicode/malformed input and shutdown regressions,
  plus isolated idle/low-traffic CPU/RSS, synchronization memory and checkpoint-I/O samples.
