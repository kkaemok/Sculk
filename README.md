# Sculk

Sculk is an independent Rust SDK and bot runtime for KakaoTalk experimentation,
licensed **MIT OR Apache-2.0**. The executable runs compiled scripts offline
and has an owner-authorized Unix live runner with one-room recovery, durable
checkpoints and an Ubuntu systemd service. The authenticated flow has been
tested with local protocol peers. Current KakaoTalk compatibility awaits
account-owner validation. [Compatibility](docs/compatibility.md) ·
[Protocol research](docs/research.md)

~~~sh
cargo install --path apps/sculk --locked
sculk init
sculk script check
sculk run --offline
~~~

Type !ping, /help, or 안녕 to try the starter commands and message handler.
Use :reload in the console to swap in a validated script bundle.
[Runtime and configuration](docs/runtime.md) · [Oracle Ubuntu](docs/ubuntu.md)

sculk-bot provides bounded FIFO dispatch, aliases, quoted arguments, Unicode
prefixes, room overrides and application permissions. sculk-script adds a
compiled language with typed functions, checked arithmetic, bounded loops,
collections, cancellable effects and integer counters. Both .sculk and .sc
use the same compiler. The offline runtime can persist counters in SQLite.
[Bot SDK](docs/bot.md) · [Scripting](docs/scripting.md)

Statically linked Rust addons can register typed expressions, conditions, async
effects and aliases/filters over existing bot events. Syntax resolves at compile
time; costs, capabilities and invocation leases share the existing runtime.
Operator-enabled HTTP addon manifests can be installed separately without
rebuilding the host.
See the [addon API and native trust boundary](docs/addons.md), or run its offline
synthetic score example:

```sh
cargo run -p sculk-addon-bot --locked
```

The embedded web panel provides a bilingual workspace and shares administrative
commands with the hosting console. [Web panel guide](docs/web.md)

## Optional web management

Build with `cargo build -p sculk --release --locked --features web` to use
the embedded administration console. The browser and CLI use the same account
approval, device lock, LOCO session and durable script runtime. A dedicated
HTTPS reverse proxy is required for remote use.
The Hydrodactyl/Pterodactyl Egg downloads a verified native x86-64 or AArch64
binary from GitHub Releases. The Egg installs the latest stable release by default and starts with `bash start.sh`.
Use `sculk version` to see the installed release and its build identity, or
pin a published stable version with `SCULK_VERSION=v0.3.0`.
[Web deployment](docs/web.md) · [Hydrodactyl and Korean setup](deploy/hydrodactyl/README.md) ·
[Importable Egg](deploy/hydrodactyl/egg-sculk.json).

In a running terminal, hosting-panel console, or Docker container with stdin
attached, enter `sculk help` to list administrative commands and their modes.
For example, `sculk script reload` reloads the active bot, and `sculk bot stop`
stops the web bot while preserving a healthy account connection.
[Administrative console](docs/web.md#administrative-console)

## Find script syntax

```sh
cargo run -p sculk --locked -- syntax list --category members
cargo run -p sculk --locked -- syntax info quoted-reply
cargo run -p sculk --locked -- syntax export --format json
```

The CLI and compiler share the standard-library metadata. The language guide
covers typed room, member and message values, Korean event aliases, quoted
replies and structured mentions, file options, collection loops and optional
room-scoped activity totals. [Language guide](docs/scripting.md) ·
[Runnable Korean example](examples/openchat-bot/advanced.sculk).

## Run the offline example

Install stable Rust with rustfmt and clippy, then from this checkout:

```sh
cargo run -p sculk-basic-client --locked
```

This starts an in-memory mock echo peer and sends a synthetic PING. It does not
log into KakaoTalk, send a chat, or need credentials. The example uses Tokio's
current-thread runtime. The core also works with a multithreaded runtime.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo build --workspace --release --all-features --locked
cargo doc --workspace --all-features --no-deps --locked
cargo bench --workspace --locked
```

The crates have no Android, desktop, Docker, Node, Python, browser, database, or
external service requirement. The optional protocol connector accepts already-authorized credentials;
account/device acquisition is available through the experimental android-auth provider; **never pass raw TCP carrying account tokens** to the
experimental low-level client. The opt-in `sculk-auth-client` example provides
owner-controlled live validation for the legacy GCM and tablet TLS profiles.
Both profiles are covered by local fixtures. [Profile selection and evidence](docs/advanced-compatibility.md).

[Verification](docs/verification.md) · [Architecture](docs/architecture.md) · [Performance](docs/performance.md) ·
[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## Optional secure-session infrastructure

Enable `sculk-client/secure-session` for standard certificate-validating TLS,
a deadline/cancellation-aware authentication lifecycle, bounded zeroizing token
storage, and an experimental LOGINLIST acknowledgment parser. This feature has
**no account-login provider by itself**; the separate android-auth feature now adds an experimental concrete provider. Providers must
be explicitly supplied; successful mock authorization is not live compatibility.
The TLS helper accepts a caller-connected stream and trusted roots; it does not
bypass proxies, discover endpoints, substitute hostnames, or fall back to GCM.

Run its offline tests with:

```sh
cargo test -p sculk-client --features secure-session --test tls --test session --locked
```

The session tests use real local TLS and an explicitly synthetic `mockToken`
request schema. See [authentication research](docs/research.md) for the remaining
credential/device-verification and endpoint-identity blockers.

## Experimental source-profile connection sequence

`sculk-client/protocol-connect` adds TLS Booking/GETCONF, explicit TLS or LOCO-GCM
Checkin/CHECKIN and session/LOGINLIST, using the existing request/session modules.
It requires caller-supplied legitimate credentials, matching profile, trusted
server key (for GCM), explicit transport policy and an approved dialer. There is
no live-account compatibility claim, automatic device registration or insecure
fallback. See docs/research.md and docs/compatibility.md before using it.

Run the source-compatible **offline** sequence and crypto tests:

```sh
cargo test -p sculk-client --features protocol-connect --test connect --locked
cargo bench -p sculk-protocol --all-features --bench encryption --locked
```

Fixture provenance, synthetic/live distinctions and optional regeneration tools
are documented in tests/fixtures/README.md. Node/Bun are only used to investigate
reference implementations; Sculk builds, tests and runs with the native Rust stack.

## Experimental authentication provider and end-to-end example

`sculk-client/android-auth` adds concrete Android HTTPS login, an explicit human
approval gate for device registration, bounded phone-confirmation polling, one
explicit refresh, stable private device identity and exact account binding.
The example joins it to the existing GETCONF → CHECKIN → LOGINLIST sequence.
Live compatibility remains unverified; no account was contacted during development.

```sh
cargo run -p sculk-auth-client --features live --locked -- --help
cargo run -p sculk-auth-client --features live --locked -- --check-config /ABSOLUTE/private/config.json
```

These commands do not authenticate. The separate --live flag requires explicit
test-account authorization and, when needed, another registration approval.
Passwords are prompted without echo; tokens are not persisted. Read the complete
[owner validation procedure](docs/authentication.md) before any live attempt.
Core default features remain unchanged; the example's live feature is opt-in.

## Connection validation readiness

Phase 5 adds a required owner-verified `server_key_sha256` configuration value,
`--dry-run`, sanitized private `--report`, visible state/stage labels, cancellable
registration consent and shorter credential lifetimes. See the updated
[owner procedure](docs/authentication.md). No authorized live login has been run.

```sh
cargo run -p sculk-auth-client --features live --locked -- --dry-run /ABSOLUTE/private/config.json --report /PRIVATE/new-report.json
```

The optional `sculk-client/read-only` feature provides one-page room listing,
room metadata and room-member snapshots with typed IDs and strict validation.
After separate account authorization, CLI `--live ... --read-only` checks one
room page and prints count/eof only. This sends no messages, read marks or moderation
commands. API behavior is offline-tested against source contracts, not live-proven.

## Messaging foundation (offline verified; live unverified)

Enable `sculk-client/messaging` for typed MSG reception. `Session::message_events()`
subscribes from the current point after authentication; it does not replay initial
LOGINLIST pushes or history. `Events::recv(cancel)` reports lag, cancellation,
expiry and closure explicitly. Decode and handle events in your application;
handlers never execute in the network receive task. Unknown commands and malformed
MSG packets preserve raw evidence, with content-redacted Debug output.

Messages expose exact typed room/sender/log IDs, Unix-second timestamps, source-backed
message types, borrowed text/attachment strings and the original metadata packet.
Feed content remains opaque; no join/kick action is inferred from feedType.
`Message::content()` decodes optional media, mention, quote and thread metadata
on demand.

`TextRequest` encodes one source-profile text WRITE and classifies a caller-submitted
response as acknowledgment, rejection, timeout with unknown delivery, or other
unknown delivery. `Session::send_text` and `SessionSource::text_outbound`
use the authenticated session's WRITE profile. The Rust `MessageBuilder`
can also compose mentions and same-room replies.
The owner CLI also supports a separately confirmed --send-one operation.
Reconcile ambiguous outcomes before any further attempt.
[Messaging and verification](docs/messaging.md).

The Rust SDK also provides a bounded room and member API, a room-scoped
member cache, a local blocklist and a multi-room adapter. The executable adds
typed command arguments, versioned JSON diagnostics, private typed SQLite
state and atomic live script reload. Media preparation is available offline
through the optional Unix feature. [Bot framework](docs/bot.md) ·
[Runtime](docs/runtime.md) · [Script syntax and native moderation](docs/scripting.md) · [Voice Room research](docs/research.md#modern-openchat-voice-rooms).

```sh
cargo test -p sculk-client --all-features --test messaging --locked
cargo bench -p sculk-client --all-features --bench events --locked
# Owner-authorized reception only; account/registration gates still apply:
cargo run -p sculk-auth-client --features live --locked -- --live /ABSOLUTE/private/config.json --listen 30
```

The receive window prints counts only. See [messaging](docs/messaging.md) for API
usage, supported schemas, delivery limits and the next live validation step.

## Phase 7 synchronization and recovery

Optional features now add bounded forward SYNCMSG pages, CHATINFO watermarks,
per-room recent-ID deduplication, explicit gap evidence and acknowledgment-based
checkpoints. `session-recovery` owns one connection, resubscribes before catch-up
and uses bounded jittered retries for classified transient failures. Authentication
rejection/verification failures and ambiguous login timeouts are terminal. No WRITE
is replayed. Optional `checkpoint-file` adds a private Unix file without a database.

Live reception is best-effort; acknowledged replay within supported retained history
can provide at-least-once attempts. Neither deduplication nor file checkpoints make
application side effects exactly-once. History truncation, unknown control events,
older IDs outside the dedup window and queue lag remain explicit limitations.

```sh
cargo test -p sculk-client --all-features --test synchronization --test managed --test checkpoint --locked
cargo bench -p sculk-client --all-features --bench reliability --bench events --locked
# After private configuration and explicit account/test-room authorization:
cargo run -p sculk-auth-client --features live --locked -- --live /ABSOLUTE/private/config.json --receive-one 60 --report /ABSOLUTE/private/new-report.json
```

The selected room is configured as optional numeric `test_room_id`. The CLI prints
READY before the operator sends one controlled text using the official client.
It validates IDs/room/time/type without printing content or identifiers, then closes.
No live account test was performed in development. See [recovery](docs/recovery.md),
[owner procedure](docs/authentication.md) and [verification](docs/verification.md).

## Phase 8 compatibility validation

Phase 7 is preserved at `3d0325e`. The validation CLI now records separate fixed-label
milestones for local configuration/key checks, HTTPS authentication, GETCONF,
CHECKIN, account-bound LOGINLIST, selected-room CHATINFO, controlled MSG reception
and checked local shutdown. HTTP success cannot imply LOCO or message success.
Known numeric rejection/HTTP statuses remain available without response dumps.

`--receive-one` queries the selected room before READY. Owner account/room consent,
legitimate device approval, verified key configuration and permitted routes are
still required; no live account was tested during Phase 8. See the exact procedure
and report schema in [authentication](docs/authentication.md).

Optional checkpoint files now use checksummed version 2. Unprotected version-1
files fail closed and are never silently upgraded; review the [migration and crash
limits](docs/recovery.md) before reusing Phase 7 persisted state. The checksum detects
accidental corruption, not malicious edits by an owner who can rewrite the file.
