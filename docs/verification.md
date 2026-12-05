# Verification record

## v0.3.1 authentication regression checks

The history comparison covers the original browser registration implementation
(`2f80510`), pre-stability account lifecycle changes (`8ef7d7f`, `f4de081`),
the durable admission change (`393e3b0`), separation of LOGINLIST diagnostics
(`dcc9d7b`) and the published panel redesign (`v0.3.0`). The 90-second
browser consent timer predates the redesign. The saved Tablet preset fields
and existing device path survived those changes in source and the Egg’s
volume-preserving tests. That history cannot establish which device file or
provider state an individual server used.

Loopback fixtures cover the two approval windows and a provider-shortened
poll deadline. Tests verify that an ordinary rejection remains diagnostic,
manual submissions are independent of the previous local quota, explicit
revocation survives restart, and an owner’s reviewed admission cannot be used
twice. Browser fixtures check the current error, the historical code, the
manual recovery control and the absence of automatic resubmission. These
checks use synthetic credentials and local fixtures.


## Pre-merge session review — 2026-12-03

| Offline check | Result |
| --- | --- |
| Locked workspace default and all-feature tests | 176 and 294 passed, including doc tests |
| Undated credential | One local HTTP login and one TLS/GCM LOGINLIST. After 901 simulated seconds a fresh token was refused, the current transport still exposed receive/send handles, and a correlated PING completed |
| Terminal and SDK paths | Session revocation survived checked cleanup, raw KICKOUT was preserved, and SDK Room accepted one replacement generation after a timed-out heartbeat. Pre-admission checks recorded no connection attempt |
| Handler scheduling | Compiled `.sculk` wait yielded to PING before its acknowledged WRITE. The separate cooperative handler fixture, reload and bounded recovery regressions also passed. |

The compiled wait and cooperative handler tests do not establish liveness when a
trusted synchronous addon blocks the runtime. No real account or production
endpoint was used. [Entry points and timing policy](recovery.md#entry-points-and-timing-policy)

## Authentication and session stabilization — 2026-12-03

Baseline `e1d7656b408236f213108f30a99637ad959a89a1`, x86-64 Linux, Rust 1.100.0.
All protocol exercise used synthetic credentials and local fixtures.

| Check | Result |
| --- | --- |
| Locked default and all-feature suites | 175 and 289 passed, including doc tests |
| Formatting, strict Clippy, release build, rustdoc, fuzz-manifest check and static systemd verification | Passed |
| Paused-clock TLS session | One LOGINLIST, authenticated at 10 minutes and 1 hour, 2,879 acknowledged heartbeats through the final 30-second interval, then lease expiry and actor termination at 24 simulated hours |
| Fault injection | Half-open peer stopped after one unanswered PING. Malformed protocol and unsolicited KICKOUT remained separate from socket loss. Synthetic LOGINLIST `-329` was preserved and classed as terminal. |
| Circuit and ownership | Eight separate process launches attempted a local connection. Exactly five reached the listener. The latched circuit also refused password admission. A second simultaneous SDK attempt was refused before dialing and cancellation released ownership. |
| Room and script boundaries | Both test rooms shared one login and returned the socket on bot stop. A blocked room handler allowed two independent PING acknowledgments. Existing reload, duplicate suppression, checkpoint restart and unknown-WRITE regressions passed. |
| Browser smoke | Chromium administrator setup, script editing and checking, diagnostic export and shutdown passed |
| Decoder fuzzing | 20,000 seeded AddressSanitizer cases completed with no crash |

Reproduce the host tests with the locked workspace commands below. Use these
filters for the account lifecycle regressions.

```sh
cargo test -p sculk-client --all-features --locked --test session
cargo test -p sculk-client --all-features --locked --test connect
cargo test -p sculk-auth-client --features live --locked session_policy
cargo test -p sculk --all-features --locked heartbeat_remains_independent
cargo test -p sculk --all-features --locked shared_session_routes
```

The 24-hour check uses Tokio simulated time. This work does not establish a
production soak, a server lifetime or renewal policy, or the cause of the
reported restriction. [Recovery and intervention](recovery.md)

## Web management and hosting-panel deployment — 2026-11-29

Baseline `0b00222fa5eeb2412a3175211a5e8bd903da2e44`. Local measurements use
x86-64 Linux with Rust 1.100.0.

| Check | Result |
| --- | --- |
| Formatting, strict all-target/all-feature Clippy, release build, rustdoc, fuzz-manifest check | Passed |
| Locked default and all-feature workspace tests | 165 and 252 passed |
| Web authorization tests | Real loopback HTTP with no peer credential, single-use and expiring bootstrap, login rotation, logout, same-origin policy, session CSRF, filesystem isolation, exact profile IDs and authorized room scope |
| Local encrypted tests | Existing Android provider tests, browser registration approval and private challenge cancellation, one-use send review, TLS WRITE ACK and ambiguous delivery, device ownership, durable recovery and reload |
| Chromium | Administrator setup, Korean localization, source editing and compiling, private export, mobile layout, logout and SIGTERM |
| Local HTTPS reverse proxy | Trust verified against the fixture certificate. Secure cookie and authenticated dashboard passed. Plain traffic with the same Host header was denied. |
| Deployment | The Egg matches the installation script and the importer schema. The x86-64 standalone container and non-root panel-layout runtime both started and shut down cleanly. Static systemd validation passed. |
| Dependency audit | Both lockfiles passed with no advisories or warnings in RustSec revision `3eebb903ba6c43f60c57dc0e15fa61eef06231d1`. |

The Rust installer, standalone Debian base and Pelican Debian yolk published
Linux amd64 and arm64 manifests. The yolk used in the x86-64 panel-layout smoke
test reported glibc 2.41. A panel administrator must configure a non-root runtime
UID/GID. In the native architecture workflow the runner builds `sculk` with
`web` on both architectures. No actual Hydrodactyl installation, AArch64
container start or KakaoTalk account authentication was performed.
[Deployment guide](../deploy/hydrodactyl/README.md)

```sh
cargo test -p sculk --features web --locked web::
cargo build -p sculk --release --locked --no-default-features
cargo build -p sculk --release --locked --features web
NODE_PATH=/path/to/test/node_modules CHROMIUM_PATH=/usr/bin/chromium \
  node scripts/web-smoke.cjs target/release/sculk
docker build -f deploy/container/Dockerfile -t sculk-web .
```

The Chromium test uses Node and Playwright as development tools. Sculk's
production executable serves its own assets. [Web verification and trust](web.md)

## Scripting standard library — 2026-11-29

Baseline `1aa9353ceb4bc72602dd14a80329f401b4c27306`. Local verification ran
on x86-64 GNU/Linux with Rust 1.100.0.

| Check | Result |
| --- | --- |
| Locked default and all-feature workspace tests | 165 and 244 passed, including doc tests |
| Formatting, all-target all-feature Clippy with warnings denied, Git whitespace | Passed |
| Locked all-feature release, rustdoc with warnings denied, locked fuzz workspace | Passed |
| Offline executable | Both extensions, Korean fixtures and commands, exact IDs, synthetic join versus ready, SQLite restart, warning permission and room scope, manual reload rollback and scoped offline timers |
| Local encrypted peer | Bounded read-only directory, structured Korean mention metadata and correlated ACK. Independent durable boundaries for two writes. Disconnect during the second write preserves the first ACK and neither write is replayed after history reconciliation. Existing expiry, reconnection and single-attempt tests pass. |
| Sanitizer campaigns | Decoder, script and addon targets, 5,000 runs each without crashes |
| RustSec and licenses | Both lockfiles checked against `3eebb903ba6c43f60c57dc0e15fa61eef06231d1` with zero advisories or warnings. The added regex packages use MIT/Apache-2.0 or Unlicense/MIT. |
| Unix and performance | Static systemd verification against the local release binary. Workspace, equivalent scripting, process and SQLite benchmarks ran on x86-64. |

Run the verification commands in the next section. The additional console
examples and exact syntax inventory can be reproduced with these commands.

```sh
cargo run -p sculk --locked -- syntax export --format json
cargo test -p sculk --all-features --locked live_directory
cargo test -p sculk --all-features --locked multiple_writes
cargo test -p sculk --locked --test console
cargo bench -p sculk-script --bench runtime --locked
scripts/benchmark-storage.sh target/release/sculk --trace
```

The catalog reports 23 canonical events, 20 expressions, 14 conditions,
17 effects, 102 functions, 8 sections and 20 domain types, with 72 aliases.
These are catalog counts. Membership events and locally admitted timer events
have their own availability labels. Android membership event semantics and
server privileges, real-service operation and Oracle deployment still await
separate owner-authorized validation. [Performance](performance.md) ·
[Protocol capability matrix](advanced-compatibility.md).

## Advanced SDK and runtime — 2026-11-28

Verified locally on x86-64 GNU/Linux with Rust 1.100.0. The baseline for this
development round was `ff170b4dbb9e8d836ff2132eaefbffaa1092ceca`.

| Check | Result |
| --- | --- |
| Locked default and all-feature workspace tests | 153 default, 230 all-feature passed |
| Formatting, all-target all-feature Clippy and Git whitespace checks | Passed |
| Locked all-feature release build and rustdoc with warnings denied | Passed |
| Local encrypted peer | Tablet TLS identity and downgrade refusal, quote/mention submission, ambiguous acknowledgment, reconnect, two authorized rooms on one SDK session and shared account limits |
| Read-only SDK and event validation | Exact IDs and cursors, partial snapshots, TTL and room isolation, current read-state fields, raw historical event preservation |
| Executable regression | Failed reload keeps prior dispatch, schema v1 migration preserves integers, typed state survives restart with room isolation, exact Unicode command and quote output |
| Unix deployment files | Static `systemd-analyze verify` using a staged unit with the local release binary path |
| Decoder, script and addon fuzzing | Nightly AddressSanitizer, 5,000 executions per target without a crash. Decoder coverage includes optional message and event metadata access |
| RustSec | Both lockfiles audited against database `3eebb903ba6c43f60c57dc0e15fa61eef06231d1`. No advisories or warnings after updating `url` to 2.5.9 for RUSTSEC-2026-0592 |

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked
cargo build --workspace --release --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked
cargo check --manifest-path fuzz/Cargo.toml --locked
cargo bench --workspace --all-features --locked
cargo audit
cargo audit --file fuzz/Cargo.lock
```

The x86-64 workspace benchmark covered the local transport, offline dispatch,
allocation counts, bounded history and checkpoint saves. The new 100,000-iteration
microbenchmarks measured about 4.1–5.7 μs for typed MSG plus metadata, 2.4–3.9 μs
for quote and mention construction, and 32–37 ns for a scoped cache lookup.
The idle encrypted peer measured about 3.8 MiB process RSS after five seconds.
These are local measurements. [Performance](performance.md).

On the same host and filesystem, the equivalent 2,000-command baseline and
updated SQLite workloads took 0.198 s and 0.104 s with per-command commits,
and 0.022 s each with `commit_every = 32`. Each run checked the persisted
counter after restart. These single trials are sensitive to host scheduling
and filesystem behavior. [Storage benchmark](performance.md).

KakaoTalk login, media transfer, native OpenChat moderation, an Oracle VM
startup and a 24-hour soak remain unverified. The executable currently has a
single-room durable live runner. Multi-room selection and rate limits are
available as an SDK adapter, and local scheduled events use Rust-owned timers.
The GitHub Actions API returned Forbidden for the native architecture workflow,
so this round has no AArch64 runtime or benchmark result.
[Owner checks and protocol limits](advanced-compatibility.md).

Remaining engineering work includes durable multi-room checkpoints in the
executable, fair per-room admission and queued write deadlines, declarative
CLI timers with a durable admission boundary, and server-role-aware script and
addon capabilities. Media preparation, read-only metadata, Rust-owned
scheduled events and the scoped SDK adapter are usable independently of those
runtime extensions.

## Android tablet and typed messaging — 2026-11-28

Baseline `ff170b4dbb9e8d836ff2132eaefbffaa1092ceca`. Checks ran on
x86-64 GNU/Linux with Rust 1.100.0.

| Check | Result |
| --- | --- |
| Formatting, all-target all-feature Clippy with warnings denied, all-feature rustdoc and locked release build | Passed |
| Locked default workspace tests | 141 passed |
| Locked all-feature workspace tests | 215 passed |
| Isolated `sculk-client/android-auth` feature build | Passed |
| Named profile workflow with local TLS and synthetic GCM peer | Verified route, service name, LOGINLIST fields, one session owner, shutdown, cross-generation message ID and ambiguous WRITE |
| Profile and endpoint checks with private synthetic configuration | Verified default legacy behavior, tablet route requirement, matching profile attestation and unsupported profile failure before authentication |
| Typed messaging, room list and member snapshots | Verified exact large IDs, quote/mention submission, raw metadata, multi-photo alignment, bounded cursor traversal and changed membership rejection |
| Release executable smoke | Initialized a project, checked the script and returned `Pong!` offline |

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked
cargo check -p sculk-client --no-default-features --features android-auth --locked
cargo build --workspace --release --all-features --locked
cargo doc --workspace --all-features --no-deps --locked
cargo bench -p sculk-client --features messaging --bench events --locked
scripts/benchmark-storage.sh target/release/sculk
scripts/benchmark-storage.sh target/release/sculk --trace
```

The loopback event stress test at 32 slots measured roughly 1.24 million
packets/s at 512 text bytes and 0.30 million packets/s at 16 KiB. It intentionally
fills the bounded ring. The executable processed 2,000 offline SQLite counter
commands in 0.090 s with individual commits and 0.022 s with opt-in groups of
32, then verified the persisted counter after restart. The separate
`strace` run counted 8,004 versus 256 `fsync` calls and took 2.963 s versus
0.234 s with tracer overhead. These are single-host observations on the
workspace filesystem. [Performance and durability](performance.md).

KakaoTalk, Oracle service startup, AArch64 performance and 24-hour stability
remain unverified for this revision. The owner procedure and the profile-specific
limitations are recorded in the protocol matrix. [Profiles and evidence](advanced-compatibility.md).

## Phase 5 — 2026-10-26

| Check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | 85 passed; none failed/ignored/filtered |
| `cargo test --workspace --locked` | 23 passed; optional provider/read-only/tool features not enabled |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked` | Passed |
| CLI `--help` | Passed; no network |
| CLI `--dry-run ... --report NEW_PATH` | Completed local validation; private sanitized report, no identity creation/network |
| Read-only source-fixture generator | Executed actual source methods with all sockets intercepted |
| Public reference refresh | Four fetched HEADs unchanged; research.md records exact revisions |
| `git diff --check` | Passed |

All original 73 tests remain. Twelve additions: five CLI tests (strict options,
pin/report sanitization, level-triggered cancellation and two owned-FD input
regressions), two provider audit tests (sensitive-header Debug and expired device
confirmation), and five read-only TLS/mock-session tests. Read-only requests are
byte-compared with actual Agent source-generated contracts; response schemas are
synthetic, never live captures. Int64 IDs remain exact beyond 2^53, and malformed,
duplicate, oversized, mismatched or non-progressing responses fail explicitly.

The input cleanup test accepts EOF or ECONNRESET after cancellation: Unix streams
with unread partial input can legitimately reset when the owned endpoint closes.
It still requires the cancelled future to finish promptly and the descriptor to
be closed; no assertion or old regression was disabled. New input reads are
bounded and do not use an uncancellable Tokio stdin worker.

Audit fixes include earlier password/old-token/provider drops, terminal-only code
display (not stdout/stderr/report), sensitive X-VC headers, absolute HTTP deadlines,
expired-registration termination and supported RustCrypto zeroize features for
key/hash-state cleanup. Memory erasure of all allocator, serialized, TLS or kernel
copies is not claimed. No TLS bypass, alternate hostname, silent downgrade,
forced session replacement or automatic authentication retry was introduced.

The dry-run report was validated as mode 600 and contained only mode/last_stage/
outcome/live_connection_verified=false. The identity path remained absent. No
live account was explicitly supplied/approved, no password/phone approval could
be collected safely in this API session, and **no live authentication or read
against KakaoTalk was attempted**. authentication.md provides the owner workflow.
No new benchmark was run; performance.md retains and qualifies prior measurements.

GitHub upload was explicitly authorized with Phase 5. At the start remote main
was ab89801 and local work was 7a2746a. A fetch and merge-base ancestor check
confirmed remote history is preserved. Upload uses a normal fast-forward push,
never force, and is checked against the remote HEAD after completion. Source
upload is separate from any live-account authorization, visibility change,
package publication or release; none of those latter actions was authorized/run.

---

## Phase 4 — 2026-10-25

| Check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | 73 passed; none failed/ignored/filtered |
| `cargo test --workspace --locked` | 23 passed; opt-in provider/example not enabled |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked` | Passed |
| Auth example `--help` with Cargo feature live | Passed; no account requests |
| Auth example `--check-config` with private synthetic config | Passed; no network or identity creation |
| `cargo bench -p sculk-client --all-features --bench secure_transport --locked` | 208,743 encrypted pairs/s; performance.md |
| Source HTTP-auth fixture generator | Executed with intercepted fetch; no live traffic |
| `cargo metadata --all-features --locked` | Updated dependency license metadata |
| `git diff --check` | Passed |

The 17 added tests comprise 15 provider/storage/integrated HTTP tests plus two
CONNECT-proxy tests. All original 56 tests are retained. Provider tests run real
bounded asynchronous HTTP requests over loopback, with source-backed request
fields and synthetic response fixtures. The production provider has fixed HTTPS
origin, default certificate validation, disabled redirects/retries, bounded bodies
and no public test-origin override. Test-only code replaces its origin/client for
local fixtures; no production TLS downgrade is involved.

The integrated test obtains HTTP credentials with exact account 9007199254740993,
then performs TLS GETCONF and RSA-OAEP/GCM CHECKIN/LOGINLIST, asserts the Int64
value and validates that exact account again. It also changes the assigned server
endpoint and delivers partial packets across real encrypted records. Existing
crypto, malformed-packet, session-expiry and connection-cleanup tests still pass.

New tests cover credentials/status rejection, approval required before any device
request, rejected registration without another login, email/account mismatch,
server/local expiration, refresh token rotation/missing refresh/mismatch/rejection,
response limits/redirects/interrupted bodies, operation drop/cancellation/deadline,
registration poll budgets and expired approval windows, owner-private stable
identity and symlink/mode rejection, proxy denial/cancellation/deadline and no
over-reading of tunneled bytes. Source-generated HTTP fixtures validate form,
JSON, Android headers and X-VC, not live service acceptance.

No live login, challenge, registration, refresh or LOCO connection to KakaoTalk
was authorized or attempted. No credential values were printed. Only help and
check-config were executed in the developer example. The safe owner validation
procedure and exact remaining prerequisites are in authentication.md.

Repository inspection: origin is github.com/kkaemok/Sculk. Remote main and the
starting local work branch were ab89801 (README-only initial commit). All Phases
1–3 implementation files were uncommitted at the start of Phase 4. The requested
local commit records Phases 1–4; the remote remains unchanged because pushing is
not authorized. This explains why GitHub has no implementation despite the local
workspace. No visibility change, package publication or release was performed.

Prior unrun audit/deny/fuzz-campaign/soak/target-hardware limitations still apply.

---

## Phase 3 — 2026-10-25

| Check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | 56 passed, none failed/ignored/filtered |
| `cargo test --workspace --locked` | 23 passed; optional connection/TLS/GCM suites not enabled |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked` | Passed |
| `cargo bench --workspace --all-features --locked` | Packet, GCM, RSA setup, mock transport completed; performance.md |
| Upstream Agent Messenger selected tests (four files) | 34 passed, 0 failed, 102 assertions; offline mocks only |
| Source request/response fixture harness | Executed, portable regeneration rerun, 15 connection tests passed afterward; no live traffic |
| `cargo metadata --all-features --locked` | Refreshed dependency license metadata |
| `git diff --check` | Passed |

The 15 new protocol-connect tests exercise successful TLS GETCONF → RSA/GCM
CHECKIN → RSA/GCM LOGINLIST, advertised server/port selection, malformed Booking,
rejected Checkin, rejected authentication, unexpected response commands,
interrupted connections, expired tokens before dial, overall deadlines,
cancellation during dial/key setup, cleanup after errors, split/coalesced
records/packets, oversized/truncated records, tag failure, empty records,
source-generated request bytes and a separate Node-crypto vector. All original
41 all-feature tests still pass. The existing session lifecycle is reused through
an additive internal factory for an explicitly selected secure LOCO stream.

GETCONF and LOGINLIST byte fixtures come from actual Agent source encoders with
synthetic credentials. Response fixtures are schema-shaped synthetic test inputs,
not live captures. CHECKIN intentionally widens account IDs to Int64; this and
profile/transport selection remain compatibility assumptions. RSA mock servers
assert handshake constants, decrypt OAEP/SHA-1 with their synthetic private key,
and exchange real authenticated AES-GCM records. Known public key import is
validated separately without claiming the pin is current. Fixture provenance and
regeneration instructions are in tests/fixtures/README.md.

The reference tests initially lacked zod; installing its declared major version
resolved that dependency error without changing source/tests. Only selected
upstream tests were executed; neither a whole upstream test pass nor live
registration/login compatibility is claimed. Bun/Node are isolated research-only
tools, and are not required by the Rust workspace tests or client runtime.

The existing fuzz target and audit/deny/soak limitations remain as recorded in
prior phases. No live account was authorized or contacted, no device registered,
no refresh/password request sent, and no package/release published. No secret
values were printed. The remaining blocker is a legitimately acquired current
LOCO credential/profile with approved device verification and trusted endpoint/
key identity. The native initial protocol sequence itself is now offline-tested.

---

## Phase 2 — 2026-10-25

| Check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | 41 passed, none failed/ignored/filtered |
| `cargo test --workspace --locked` | 23 passed; TLS/session/GCM features intentionally absent |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked` | Passed |
| `cargo run -p sculk-basic-client --locked` | Mock PING acknowledgment and clean shutdown |
| `cargo bench --workspace --locked` | Completed; phase-2 samples in performance.md |
| `cargo metadata --all-features --locked` | Updated dependency license metadata |
| `git diff --check` | Passed |

All-feature breakdown: 10 protocol tests, 2 experimental GCM tests, 9 transport
tests, 4 recovery tests, 6 TLS tests and 10 session tests. Two property tests
still execute 512 generated cases each. No live service/account test was run.
The TLS tests generate ephemeral certificates and use rustls over local duplex
streams. The existing plain TCP integration test remains a local mock.

Reviewed 22-byte LE header offsets and BSON type 0 against the unchanged fetched
reference snapshots. Header length limits are checked before reserve/peer-directed
allocation; exact 1 MiB and one-byte-over limits are now exercised. Type 8 remains
explicitly unsupported. GCM remains experimental and independent of chat TLS.

Fixed false cancellation-watch updates and response-deadline checking. Added
regressions for both. Added state-machine tests for accepted/rejected/challenged/
unsupported providers, credential and lease expiry, account mismatch, malformed
and duplicate fields, malformed frames, disconnected peers, authentication
future drop, cancellation and attempt deadlines. Authentication is single-attempt;
only the existing explicitly transient connector retry policy retries.

One TLS test initially dropped the client before the server finished flushing
handshake output, producing BrokenPipe in the test peer. Holding the established
stream through the server handshake fixed the test-lifetime error; certificate
checks and authentication assertions were retained.

No current production credential/device-login provider, live account validation,
coverage-guided fuzz campaign, audit/deny run, soak test or Oracle VM performance
test is claimed. Live login is blocked by absent authorized credentials and an
unverified current device/identity/profile flow. See research.md and compatibility.md.

---

## Phase 1

Validated in the managed Linux environment on 2026-10-24. No live account used.

| Check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | 22 passed; none failed, skipped, ignored or filtered |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked` | Passed |
| `cargo run -p sculk-basic-client --locked` | Mock PING receives matching ID and command, then clean shutdown |
| `cargo bench --workspace --locked` | Completed codec and two-runtime transport workloads; performance.md |
| `cargo check --manifest-path fuzz/Cargo.toml --locked` | Fuzz target compiles |
| `cargo metadata --all-features --locked` | Dependency license metadata recorded in THIRD_PARTY.md |
| `git diff --check` | Passed |

Test breakdown: 9 framing/BSON tests, 2 secure-record tests, 8 transport tests,
3 retry/cancellation tests. Two framing tests each execute 512 generated cases.
Golden PING bytes are synthetic. TCP tests bind loopback and require no external
network. Empty library/main unit-test runners and rustdoc runners are not counted
as tested behavior.

An initial test used a 12-byte command where the test intended to exercise an
11-byte boundary. The codec correctly rejected it; the fixture input was corrected
and the suite rerun. Later checks added duration/capacity guards and cancellation
coverage. No assertions were disabled to obtain a pass.

The fuzz harness compiles, but a coverage-guided fuzz campaign has not been run.
cargo-audit and cargo-deny have not been executed; advisory and full source-license
review remain release prerequisites. Their role and usage are in CONTRIBUTING.md.
No live authentication, event schema, messaging, moderation, or 24-hour stability
claim follows from offline tests. Refer to compatibility.md for blockers.

The complete scripts/cloud-install.sh was executed successfully after initial setup;
its repeat run rebuilt with --locked, passed all 22 tests and ran the mock example.
Cloud install_script and start_skill drafts were saved; saving is not publication.

## Phase 6 — 2026-10-28 (Asia/Seoul)

Restored checkout at confirmed `11c5ab5320ec52d0e64c03d9d94b7a160bad8c91`;
public origin HEAD matches that commit. The environment had no Rust installation;
stable 1.99.1, rustfmt and clippy were installed before changes. The unchanged
all-feature baseline passed **85 tests** before implementation. No prior milestone
was recreated and no existing test/assertion was removed or weakened.

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | **95 passed**, none failed/ignored/filtered |
| `cargo test --workspace --locked` | **23 passed**, none failed/ignored/filtered |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `cargo test -p sculk-client --features messaging --test messaging --locked` | **9 passed**, feature independently verified |
| `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --all-features --no-deps --locked` | Passed |
| `cargo +nightly fuzz run decode -- -max_total_time=30 -rss_limit_mb=512` | **348,708 runs in 31 seconds**, no crash; seeded with binary fixtures including synthetic MSG |
| `git diff --check` | Passed |

The new tests cover exact large IDs, borrowed/raw payload retention, message type
classification, invalid required/optional fields and duplicate keys, unknown and
malformed event preservation, explicit lag from a stalled consumer while requests
still complete, cancellation/drop safety, closure and lease expiry with queued
content. Text tests pin actual source method bytes, local TLS WRITE acknowledgment,
rejection/invalid-response outcomes and ambiguous timeout with exactly one write.
The added CLI test verifies sanitized typed categories; option tests reject listen
in dry-run mode and invalid durations. Existing authentication/TLS/approval guards
remain covered by the full suite.

The local TCP/terminal tests require the execution sandbox's supported network
setting; running without it produced permission errors, then passed unchanged
under that setting, as did the baseline. This grants the local test capability;
no live Kakao destination was contacted. Fixture generation ran pinned source
methods with a replacement no-network connection module; all values are synthetic.
The fuzz result is a short smoke campaign, not comprehensive correctness/security
proof. Fuzz dependencies are separately locked; the root Cargo.lock is unchanged.

Changed implementation/test files: `crates/sculk-client/{Cargo.toml,src/lib.rs,
src/session.rs,src/messaging.rs,tests/messaging.rs}`, `examples/auth-client/{Cargo.toml,
src/main.rs}`, `benches/events.rs`, `fuzz/{Cargo.toml,Cargo.lock,fuzz_targets/decode.rs}`,
and `tests/fixtures/{agent-write-request.bin,node-msg-synthetic.bin,
tools/generate-messaging.cjs,README.md}`. Documentation updates: `README.md`,
`SECURITY.md`, `CHANGELOG.md`, and `docs/{architecture,authentication,compatibility,messaging,
performance,research,verification}.md`.

Live compatibility remains unverified. Environment readiness reports no credential
bindings, no Kakao HTTP grant and no raw TCP destination grants. Owner approval,
legitimate device confirmation, an accepted current profile, independently trusted
key/endpoint identity and permitted routes remain necessary. The owner CLI can
receive counts for a bounded window after LOGINLIST; it cannot send text. No live
authentication/registration/refresh/message, publication, visibility change or
remote push was performed. Completed changes are committed locally only.

The event benchmark completed for capacities 8/16/64/256 and text sizes 1/64 KiB;
all retained/lag counts matched the bounded ring, with performance scope/results
in performance.md. `cargo run -p sculk-auth-client --all-features --locked -- --help`
completed without account/configuration/network operations.

Dependency security: `cargo audit --json` (cargo-audit 0.22.2; database commit
`99670cfc0bc574433034b75876a4b791ccaa2efb`, updated 2026-10-27) exited nonzero
for **one existing advisory**, RUSTSEC-2023-0071 in rsa 0.9.10; no patched release
is listed, and there were no informational warnings. Runtime RSA is public-key
encryption only; private-key decryption is confined to local synthetic test peers.
See SECURITY.md for scope and limitations. No ignore rule, dependency downgrade,
custom cryptography, TLS bypass or test weakening was introduced.

`cargo audit --file fuzz/Cargo.lock --json` passed: zero advisories and no
informational warnings for the separately locked messaging/framing fuzz harness.

## Phase 7 — 2026-10-28 (Asia/Seoul)

Base `6476179206f7e458cd128ad6633a80768e54e3b5`; clean existing checkout preserved.
The unchanged all-feature baseline passed **95 tests before modifications**.
No project recreation, protocol rewrite, dependency upgrade, disabled assertion,
ignored test or weakened security check was used to obtain passing results.

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed; fuzz manifest formatted separately |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | **111 passed**, none failed/ignored/filtered |
| `cargo test --workspace --locked` | **23 passed**, none failed/ignored/filtered |
| `cargo test -p sculk-client --features synchronization --test synchronization --locked` | **7 passed**, isolated optional feature |
| `cargo test -p sculk-client --features checkpoint-file --test checkpoint --locked` | **2 passed**, isolated optional feature |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --all-features --no-deps --locked` | Passed |
| `cargo run -p sculk-auth-client --features live --locked -- --help` | Passed, no account/configuration/network operation |
| `cargo bench -p sculk-client --all-features --bench reliability --bench events --locked` | Completed; parsing, dedup, state, jitter/local TLS lifecycle and isolated total RSS results in performance.md |
| `cargo +nightly fuzz run decode -- -max_total_time=30 -rss_limit_mb=512` | **847,438 runs in 31 seconds**, no crash; framing, MSG/raw-view access and SYNCMSG parsing |
| `cargo audit --json` | Nonzero: one existing RUSTSEC-2023-0071/rsa 0.9.10 advisory; no patched version listed, no warnings/suppressions |
| `cargo audit --file fuzz/Cargo.lock --json` | Passed: zero advisories/warnings |
| `git diff --check` | Passed |

New behavioral coverage includes same-ID duplicates/conflicting records, equal
message timestamps with distinct large Int64 IDs, out-of-order history and live
messages, genuine server-returned previously unprocessed logs, predecessor gaps,
truncation/minimum history, unsupported schemas, wrong-room/range/type/duplicate-key
corruption, empty nonprogressing pages and incomplete upper anchors. Processing
tests exercise ordered acknowledgment, store failure, cancellation and partial
restart without advancing the last safe checkpoint prematurely. Bounded recent-ID
expiry returns OlderUntracked rather than falsely dropping a message as duplicate.

Local TLS integration covers subscription before catch-up, live/history overlap,
unknown packets, slow consumers and explicit queue overflow, partial sync interrupted
by disconnection, bounded transient reconnect, rejection/verification/policy/ambiguous
login timeout as terminal, cancelled attempts with dropped guards, shutdown with an
unanswered request, expiry intervention and a source-backed PING. Explicit shutdown
initially exposed missing TLS close_notify; the driver now performs bounded,
cancellable graceful close only for explicit disconnect. Failed-write/abort paths
still drop without an implicit flush/replay. Assertions were retained.

Checkpoint-file tests exercise exclusive single writer, exact large-ID reopening,
0600 file modes, CAS/backward-boundary rejection, corrupt/unsafe/symlink/stale-file
refusal and lock cleanup after failed open. Disk checkpoints do not transact with
application side effects. Crash durability after fsync failure/host power loss,
long-duration leak/soak tests and exactly-once effects are not claimed.

The receive-one CLI tests verify live-only/mutually exclusive flags and selected
room/timestamp validation using synthetic messages. The procedure in authentication.md
requires account consent, separate test-room consent and legitimate phone approval
when needed. Reports contain only static labels/booleans. No message body, personal
identifier, account secret, live login, registration, refresh, message send, read
mark or moderation operation was exercised against KakaoTalk.

Research refreshed Agent Messenger/node-kakao unchanged HEADs, executed the actual
source syncMessages builder with a no-network replacement, and reviewed documented
SYNCMSG/minLogId/isOK and CHATINFO watermark behavior. Replies are explicitly
synthetic. Numerical IDs are not assumed contiguous; timestamps are not keys.
A completed bounded server window is not global, lossless control-event replay.

Security review confirms RSA private-key operations occur only in synthetic test
peers (including cfg(test)-gated auth/tests.rs). Production ServerKey parses a
public key and encrypts; normal AES-GCM decryption is not RSA private-key decryption.
The RustSec database is `99670cfc0bc574433034b75876a4b791ccaa2efb` (updated
2026-10-27), as in Phase 6. Root/fuzz lockfiles and runtime dependency versions did
not change. No advisory ignore, custom cryptography or certificate bypass was added.

Live readiness: the **software procedure is prepared and offline-tested**, but this
environment is **not ready for a live account test**. It has no configured account
credentials/approval, owner-selected verified server key/profile configuration or
Kakao HTTP/raw-TCP grants. The enforced network snapshot contains no Kakao HTTP
destination and raw TCP domains/IP ranges are empty. Acceptance of the researched
Android endpoints/profile, legitimate device approval, public-key identity, actual
transport selection, token lease and server-assigned endpoint schemas remain live
compatibility blockers. No secrets were requested in chat or inferred from fixtures.

The next smallest milestone is one owner-observed selected-room login/receive-only
run. After its sanitized metadata evidence, validate a bounded read-only history
window and one controlled connection-loss/reconnect with acknowledgment/dedup checks
before relying on recovery for a moderation consumer. Live sends and moderation
remain separately unauthorized/unsupported; no WRITE retry was introduced.

Completed work is committed locally only. Phase 6's earlier push authorization was
for that delivered phase; no Phase 7 remote push, release, crate publication or
repository visibility change was performed.

Changed files:

- `CHANGELOG.md`

- `README.md`

- `SECURITY.md`

- `benches/events.rs`

- `benches/reliability.rs`

- `crates/sculk-client/Cargo.toml`

- `crates/sculk-client/src/checkpoint.rs`

- `crates/sculk-client/src/connect.rs`

- `crates/sculk-client/src/lib.rs`

- `crates/sculk-client/src/managed.rs`

- `crates/sculk-client/src/messaging.rs`

- `crates/sculk-client/src/synchronization.rs`

- `crates/sculk-client/tests/checkpoint.rs`

- `crates/sculk-client/tests/managed.rs`

- `crates/sculk-client/tests/synchronization.rs`

- `docs/architecture.md`

- `docs/authentication.md`

- `docs/compatibility.md`

- `docs/messaging.md`

- `docs/performance.md`

- `docs/recovery.md`

- `docs/research.md`

- `docs/verification.md`

- `examples/auth-client/src/main.rs`

- `fuzz/Cargo.toml`

- `fuzz/fuzz_targets/decode.rs`

- `tests/fixtures/README.md`

- `tests/fixtures/agent-syncmsg-request.bin`

- `tests/fixtures/node-syncmsg-synthetic.bin`

- `tests/fixtures/tools/generate-messaging.cjs`

## Phase 8 — 2026-10-29 (Asia/Seoul)

Actual baseline: **`3d0325e4b3d692666654234c2ce06dc48586e93e`**, recovered locally.
The unchanged all-feature suite passed **111 tests before modifications**. GitHub
main was confirmed at `6476179206f7e458cd128ad6633a80768e54e3b5`; Phase 7 was not
reconstructed or presumed to exist remotely. Existing work/history was preserved.

**The first real-world compatibility milestone was not established.** No real
service/account operation was attempted. Current environment observations were
ready/current with enforced restricted networking, zero configured credential/runtime
bindings, no Kakao HTTP grant and an empty raw-TCP grant list. There is also no
owner-approved account/room interactive test session or owner-private configuration with independently verified
public-key/profile settings. These are prerequisites, not observed server
rejections. No credential values/files were searched or printed.

| Actual live stage | Result |
|---|---|
| HTTPS authentication / legitimate device confirmation | Not attempted |
| GETCONF | Not attempted |
| CHECKIN | Not attempted |
| Account-bound LOGINLIST | Not attempted |
| Selected-room CHATINFO | Not attempted |
| Controlled MSG reception | Not attempted |
| Live-session shutdown | Not attempted |

No server authentication/protocol compatibility failure or success was observed.
Native mock TLS, source fixtures and synthetic dry-run inputs remain offline
validation. The exact owner execution procedure and report semantics are in
authentication.md; no password/token should be pasted into chat or committed.

| Offline check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | Passed |
| `cargo test --workspace --all-features --locked` | **122 passed**, none failed/ignored/filtered |
| `cargo test --workspace --locked` | **25 passed**, none failed/ignored/filtered |
| `cargo test -p sculk-client --features checkpoint-file --test checkpoint --test checkpoint_crash --locked` | **4 passed**, optional checksum feature independently verified |
| `cargo build --workspace --release --all-features --locked` | Passed |
| `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --all-features --no-deps --locked` | Passed |
| Owner CLI `--help` | Passed, with the standalone live compile feature; no live mode invoked |
| Full CLI synthetic `--dry-run` + new report, correct local fixture pin | Exit 0; configuration/key true, all live milestones false, no identity created, report mode 0600 |
| Full CLI synthetic `--dry-run` + new report, wrong local fixture pin | Exit 1 at server-key; configuration true/key false, all live milestones false, no identity created |
| `cargo +nightly fuzz run decode -- -max_total_time=30 -rss_limit_mb=512` | **971,965 runs in 31 seconds**, no crash; existing framing/MSG/SYNCMSG target |
| `cargo audit --json` | Nonzero: one existing RUSTSEC-2023-0071/rsa 0.9.10 advisory, no patched release listed; no suppressions/warnings |
| `cargo audit --file fuzz/Cargo.lock --json` | Passed: zero advisories/warnings |
| Operational/event/reliability release benchmarks | Completed; actual scope and measurements in performance.md |
| `git diff --check` | Passed |

The concrete validation changes add typed fixed stages, independent milestone bits,
known numeric error statuses and sanitized dial categories. The CLI now queries the
selected room before READY and uses checked local shutdown; HTTP auth/LOGINLIST/
message/close success cannot substitute for one another. Error-source strings and
raw HTTP/BSON are not formatted. Local explanations are statically defined strings.
Configuration bytes are released/zeroized earlier. No generic recovery/validation
framework or automatic retry workflow was introduced.

Native local TLS tests cover CHATINFO-before-MSG with exact Int64 room binding,
wrong-room/rejected replies, cancelled query and receive timeout without false message
success. Milestone tests ensure HTTP success cannot imply LOCO/login/reception.
Unicode text, combining marks and raw JSON attachments round-trip; invalid UTF-8
fails packet validation. Existing unknown types/events, lag, ordering, duplicates,
checkpoint boundaries, rejected reconnect and WRITE-ambiguity regressions remain.
New shutdown tests distinguish local success, transport error, timeout and an already
lost connection, with no sensitive source text in errors. Legacy disconnect APIs
remain available; the CLI uses the checked result.

One real persistence gap was fixed: a syntactically valid digit corruption could
alter the version-1 cursor unnoticed. Version 2 adds canonical SHA-256 integrity
while retaining the 128-byte bound and private atomic writer. Old unprotected files
fail closed and require independently verified migration; no old user state was
modified or silently upgraded. A subprocess test exits without destructors at four
processing/commit boundaries and confirms replay/commit/orphan behavior after restart.
The orphan-temp case is explicitly simulated using real-writer bytes; no power-loss
injection or exactly-once processing claim is made. No existing test was weakened.

The SHA-256 dependency already existed; no resolved package version was upgraded.
Cargo.lock changes only add already-resolved development dependencies for the owner
CLI's local TLS tests. The rustix CPU-clock feature is dev-only. Security audit uses
database `40f5be6fb12ed93fc591bf4ab23b7d793b3f2239`, updated 2026-10-28. Reviewed
runtime RSA remains public-key encryption only; private-key decrypt is test-only.
The existing advisory remains documented and unsuppressed.

Reference refresh: Agent Messenger advanced to `e58739d80305d5e8ddf72e9aad085c2069f4fd3c`
but its KakaoTalk source tree is unchanged. node-kakao, openkakao-cli and KiwiTalk
remain at their recorded snapshots. No new live acceptance evidence was found.

Performance samples include isolated local TLS idle/1-Hz traffic RSS/whole-process
CPU, sync-page/tracker residency, tmpfs checkpoint I/O, event capacities 8/16/32 and
local reconnect setup overhead. They do not measure a real account, Oracle hardware,
physical storage durability, long-term idle/CPU behavior or production stability.

The smallest next milestone is an owner-prepared private configuration, verified
key/profile, explicit account/room approval and permitted route, followed by one
trusted-terminal `--receive-one 60` run. Record each real milestone separately and
stop at the first rejection/failure; do not retry rejected auth, rotate identities,
change certificate checks or infer compatibility from synthetic success.

Finished work is committed locally only. No push, force-push, package publication,
release, repository-visibility change, live send or moderation operation was performed.

Changed files:

- `CHANGELOG.md`

- `Cargo.lock`

- `README.md`

- `SECURITY.md`

- `benches/operational.rs`

- `crates/sculk-client/Cargo.toml`

- `crates/sculk-client/src/checkpoint.rs`

- `crates/sculk-client/src/lib.rs`

- `crates/sculk-client/src/session.rs`

- `crates/sculk-client/tests/checkpoint.rs`

- `crates/sculk-client/tests/checkpoint_crash.rs`

- `crates/sculk-client/tests/messaging.rs`

- `crates/sculk-client/tests/shutdown.rs`

- `docs/authentication.md`

- `docs/compatibility.md`

- `docs/performance.md`

- `docs/recovery.md`

- `docs/research.md`

- `docs/verification.md`

- `examples/auth-client/Cargo.toml`

- `examples/auth-client/src/diagnostics.rs`

- `examples/auth-client/src/main.rs`

- `examples/auth-client/src/validation.rs`

## Phase 9 — bot framework (2026-10-29)

Verified local commits `2cead9f` and `3d0325e` before work. Baseline all-feature
workspace tests: **122 passed**. No previously completed protocol/authentication,
message/history, crypto or recovery component was replaced.

Final checks (locked dependencies):

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| Strict workspace Clippy, all targets/all features | Passed |
| `cargo test --workspace --all-features --locked` | **141 passed** including one API doctest |
| `cargo test --workspace --locked` | **80 passed** including one API doctest |
| `cargo test -p sculk-client --no-default-features --locked` | **15 passed** |
| Release workspace build, all features | Passed |
| Warnings-denied workspace rustdoc, all features | Passed |
| Offline `sculk-basic-bot` executable | Two mock replies, two commands, clean drain/cleanup |
| Synthetic dispatch/command benchmark | Completed; [measurements](performance.md) |
| Existing fuzz target, locked `cargo check` | Passed (no Phase 9 fuzz campaign) |

The bot adds 18 integration tests under all features (16 under default features)
and one executable API doctest. Coverage includes exact prefixes, aliases/case,
quoted Unicode arguments and limits, defaults/grants/denials/room scope, atomic
registration, concurrent producers, global/per-room FIFO, duplicate IDs, unknown
commands/packets, malformed MSG, lag/sync/state notifications, slow handlers,
overflow, returned errors, cancellation before run and after EOF, dropping an
active run, oversized events, explicit mock receipts and cleanup timeout/failure.
The optional managed adapter has both an inactive-manager test and a local TLS
message/connection-loss integration test. The latter uses synthetic provider
success and is **not live authentication or LOCO compatibility evidence**.

The new bot dependency enables messaging/synchronization in workspace default
feature unification. Consequently the default workspace now exercises additional
client feature tests. An existing read-only test imported `bytes` only made
available by the unrelated protocol-connect feature; changing that import to the
already-required `tokio_util::bytes` re-export fixes isolated feature compilation
without changing assertions. Client-only no-feature coverage remains intact.

New files: `crates/sculk-bot/{Cargo.toml,src/lib.rs,src/runtime.rs,src/command.rs,
src/permissions.rs,src/source.rs,tests/framework.rs,benches/dispatch.rs}`,
`examples/basic-bot/{Cargo.toml,src/main.rs}` and `docs/bot.md`.
Updated workspace manifest/lock, managed-client room/state observations and checked
shutdown, read-only test import, CI example execution, README, architecture,
compatibility, performance, verification and changelog. Registry package versions
were not upgraded; the lock adds only workspace package/dependency records.

No Phase 9 live account/network validation, WRITE, registration, moderation,
checkpoint auto-commit, package publication or release was performed. No new
cryptography or advisory suppression was added; Phase 8's RSA advisory/exposure
assessment remains applicable. No bot command/history replay or implicit reconnect
is performed. Live compatibility blockers remain as documented in Phase 8. Work is
committed locally; pushing requires separate explicit authorization.

## Phase 10 — compiled scripting (2026-10-30)

Verified local Phase 9 `1e2bf0d` and its Phase 8/7 ancestry before editing. The
pre-change all-feature baseline passed **141 tests**. Existing client/protocol,
message/history, authentication and recovery code was preserved.

| Final check | Result |
|---|---|
| Workspace and separate fuzz formatting checks | Passed |
| Strict Clippy, workspace/all targets/all features | Passed |
| Workspace all-feature tests, locked | **165 passed**, including two API doctests |
| Workspace default-feature tests, locked | **104 passed**, including two API doctests |
| Release workspace build, all features | Passed |
| Warnings-denied workspace rustdoc, all features | Passed |
| Offline `sculk-script-bot` | Five synthetic messages/replies, four commands, no failures, clean local cleanup |
| Existing decode and new script fuzz targets, locked cargo check | Passed |
| New compiler/install fuzz target, final campaign | **353,859 runs / 31 seconds**, 512 MB cap, no crash |
| Native/script latency, allocation and idle-memory benchmark | Completed; see performance record |

The new crate has 21 integration tests plus an executable public API doctest;
sculk-bot adds two focused prefix tests. Coverage includes identical extension
semantics, file size/UTF-8 rejection, comments/indentation, escaped Unicode,
nested conditions/scopes/types, exact Int64 extrema, every requested prefix form,
longest-prefix matching, alias conflicts, explicit/global/command precedence,
prefixless opt-in, argument-parser reuse, missing arguments, compiled interpolation,
argument content remaining data, local isolation across concurrent bots, existing
permissions, unknown/lifecycle notifications, step/output/deadline exhaustion,
cancellation, outbound failure isolation/no retry and graceful source shutdown.
Synthetic fixtures and mock receipts are explicitly labelled. Fuzzing exercises
bounded UTF-8 source compilation and installation, not account/network operations;
it is not proof that every possible script or runtime schedule is correct.

Implementation inventory:

- New `crates/sculk-script`: Cargo manifest, lexer, parser, typed AST, compiler,
  bounded runtime, public API, integration tests and native/script benchmark.
- New `examples/script-bot`: executable manifest/source and two actual script files,
  `hello.sculk` and `commands.sc`.
- Existing `sculk-bot`: additive command prefix overrides, bounded byte trie,
  Unicode name/case support, explicit prefixless opt-in and prefix tests. Existing
  dispatcher, argument grammar, permission and lifecycle implementations remain.
- Root workspace/lock, standalone fuzz manifest/lock and compiler fuzz target, CI
  example execution, README, changelog, architecture, compatibility, verification,
  performance, bot API documentation and new `docs/scripting.md`.

Only new registry dependency: `stats_alloc 0.1.10`, for benchmark/dev allocation
instrumentation. No registry package version was upgraded. No heavyweight VM,
database, new protocol/auth dependency or advisory suppression was introduced.
Existing RUSTSEC-2023-0071 exposure/mitigation documentation remains applicable.

Scripts have no I/O, environment, credentials or arbitrary native-call syntax.
The synchronous host loader explicitly chooses bounded startup files; it is not
an untrusted-path service. Runtime errors contain safe metadata, while source
excerpts require explicit host opt-in. No real KakaoTalk login, WRITE, moderation,
crates publication or release occurred. Changes are committed locally; pushing
requires separate authorization.

## Phase 11 — typed native registry (2026-10-30)

Verified baseline `ae08112`; all **165 pre-change tests passed** before modification.
No low-level protocol, authentication, messaging, synchronization/recovery or bot
implementation was replaced. Phase 10 syntax/extension/prefix/permission behavior
continues through the same compiler/executor and bot dispatch.

| Check | Outcome |
|---|---|
| Workspace and standalone fuzz formatting | Passed |
| Strict workspace Clippy, all targets/features | Passed |
| Locked all-feature workspace tests | **186 passed**, including three API doctests |
| Locked default workspace tests | **125 passed**, including three API doctests |
| Release build, all features | Passed |
| Warnings-denied rustdoc, all features | Passed |
| Offline `sculk-addon-bot` | Synthetic score 42, explicit mock reply, no failures, clean cleanup |
| Decode/script/addon fuzz targets, locked cargo check | Passed |
| Compiler with static addons fuzz campaign | **280,715 runs / 31 s**, no crash, 512-MB cap |
| Registration/compiler fuzz final campaign | **388,911 runs / 31 s**, no crash, 512-MB cap |
| Native/builtin/addon benchmark | Completed; measurements in performance.md |

The 20 addon integration tests cover validated metadata/no compile-time callback
execution, duplicates/ambiguity/builtin conflicts, parameter/result types and
locations, capabilities and undeclared-facility rejection, exact Int64 identity,
repeated declared costs, actual facility costs, ignored-budget-error latching,
cooperative work/overflow, output limits, async cancellation/deadline/drop, revoked
retained contexts, unknown-delivery send cancellation/no replay, returned-error
isolation, native reply counters, Unicode/both extensions, bounded registration
and used/unused implementation retention. The public API adds a compiling Rust
example. All Phase 1–10 regressions remain. Fuzzing tests compilation/registration,
not arbitrary trusted Rust behavior, every async schedule or native-code sandboxing.

Changed files: sculk-script's new addon/context modules, AST/compiler/parser/runtime
integration and public primitive types, addon tests/benchmark; new examples/addon-bot
with its actual `.sculk` script; existing script fuzz target plus registration fuzz
manifest/target; workspace/example lock records and CI execution; README, changelog,
architecture, compatibility, scripting, security, verification, performance and new
docs/addons.md. No new registry dependency or package version upgrade was needed.

Native grants constrain the restricted Sculk API, not native Rust itself. There is
no credential/raw stream/filesystem/HTTP/session accessor, dynamic loading, new
connection owner, background task, database or VM. Positive declared cost does not
replace runtime budgets/timeouts or author cooperation. No live KakaoTalk account
operation/WRITE/moderation, publication, release or advisory suppression occurred.
Existing RSA advisory assessment and live owner/key/profile/network blockers remain.
Changes are committed locally; pushing requires separate authorization.

## Initial executable and authenticated SDK validation

The starting checkout and origin/main both resolved to
83337e2409e053603ea63df4b862a906d8233228. Changes are on the local work branch.
The checkpoint data format and explicit v1 migration boundaries are unchanged.

### What the integration covers

- sculk-client adds DirectTcp, Session::send_text, Session::text_sender,
  Message::quote, Session::room_open_link and Session::open_link_info.
  Direct TCP checks the same endpoint policy as HTTP CONNECT. Historical basic
  WRITE requires correlated room-bound evidence and preserves rejection,
  non-submission and ambiguous delivery. OpenChat link IDs have a distinct type.
- sculk-bot adds SessionSource, SessionOutbound, room prefix overrides and
  reusable compiled dispatch for independent finite sources. The session
  adapter validates the selected room, filters typed messages to it and
  rate-limits its text attempts. Mock and peer acknowledgment receipts remain
  distinct.
- sculk-script adds typed functions, return and void calls, checked arithmetic,
  else if, repeat and while, bounded scalar collections, shared counters and
  cancellable handler waits. Functions share the script's existing step,
  deadline and addon meter. Public Type and Value gain variants for
  collections. Downstream exhaustive matches can add those cases.
- apps/sculk adds configuration, installation, compile/list checks, interactive
  offline dispatch, atomic reload, local permissions and optional private
  versioned SQLite counters. The owner-validation feature uses the existing
  authentication implementation and adds a CLI entry point to its probe.
  [Runtime](runtime.md) · [Scripting](scripting.md).
- Synthetic tests exercise the shipped starter script through actual local
  rustls, selected-room CHATINFO, incoming MSG, the existing command parser,
  compiled execution and correlated WRITE. Separate executable tests cover
  reload rollback, both script extensions, permissions, and counters after
  restart, including failure on corruption.

### Live verification and work remaining

No KakaoTalk request was made as part of these checks. Owner tests require a
legitimately authorized account, accepted device profile, trusted key and
approved routes. Begin with the local dry run, then verify authentication and
room access, then receive one controlled message. Confirm the room and message
separately before the single explicit send. The report records which stages
succeeded. [Owner procedure](authentication.md).

1. Validate the current profile and secure route, then validate the WRITE receipt
   contract against the real service. References differ between PC and tablet.
2. After live validation, integrate lease renewal, recovery and checkpoint
   handling into a supervised process. Continuous live CLI operation, managed
   credential persistence, systemd deployment, AArch64 and a 24-hour Oracle
   Cloud soak remain outstanding.
3. Verify schemas and room roles for membership and moderation. A native
   departed-member ban insertion is unsupported. Outbound quotes, mentions,
   media, reactions, edits and additional live room events still need profile
   and protocol validation.
4. Extend the offline command and state surface. Named positional script
   arguments are currently text, delayed effects run within the active
   handler, and durable script state is limited to integer counters.
   [Protocol capability matrix](compatibility.md).

### Verification results

| Check | Result |
|---|---|
| Locked default workspace tests | 136 tests and doctests passed |
| Locked all-feature workspace tests | 198 tests and doctests passed |
| Formatting, strict Clippy, warnings-denied rustdoc | Passed |
| Locked all-feature release build and local install | Passed on x86-64 GNU/Linux with Rust 1.100.0. The installed binary initialized a workspace, checked and listed its script, and produced mock replies for ping, a quoted name and a Unicode greeting. |
| Workspace benchmarks, release console and checkpoint workloads | Passed. [Measurements](performance.md) |
| Locked fuzz workspace check | Passed |
| Nightly AddressSanitizer and coverage-guided fuzzing | Decoder 15,000 runs, script parser 5,362 runs, addon parser 103,216 runs. No crashes or sanitizer reports in these samples. |
| Root and fuzz dependency audits | No findings with cargo-audit 0.23.0 and advisory database 55e1c3dfbd834237a05bbbf7b50ba3b5be27b662. [Dependency review](../SECURITY.md) |

The fuzz campaigns used repository synthetic packet and script seeds. The
workspace tests include the existing synthetic HTTP-to-LOCO integration and
local fixtures, including the RSA/AES handshake with the updated RSA library.
The command example uses a mock adapter in its offline console run. The local
TLS integration verifies the real SDK's request and acknowledgment path using
a synthetic grant and peer.

## Live executable, recovery and Ubuntu follow-up

Started from the six-commit work branch at
33dd3dc208b2de3b7cbc4712616bf5fa14191b42. The follow-up uses the existing
transport, authentication, bot dispatcher, compiler and checkpoint formats.

| Check | Outcome |
|---|---|
| Locked default workspace tests | 137 tests and doctests passed |
| Locked all-feature workspace tests | 207 tests and doctests passed |
| Formatting, strict Clippy, warnings-denied rustdoc | Passed |
| Locked all-feature release build | Passed on x86-64 GNU/Linux, Rust 1.100.0 |
| Locked fuzz workspace build check | Passed |
| Root dependency audit | No findings with the recorded RustSec snapshot |
| Systemd syntax | Passed with the local release path substituted for the installation path |
| Storage profiling, 2,000 changes | 3.406 s and 8,004 fsync calls per-event versus 0.145 s and 256 calls with opt-in groups of 32 |

The new tests drive the executable's live runner over real loopback TCP and
certificate-checked local TLS, with fixture GETCONF, CHECKIN, LOGINLIST,
CHATINFO, MSG and WRITE. They also exercise authenticated reconnection from a
durable empty-room checkpoint, source-shaped SYNCMSG history, overlapping
live duplicates, acknowledged echo suppression, rejected or cancelled
ownership, credential expiry, and ambiguous WRITE on a disconnect or
handler timeout. An unreported write attempt survives a process restart in
the separate attempt store, and an older peer watermark blocks dispatch.
Piped command validation stops at operator authorization. The route-only
preflight test transmits no login or LOCO data. Storage tests verify that a
hard stop loses only the pending group and that clean EOF saves the remainder.

No KakaoTalk account operation, Oracle VM service start, AArch64 run or 24-hour
soak was performed. Exact live blockers are authorized account access, a
currently accepted source profile, trusted key and route, and compatible
room watermark, predecessor, history and WRITE acknowledgment evidence.
The runner requires an owner-authorized start when credentials expire.
Historical commands are intentionally suppressed during reconciliation.
[Owner checks](authentication.md) · [Ubuntu setup](ubuntu.md) ·
[Recovery boundary](recovery.md).

~~~sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked
cargo build --workspace --release --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked
cargo check --manifest-path fuzz/Cargo.toml --locked
TMPDIR=/path/on/target/volume scripts/benchmark-storage.sh target/release/sculk
~~~

## v0.4.0 runtime, moderation, and HTTP addon verification

The release candidate built from the v0.3.1 line passed 182 default workspace
tests and 325 all-feature workspace tests. Formatting, strict Clippy, the
all-feature release build, Rustdoc with warnings as errors, and the fuzz
workspace compile check also passed on Linux x86-64.

Local encrypted peers exercised handler failure isolation, the
`/정보 깨목 • kkaemok` regression, uncertain WRITE acknowledgment and
disconnect recovery, checkpoint persistence, deduplicated notices, and
native moderation request and response schemas. The HTTP addon test used a
loopback server to reject a TLS request and verified that dispatch continued.
The browser workspace and authentication flows passed in Chromium, and both
account status commands passed through the Egg-compatible Debian container's
stdin. The documented new scripting examples passed `sculk script check`.

These tests used synthetic data and made no real KakaoTalk requests. The
external evidence and unsupported voice and administrator operations are
documented in the research notes. [Research](research.md)
