# Compatibility matrix

## Live runner status

The executable can run the exact owner-approved profile and room through
managed recovery and durable checkpoints. Local TLS peers verify source-shaped
GETCONF, CHECKIN, LOGINLIST, CHATINFO, SYNCMSG, MSG and WRITE paths and
generation changes. The real service's profile, watermark and predecessor
behavior still require owner validation. [Runtime](runtime.md) ·
[Owner checks](authentication.md) · [Protocol profiles and evidence](advanced-compatibility.md).

## Current implementation

The Sculk executable runs compiled script bots offline, including room
prefixes, local permissions, reload and SQLite counters. Its optional owner
probe shares the SDK's authenticated client. Current server compatibility is
unverified. The table below records implementation and evidence separately.

| Operation | Request / response or push subset | Profile and transport | Evidence and status |
|---|---|---|---|
| GETCONF | Device metadata → Checkin host/port candidates | Historical Agent-style Booking over verified TLS | Offline integration; [source and schemas](research.md) |
| CHECKIN | Account and profile metadata → assigned host and port | Explicit caller-provided TLS or pinned RSA/GCM route | Offline integration; [source and schemas](research.md) |
| LOGINLIST | Authorized token, UUID and profile → status and exact account identity | Pinned GCM for Android legacy and verified TLS for Android tablet | Offline integration. [Source and schemas](advanced-compatibility.md) |
| PING | Empty BSON → correlated acknowledgment | Caller-managed connected session | Offline recovery test; [recovery](recovery.md) |
| MSG | Push with chatId and chatLog fields logId, authorId, type, sendAt and optional message/attachment | Historical Agent/node session schemas | Offline tested; malformed and unknown pushes preserved. [Messaging](messaging.md) |
| WRITE | Text and optional quote/mention extras → correlated logId with optional room and time echoes | Historical and tablet WRITE profiles | Offline local acknowledgment and ambiguous-delivery tests. [References](advanced-compatibility.md) |
| LCHATLIST | Cursor and ID arrays → chatDatas, eof and cursor | Connected session | Offline one-page and bounded multi-page queries. [Research](advanced-compatibility.md) |
| CHATINFO | chatId → chatInfo, echoed chatId, optional type/count/metas or li | Historical connected session | Offline room checks and link association. [Agent source](https://github.com/agent-messenger/agent-messenger/blob/abc81f9873da06ab13503e5124c68fde036c0e9b/src/platforms/kakaotalk/client.ts) |
| GETMEM | chatId → members and token | Connected session | Offline single read and double-observed read-only snapshot. [Research](advanced-compatibility.md) |
| INFOLINK | lis with one exact link ID → ols with li, ln and optional lt | Historical Agent and node connected session | Offline link lookup; IDs must match. [node schema](https://github.com/storycraft/node-kakao/blob/8512e4699e2cd4c26516b80d38b57b2f85a6cc8a/src/packet/struct/openlink.ts) |
| SYNCMSG | chatId, cur, cnt, max → bounded chatLogs, isOK and optional minLogId | Historical connected session | Offline history and gap recovery. [Recovery](recovery.md) |
| NEWMEM / DELMEM | Upstream interprets chatId and chatLog.authorId | Reported by Agent; OpenChat identity and voluntary-leave semantics need corroboration | Unknown raw pushes. [Agent listener](https://github.com/agent-messenger/agent-messenger/blob/abc81f9873da06ab13503e5124c68fde036c0e9b/src/platforms/kakaotalk/listener.ts) |
| KICKMEM / KLSYNC / KLDELITEM | Native kick, link ban-list read and removal by scoped ID | NodeKakao and Agent Messenger | SDK and script paths are offline verified. KICKMEM accepts an exact room member ID without requiring current membership. [References](research.md#native-moderation-wire-refresh) |
| REWRITE / DELETEMSG / MODIFYMSG | OpenChat hide, delete own message and edit own plain text | NodeKakao, KakaoForge and Mooo | Native mutations offline verified. Administrator deletion as an outbound mutation is unverified. [Messaging](messaging.md) |
| SYNCDLMSG / SYNCREWR / SYNCMODMSG / SYNCMEMT | Validated live notice envelopes | NodeKakao, KiwiTalk and contemporary wire fixtures | Typed events offline verified. Historical Live Talk decoding is optional. Modern Voice Rooms remain research-only. [References](research.md#modern-openchat-voice-rooms) |

## Phase 11 addon status (2026-10-30)

Typed statically linked Rust addons are **offline tested** with the shared compiler,
bot callbacks, prefix/argument/permission system and both file extensions. Syntax
resolves before execution; event aliases only filter existing bot kinds. Synthetic
reputation scores and local predicates are not KakaoTalk roles or new server events.
Capability grants restrict Sculk facilities but do not sandbox native Rust.
No dynamic loading, live outbound adapter, account operation or new live evidence
was added. Existing owner/key/profile/network blockers remain. [Limits/trust](addons.md).

## Phase 10 scripting status (2026-10-30)

`sculk-script` and `sculk-script-bot` are **offline tested**. Both supported file
extensions compile into the same bounded runtime, registering native bot callbacks
for events, commands, aliases, permissions, conditions, locals and reply effects.
The shared bot prefix matcher supports the requested punctuation and Unicode/string
prefixes, including meaningful whitespace. No raw client or credential access is
exposed to scripts. Prefixes per room and custom addon syntax remain future work.

This is language/framework compatibility, with synthetic events and explicit mock
receipts. No new live KakaoTalk compatibility, authentication, WRITE or moderation
claim follows. Existing owner-account/key/profile/network blockers remain; no
account operation was attempted. [Implemented syntax and restrictions](scripting.md).

## Phase 9 framework status (2026-10-29)

`sculk-bot` and `sculk-basic-bot` are **offline tested**: commands, permissions,
quoted arguments, bounded queues, ordering, cancellation and event forwarding.
The optional managed adapter also runs against actual local TLS with a synthetic
grant. This supplies no new KakaoTalk compatibility evidence. Unknown/malformed
events remain preserved; no join/leave/kick/moderation schema is invented.
No built-in live WRITE adapter, account operation or live test was added. Phase 8
authorization/key/profile/network blockers remain. See [bot limitations](bot.md).

No live KakaoTalk test has been performed. All passing tests are offline.

| Capability | Implemented | Offline tested | Live tested | Status |
|---|---|---|---|---|
| Historical LOCO header / BSON | Yes | Golden bytes, properties, invalid/fragmented frames | No | Experimental wire compatibility |
| GCM type-3 records / RSA type-16 setup | Optional | NIST + Node vectors, RSA decrypting mock servers, record fragmentation/tag failures | No | Experimental source-profile transport; caller-trusted key required |
| Async stream transport | Direct TCP and HTTP CONNECT | Local TCP with DNS, allowlist and cancellation, plus local CONNECT | No | Explicit route with no automatic fallback |
| Correlation / deadlines / shutdown | Yes | Out of order, cancellation, failure, overload | No | Offline verified |
| Bounded raw packet events | Yes | Ordering through driver, explicit lag | No | Diagnostic only |
| Connector retry policy | Yes | Transient/permanent failure, finite retry, cancellation | No | Provider must establish secure session |
| Standard TLS over supplied byte stream | Optional | Real local TLS; trust, hostname, expiry, timeout, cancellation | No | Infrastructure verified; server identity compatibility unverified |
| Provider-driven authentication lifecycle | Optional | Accepted/rejected/expired/cancelled/interrupted/invalid | No | Offline lifecycle only; explicit provider required |
| LOGINLIST reply subset parser | Optional | Status, identity binding, missing/duplicate/malformed fields | No | Experimental historical schema |
| GETCONF discovery + CHECKIN assignment | Optional | Source-shaped TLS/GCM integration, strict endpoint/status parsing | No | Experimental source-compatible sequence; no hidden fallbacks |
| LOGINLIST request construction | Optional | Exact Agent source-generated bytes for synthetic initial profile | No | Studied schema; provider-consistent metadata required |
| Complete Booking → Checkin → Login sequence | Optional | TLS Booking + RSA/GCM Checkin/chat; cleanup, cancellation, rejection | No | Offline protocol integration; not current live-account support |
| Android sub-device HTTP login / approval / refresh | Optional | Source request fixtures, local HTTP lifecycle and full HTTP→LOCO integration | No | Concrete experimental provider; human approval required |
| Persistent device identity | Optional | Owner-only mode, stable reload, symlink/unsafe mode rejection | No | Unix startup support; tokens not persisted |
| Native end-to-end developer example | Yes | Build, help/check-config and underlying integrated sequence | No | Runtime --live and explicit account/registration approval required |
| Secret session persistence | No | No | No | Deferred with authentication |
| Read-only room page / metadata / members / OpenChat links | Optional | Source requests, schema fixtures, exact Int64, status/room/cursor guards | No | Experimental subset; one page/request, no title/member guessing |
| Historical basic text WRITE | Session API, one-room bot adapter and owner CLI | Local TLS encoding, correlated receipt, rejection, timeout and cancellation | No | Historical basic profile. Current Android and tablet compatibility is unknown. |
| Typed incoming MSG | Optional | Exact IDs, fields, unknown/malformed retention, lag/cancellation/expiry | No | Historical source subset; no replay guarantee |
| Join/leave/kick/profile/role events, read marks and moderation | No | No | No | Unsupported; raw packets preserved without inferred actions |
| OpenChat kick / permissions | No | No | No | Unsupported until verified |
| Modify departed-member kicked list | No | No | No | No independently verified server operation |
| Text command bot | SDK adapters | Local TLS MSG through bot dispatch to WRITE | No | Explicit room authorization and proven compatible profile required for deployment |
| Bounded SYNCMSG / CHATINFO watermark | Optional | Source request bytes, corruption, boundaries, ordering, duplicates and truncation | No | Historical source profile; one finite page, no MCHATLOGS fallback |
| Processing checkpoint / recent-ID dedup | Optional | Ack boundaries, store failure, restart, old IDs and new lag | No | At-least-once attempts only within supported retained windows; no exactly-once claim |
| Explicit session reconnect / resubscribe | Optional | Partial-sync resume, cancellation, failure latching and single owner | No | Approved connector required; never automatic credential acquisition or WRITE replay |
| Unix checkpoint file | Optional | Private modes, exact IDs, lock, stale/corrupt/symlink rejection | No | Blocking disk I/O outside driver; crash-stale lock needs inspection |
| Complete control-event replay | No | No | No | Unknown/membership/moderation events cannot be reconstructed from message history |
| 24-hour stability / Oracle VM resource targets | No | No | No | Unmeasured on target hardware |

## Authentication blocker and next step

The older Rust/TypeScript implementations describe private login APIs with device
identity and version-sensitive headers. Recent openkakao-cli reports that its login
and new-device paths fail; its current useful automation uses a logged-in macOS
application. That cannot meet the native headless Linux requirement.

To unblock milestone 3, establish an authorized test account and legitimate current
device verification/login procedure with documentation or sanitized reproducible
traces, a trustworthy server key/negotiation route, platform/version, and expiry /
error behavior. Review those before any live test. Do not send account secrets to
chat or commit them. Tests in public CI never contact KakaoTalk.

An active-member kick and editing a server's departed-member kicked list remain
separate operations. Neither historical KICKOUT packets nor a persistent local
blocklist prove the latter exists. Profile changes may change visible identity;
a bot must not equate a room-specific profile with a stable account.

## Phase 2 live-test status — 2026-10-25

No Kakao credential binding or KAKAO/SCULK credential variable was found by
name/presence checks. No values were inspected, and no live login was attempted.
The public sources still document broken recent device-login flows. Sculk now
has verified-TLS infrastructure and a provider-driven lifecycle; it has no
built-in current provider, production LOGINLIST builder or endpoint dialer.

The smallest next step is an authorized, human-observed validation of a current
account/device flow and the exact endpoint certificate identity and client
profile. Then implement that specific provider and test the minimum session
acknowledgment. Existing historical request differences and alternative hostname
verification in openkakao-cli must be resolved explicitly, not copied as defaults.

## Phase 3 status — 2026-10-25

`protocol-connect` implements the initial source-profile sequence, including
RSA/GCM key setup and initial LOGINLIST, using already-authorized credentials.
The native implementation does not require Agent Messenger, Bun, Node or an
installed KakaoTalk application. No account/device login provider or registration
operation has been added. Any future device registration requires explicit user
approval and legitimate device confirmation; a -100 result is not permission to
register or repeatedly retry automatically.

Source agreement is not live proof: Agent's protocol knowledge derives in part
from OpenKakao, and their selected transport routes and Booking fields differ.
Protection is explicit per Checkin/chat stage. TLS is never silently swapped
for LOCO GCM or verified under an alternate hostname. The source-derived test
RSA key is not an automatically trusted production identity. CHECKIN account
IDs are encoded as Int64 instead of the reference's JS Number; this avoids
precision loss but remains a live-compatibility assumption.

No live account was explicitly authorized, so none was contacted. To proceed,
obtain a legitimately approved LOCO-capable token, its actual device UUID,
provider-consistent profile, documented expiration, trusted server-key/endpoint
identity, and a permitted network dialer. Run only a minimal authorized connection
and acknowledgment test first. After that, validate the smallest read-only room
lookup and a single explicitly authorized text send; no message is sent by this
milestone and no automatic send retry is provided.

## Phase 4 status — 2026-10-25

A concrete Android HTTP provider now exists; earlier phase statements that no
provider was implemented describe the historical state. The code actually builds
and sends the source-backed login/challenge/register/refresh requests when an
application explicitly invokes them. It uses fixed HTTPS origin, normal TLS,
no redirects/retries and bounded state transitions. The example joins this provider
to the existing real native protocol path. This does not prove current service
acceptance: all executed server requests used isolated local test servers.

User ID 9007199254740993 (beyond JS safe integer range) is tested from HTTP response
through BSON Int64 CHECKIN and final LOGINLIST identity. Registration approval,
rejected credentials/registration, token rotation/expiry, changed endpoints,
encryption/partial packet failures, timeout/cancellation and cleanup are covered.
Credentials are memory-only; only device UUID is stored privately. Automatic
refresh, forced login, registration without approval, Mac/Windows account HTTP
providers and credential persistence remain unsupported.

Current live blockers are an explicitly authorized test account with known numeric
ID, accepted sub-device profile and device confirmation, independently trusted
server-key identity and approved HTTPS/raw-TCP routes. Follow authentication.md;
do not paste secrets in chat or assume synthetic fixtures are live captures.

## Phase 5 readiness — 2026-10-26

The CLI now requires an independently checked RSA fingerprint, supports a network-
free --dry-run, emits static phase labels, writes owner-private sanitized reports,
and cancels device-consent input without a stuck blocking thread. Password and
superseded token lifetimes are shorter. TLS name/certificate verification and
explicit no-downgrade/no-forced-session rules remain intact.

Source-backed read-only LCHATLIST/CHATINFO/GETMEM subsets are implemented and
fixture-tested; none has been live-tested. High IDs remain exact, mismatching
room IDs and non-progressing pagination fail, missing fields are not fabricated,
and unconfirmed/expired sessions cannot make requests. The optional CLI read step
prints counts only. Automatic pagination, full membership synchronization,
room title interpretation, message history, read marks and mutation are unsupported.

No owner-approved live credentials/phone workflow was provided. No real account
connection was attempted. The owner procedure in authentication.md, with a verified
pin/profile and approved HTTPS/raw TCP routes, is the remaining next step. Uploading
source to GitHub does not establish live authentication or production readiness.

## Phase 6 — 2026-10-28

`messaging` now provides consumer-side MSG decoding and a bounded authenticated
subscription. The existing raw event API and default 64-slot capacity remain
compatible. The owner CLI optionally receives for 1..300 seconds and prints
counts without personal data. Reports add a static failure category alongside
the last stage. Initial-login events, reconnect catch-up, heartbeats, durable
cursors and deduplication remain unimplemented; reception starts at subscription.

Text WRITE request bytes match the pinned Agent Messenger sendMessage method.
Node-kakao supplies the flat acknowledgment schema, tested using synthetic peers.
These are source-backed compatibility subsets, not verified current service
contracts. No message was sent to a real room. No credentials are configured in
this environment; current network policy grants no Kakao HTTP/raw-TCP destination.
Actual account approval, profile acceptance, endpoint/key trust and permitted
routes remain prerequisites for live validation. The next moderation-bot milestone
is an owner-observed login plus a small receive-only room validation, followed by
sanitized event/cursor evidence. Sending needs separate authorization; moderation
commands need independent schema and permission evidence.

## Phase 7 — 2026-10-28

Source-backed synchronization and explicit session recovery are now offline-tested.
SYNCMSG history is distinct from real-time MSG; no numeric contiguity assumption
or timestamp deduplication is made. Gap states distinguish suspicion, server-returned
unprocessed history and unavailable history. The manager subscribes before catch-up,
keeps work finite, latches permanent failures and requires renewed owner intervention
on expiry. It exposes caller-scheduled PING without an idle background task.

The owner CLI supports --receive-one with a selected authorized test room and
separate room consent. It validates one fresh text message's room, log/sender IDs,
timestamp and type, records a boolean outcome and sends no text/read/moderation
operation. It is prepared for an owner-controlled test once the account, profile,
verified key and network routes are provided. That readiness is not evidence of a
successful current login or reception. Full initial sync, lossless control-event
replay, automatic account refresh, always-on bot recovery and production stability
remain unverified/unsupported. See recovery.md and authentication.md.

Existing public operations/features remain available. Connection failures now expose
an additional `connect::Error::DialIo(Stage, ErrorKind)` variant while retaining the
legacy Dial variant; downstream exhaustive error matches must include the new case.
This is a diagnostic/API addition in the experimental SDK, not an unqualified
source-compatibility guarantee. Transport capacity defaults and WRITE behavior are
unchanged.

## Phase 8 real-world validation status — 2026-10-29

The actual baseline is locally available `3d0325e4b3d692666654234c2ce06dc48586e93e`.
Agent Messenger advanced to `e58739d80305d5e8ddf72e9aad085c2069f4fd3c` (2.40.0,
October 29), but its src/platforms/kakaotalk tree is unchanged from the prior pinned
reference. node-kakao HEAD remains `8512e4699e2cd4c26516b80d38b57b2f85a6cc8a`.
No newer source evidence resolves current account/profile/transport acceptance.

| Live milestone | Actual Phase 8 result |
|---|---|
| HTTPS account authentication / legitimate approval | Not attempted |
| GETCONF | Not attempted |
| CHECKIN | Not attempted |
| Correct-account LOGINLIST | Not attempted |
| Selected-room CHATINFO | Not attempted |
| Controlled MSG reception | Not attempted |
| Live-session shutdown | Not attempted |

No server compatibility failure or success was observed because the real service
was not contacted. Missing owner approval/credentials, verified key/profile setup
and permitted Kakao routes are explicit prerequisites. Native local TLS and source-
shaped fixtures remain offline evidence. The improved CLI can distinguish each
milestone and local shutdown failure without secret-bearing logs, but that is
preparation for the first real-world milestone, not completion of it.

Version-2 checkpoint files add accidental-corruption detection. Unprotected version-1
files now fail closed and require independently verified migration, as described
in recovery.md; no silent compatibility claim or automatic state rewrite is made.

## Official Channel chatbot transport

Kakao's documented Talk Message API targets the logged-in user's own chat or
consenting friends in the same service. It does not document access to existing
OpenChat group streams. Kakao Business's official Channel chatbot Skills send
HTTP requests to a registered endpoint when a configured block is triggered.
A future Channel adapter could map the request and response to bounded Sculk
text events and reply effects, and keep its request identity, permissions and
credentials separate from LOCO. The official guides examined do not supply a
Channel-to-OpenChat bridge, open-room member schema, or LOCO renewal contract.
The Channel adapter remains a separate potential backend and is not implemented.
[Talk Message REST API](https://developers.kakao.com/docs/en/kakaotalk-message/rest-api) ·
[Channel chatbot Skills](https://kakaobusiness.gitbook.io/main/tool/chatbot/main_notions/skill)
