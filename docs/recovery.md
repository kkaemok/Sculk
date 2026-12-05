# Bounded synchronization and recovery

Status: source-backed and offline tested. No current live KakaoTalk compatibility
has been established. Enable `sculk-client/synchronization` for bounded SYNCMSG
pages and processing state, `session-recovery` for the explicit reconnect coordinator,
and optionally `checkpoint-file` for an owner-private Unix checkpoint. Default
features and the raw/typed Phase 6 receive APIs remain available unchanged.

## Native account lifecycle

The first web owner watcher applied its 600-second timer whenever the bot was
inactive, including before activation. A running bot was exempt. The same
watcher also checked the management session while inactive. Commit [`8062eb3`](https://github.com/kkaemok/Sculk/commit/8062eb3f7bdfe7eb737f37695729be316a3c588a)
removed the fixed deadline and introduced a web probe heartbeat in the same
change. Credential age was independently capped at 900 seconds by default.
This explains an inactive-job cutoff. It cannot establish the cause of a
reported disconnect during an active bot run. Commit [`f4de081`](https://github.com/kkaemok/Sculk/commit/f4de081eee9094f24727128bb47c412bbd9ee14e)
removed the multi-room retry exit and wrapped a three-attempt connector in an
outer loop. The web probe also retried indefinitely, and stopping a healthy
bot surrendered its socket and opened another. These paths could generate new
GETCONF, CHECKIN and LOGINLIST sequences without another password submission.
The logs supplied by the operator do not establish the meaning of `-329` or the
cause of the account suspension. Sculk preserves `-329` as a numeric rejection.

The CLI runner and web account job share one `Authorized` account owner. It
serializes connection operations and owns its approved credential generation.
Its typed states cover disconnected, connecting, authenticated, recovering,
intervention required and stopped. Each room attaches to the transport through
its existing checkpoint and event boundary. Starting, stopping and reloading
scripts, selecting rooms, and closing an authenticated web console can all leave
the same verified connection in place. Socket failure and credential expiry
are distinct outcomes. The driver recognizes an unsolicited KICKOUT as session
revocation and invalid frames as protocol failures. It does not infer a reason
from a KICKOUT body or treat it as a room event. [Agent Messenger session handling](https://github.com/agent-messenger/agent-messenger/blob/c2e5368a0b3396aa4e29774d9c01f927f7aadc92/src/platforms/kakaotalk/client.ts#L1157)

An authenticated native transport schedules one PING every 30 seconds using
its existing session monitor and bounded five-second request deadline. The
heartbeat runs while a script is awaiting work and during room synchronization.
The script VM yields between groups of top-level instructions. Synchronous
function evaluation and trusted Rust addon code still share the native Tokio
worker. A blocking poll can delay heartbeat scheduling, and cancellation
cannot preempt a native callback. The application does not claim hard liveness
isolation for blocking addons. A missing ACK retires the socket. A full local
request queue skips that sample without treating it as a peer protocol failure. Revocation, an invalid frame, an unexpected
heartbeat ACK, and an ambiguous or rejected LOGINLIST require intervention.
Known typed transport interruptions may use the same authorized credential
through one bounded recovery policy, beginning after two seconds with capped
jitter for subsequent attempts. A reported expiry can trigger one renewal per
credential generation when the existing provider accepts a refresh token.
Sculk does not automatically submit another password, enroll a device, or rotate
a profile or endpoint policy during recovery. See [credential lifetime](authentication.md).

### Operator intervention and restart

Manual account authentication has no Sculk cooldown or hourly attempt quota.
The account and device locks still allow one owner at a time. Sculk never
automatically retries rejected credentials. Automatic transport reconnection
has a separate limit of five attempts per explicitly authorized account
session, including across briefly successful reconnects. A stopped account
requires another explicit owner authorization.

Use **Account** or the read-only command `sculk account recovery status` to
review the current request and earlier failures. A historic local budget,
transport error, code 12, or generic provider rejection remains visible and
does not block a new manual login. Code 12 is described as password mismatch
by a historical public implementation. The code alone does not establish a
device limit or account suspension. [KiwiTalk status table](https://github.com/KiwiTalk/KiwiTalk/blob/4e565ca6bfff72f6085f1b0a4a767558c78ff450/backend/crates/talk-api-internal/src/auth/status.rs)

For an explicit provider restriction or revocation:

1. Use the official KakaoTalk app to inspect the account and registered devices.
   Resolve any verification, sign-out or waiting requirement there. If the app
   still shows a restriction, complete the provider’s process before retrying.
2. Keep the original device identity and its connection profile. In the web
   Account page, check the recovery acknowledgment and submit one manual
   authentication with your credentials and normal account consent. In the
   private interactive CLI, use the normal login command and type `recover`
   when asked to confirm official-app recovery. The hosting console can show
   the report and directs credential entry to the browser.
3. A failed or cancelled attempt retains the restriction. After Sculk verifies
   the same account through LOGINLIST, it archives the restriction and releases
   the local gate. No automatic attempt follows a rejection.

The private `<device_file>.recovery.json` retains the three most recent password
submissions and five most recent connection submissions for diagnosis. These
counts do not limit manual login. `<device_file>.recovery-review.json` retains
the last eight recorded failure outcomes and last eight verified reviews, with
stage, time and available numeric codes. Back up both along with the original
device file. Neither contains credentials. These files should not be deleted
or edited to recover access. The primary ledger remains readable by older
versions. Older binaries may still apply their former admission policy.

Systemd retains `Restart=no`. Process restarts do not resubmit credentials or
dismiss provider restrictions. Session ownership stays tied to the configured
device and account. Cross-host replicas need separate single-owner coordination.

`credential-expiry=local-cap` identifies the credential age policy. It does not
prove expiration or provider rejection. A block at password admission means no
password was sent on that start. Chat transport may fail before a LOGINLIST
write. Its submission state is `not-submitted`, `write-unconfirmed`, or
`written`. A completed write does not establish an acknowledgment.

The console emits timestamped fixed categories for account-state transitions,
heartbeats and disconnects. The session monitor includes uptime and suppresses
repetitive successful heartbeats between its hourly samples. Packet tracing
uses the existing bounded metadata ring. Packet generation numbers count
connection sequences, including rejected or incomplete ones. Room generations
track attached subscriptions. Neither counter is a count of password logins.

### Entry points and timing policy

`sculk run --live`, `run --live-service`, the web account job, and the native
`sculk-auth-client` probe all use the same account owner and admission ledger.
The probe remains one-shot and records terminal causes before returning. The
web account hands its existing session between the probe and room runners,
including the multi-room case. SDK `Session`, `Connector` and managed `Room`
reuse the transport lifecycle. `Options::connect` and the raw `Client` remain
caller-owned building blocks. They do not acquire account credentials or use
the executable's persistent ledger. In the raw client KICKOUT is delivered as
an unmatched packet. An authenticated session interprets the control signal.

The 30-second cadence, five-second request bound, and 15/60-second stage and
sequence limits are existing client policy. The two-second initial recovery
wait, jitter cap of 16 seconds, and rolling attempt limits are local backoff
and operator controls. None of these values is a verified provider limit.
The historical 900-second fallback is an admission bound only. Reaching it
while already connected does not consume the attempt budget. The ledger only
charges a connection after the credential decision and before the dial stage.

### Future work

Secure credential persistence across process and host restarts requires an
explicitly enrolled secret store and a separate restore policy. The native
runtime currently keeps credentials in process memory and checks the durable
intervention ledger on the next approved start. Isolation from synchronous
addon code is a separate runtime change. Cooperative or asynchronous handlers
can yield to the existing heartbeat task.

## The processing boundary

A room cursor is a nonnegative exact BSON Int64; zero is an initial query. Log IDs
are not assumed contiguous, and timestamps never identify messages. A `Request`
contains one room, committed starting cursor, observed upper log-ID watermark and
1..100 requested records. `Session::synchronize` performs one cancellable read-only
request. No automatic pagination or retry occurs. `Session::room_watermark` reads
CHATINFO.lastLogId without entering a room or changing unread state.

`Page` is separate from realtime `Event`. It retains the original response packet
and zero-copy message views. It checks command/status, integer IDs, room binding,
upper bound, isOK and local count limits; sorts one room's returned logs; removes
only byte-identical same-ID records; and rejects conflicting duplicates. Inclusive
cursor echoes/older records do not advance pagination. An incomplete page with no
progress fails. Missing optional chatLogs is accepted only with isOK=true, matching
the historical optional array schema. Unknown message types/metadata are retained.
MCHATLOGS is researched but not implemented: its older response lacks an explicit
completion flag and its request cannot bound count. No speculative fallback exists.

A proposed next cursor is not a processing checkpoint. The application must:

1. Call `Tracker::begin_page` with a parsed page starting at its committed cursor.
2. For each message in page order, call `observe`. Skip side effects only for a
   known `Duplicate`; process `New` and explicitly handle `OlderUntracked`.
3. After processing succeeds, call `acknowledge_history(page, index, store)`.
4. Call `finish_page` only after all returned entries are acknowledged. Check its
   actual `Gap` result; a server flag alone does not prove full recovery.

Checkpoint commits happen per successfully processed log. A failed store commit
leaves the in-memory cursor and page position unchanged. Side effects may already
have happened: their retry needs application idempotency keyed by `(room, logId)`.
Abandoning a page/reconnecting resumes from the last acknowledged entry rather than
the last received ID or server-returned pagination suggestion.

Realtime `acknowledge_live` remembers processed IDs, but advances the safe cursor
only when continuity is already established and prevId matches that cursor.
Otherwise it freezes the cursor and marks a suspected gap. A late/out-of-order ID
outside the bounded dedup window is `OlderUntracked`, not a fabricated duplicate.
Recently processed live messages may reappear in history: observe identifies them,
but acknowledge their history position to advance the safe checkpoint without
repeating the side effect. Startup/restart begins suspect, including with a durable
checkpoint; the in-memory dedup window is not a durable global ID database.

`Gap` distinguishes:

| Evidence | Meaning |
|---|---|
| Suspected | Startup, reconnect, lag, missing/mismatched predecessor or out-of-order delivery; numeric ID jumps alone prove nothing |
| ConfirmedUnprocessed | A server history response contains an actual previously unprocessed log in a suspect range |
| UnavailableHistory | Server minLogId is newer than the requested start; the missing historical window cannot be claimed recovered |
| None | All returned logs were acknowledged, isOK=true, the requested upper anchor was reached, and no newer lag/truncation is known; only this bounded window is covered |

No nonexistent message is synthesized. A complete page that omits the requested
upper anchor does not clear suspicion. Lag during page processing prevents that
page from clearing the newer gap. Truncation remains explicit. There is no promise
that a server returns all deleted, membership, permission or unknown control events.

## Reconnection sequence

`managed::Room` owns at most one Session and one subscription. It uses exclusive
mutable access to serialize initialization and refuses to replace an authenticated
session. On an explicit reconnect it closes the old connection, abandons partial
history state, retries only classified transient errors with the existing bounded
exponential full-jitter policy, then subscribes before any history read. No manager
or per-message Tokio task is spawned. Subscriptions are dropped during replacement.

A normal recovery application does the following:

1. Load its acknowledged checkpoint and create the room coordinator.
2. Call `reconnect` using an owner-approved connector and still-valid credentials.
3. Call `recover_page` to read an announced watermark and at most one bounded
   SYNCMSG page. Process it using the boundary above; continue explicitly within
   the configured budget, or surface the incomplete state.
4. Drain realtime events. Treat Lagged/disconnect/expiry as explicit outcomes,
   preserving unknown/malformed events. Decide whether owner policy permits a new
   reconnect. Recovery never happens by replaying the last arbitrary request.

Default recovery budget is eight page attempts / 256 requested records per session
generation, including failed/cancelled requests. Policy caps are 32 pages / 4096
records, eight connection attempts, 30-second maximum jitter and 300-second attempt
timeouts. Fixed bounds keep memory/work finite; a budget failure is reported.
Reconnection while history work is pending drops that request and retains the
acknowledged prefix. A new generation resets the explicit budget, not its checkpoint.

Only typed pre-login transport interruptions and well-understood dial I/O kinds
(connection reset/refused/aborted, timeout, broken pipe, not connected, EOF) are
transient. Permission/policy errors, certificate verification failures, rejected
credentials/device verification, invalid schemas, ambiguous LOGINLIST/overall
timeouts and expired credentials are permanent/intervention cases. Permanent
failure latches the manager. New credentials/approval require a new explicitly
constructed coordinator. Generic collapsed legacy Dial errors stay permanent.
The connector must reuse approved credentials; it must not run an automatic HTTP
password, device-registration or identity-rotation workflow.

SDK applications can use `Room::heartbeat` for one bounded PING on a caller timer,
or opt into a single `Connector::heartbeat` / `Session::set_heartbeat` schedule.
Use one scheduling mechanism per session. `Room::reconnect` remains an explicit,
bounded SDK operation, and SDK callers can bind a session acquired by their own
account owner. A new transport never replays a WRITE.

## Memory, persistence and delivery limits

The coordinator shares the existing bounded broadcast ring. Pushes arriving during
history reads are buffered there; overflow returns an explicit lag count. The
bounded recent-ID set stores identifiers, not content. A page contains at most 100
views over one validated, at-most-1-MiB response, and the tracker may retain one
shared active-page packet. Application-retained pages/messages are outside these
bounds. Live messages preserve transport arrival order; history has per-room
ascending log-ID order. There is no unbounded live reorder buffer or multi-room
ordering promise. Unknown control events are best-effort raw delivery and cannot
be reconstructed from message history after loss.

`CheckpointStore` is a small compare-and-swap interface; `MemoryStore` is not durable.
Optional Unix `FileStore` stores just a format version, room and cursor. Use a
trusted, absolute 0700 directory. It rejects unsafe ownership, permissions,
symlinks, hardlinks, special files, corrupt/oversized data and competing writers.
Commit uses an exclusive 0600 temporary file, fsync, atomic rename and directory
fsync. A post-rename sync failure poisons the store rather than guessing durability.
Crash-stale lock/temp files require operator inspection and removal only after
confirming no writer remains. No automatic stale-lock takeover exists.

File I/O is synchronous and should run at startup or on one bounded blocking
worker; do not perform repeated fsync inside the network driver. No Redis,
PostgreSQL, SQLite, Docker, Android or new runtime dependency is introduced.

Live reception alone is best-effort. Replaying a supported retained history window
with durable acknowledgments can provide at-least-once application attempts, with
possible duplicate side effects between processing and checkpoint commit. Bounded
in-memory dedup helps within a process, but is not exactly-once processing. A bot
requiring durable exactly-once side effects needs an enforceable application
transaction/idempotency mechanism; this SDK does not claim one.

## Phase 8 checkpoint integrity and process restart

The Phase 7 version-1 file had syntax/range checks but could not detect a cursor
digit changing into another valid integer. Version 2 now stores canonical version,
room and cursor lines followed by SHA-256 of that exact payload. Full record length
remains bounded by 128 bytes, including maximal signed-Int64 IDs. The reader rejects
missing/incorrect digests, noncanonical/truncated/trailing data and version-1 files.
SHA-256 is supplied by the existing maintained sha2 dependency, now enabled by
checkpoint-file; it is not custom cryptography or a keyed authenticity guarantee.
An owner who can rewrite the file can forge its checksum. Existing private-directory,
no-follow, file-type/link/mode/size, exclusive-lock and fsync/rename checks still apply.

Version-1 state is never overwritten or automatically trusted/upgraded. Before
migration, the owner must independently verify the acknowledged processing boundary
from application records. Preserve the old directory, create a new private directory,
and initialize FileStore with only that verified boundary through its existing CAS
interface. If a boundary cannot be verified, restart from a conservative earlier
cursor and handle possible duplicate side effects. Do not merely compute a checksum
for an unverified old cursor. The receive-only CLI does not load these checkpoints.

A deterministic subprocess test exits without Rust destructors before processing,
after a simulated side effect but before acknowledgment, after a successful actual
acknowledgment, and with a valid orphan temporary checkpoint. The parent waits for
process termination before simulating explicit operator removal of the stale lock.
It verifies that unacknowledged work replays, acknowledged state reopens exactly,
and an orphan temp file is never adopted. The orphan is constructed using bytes from
the real writer and explicitly simulates an interruption before rename; this is not
power-loss injection into an actual filesystem commit. A side effect before commit
can repeat. No exactly-once or physical disk-crash durability claim is made.

`Client::disconnect_checked` and `Session::disconnect_checked` now expose local
shutdown success versus already-ended, transport failure, deadline and abort outcomes.
The existing disconnect methods remain available. Failed writes are still dropped
without implicit flush/replay. The validation CLI uses checked shutdown so a timeout
or failed close cannot silently become a verified clean-close milestone.

## Live executable processing and recovery

The live runner uses one managed Room, a caller-scheduled PING, a bounded
event ring and the existing FileStore. The owner-auth path holds a kernel
lock alongside the device file across authorization and all reconnects.
An initial uninitialized store records the selected room's authenticated
CHATINFO watermark, including a durable zero for an empty room.

On reconnect and detected gaps, the runner checks the new watermark and fetches
bounded SYNCMSG pages from the committed checkpoint. It validates and classifies
historical logs as read-only. The validated page prefix is committed before
processing continues. A missing or truncated boundary stops the run. Recent IDs
and the verified boundary suppress overlap between history and live subscriptions.
An acknowledgment's log ID suppresses self echoes within the retained in-memory
window. Rooms where the server omits the expected watermark or predecessor data
may not support live script dispatch with this profile.

For new linked live messages, the bot applies its command and permission rules.
The runner commits the processed cursor only after dispatch completes, treating
intentional policy skips as completed decisions, and after any live counter
state is written. A separate FileStore under write-attempts records the latest
trigger allowed to attempt an outbound effect. It is committed before the
handler can submit a WRITE, even if the handler eventually sends nothing.
In-flight cancellation is treated as unknown. A new process never invokes
handlers at or below that boundary, and a watermark behind it requires
intervention. A WRITE acknowledgment, counter save and processed checkpoint are
independent operations. Neither history reconciliation nor restart guarantees
execution of commands missed while disconnected.

A separately configured multi-write handler records each allowed effect ordinal
in a private checkpoint below the event fence before submission. If one write
is acknowledged and the next is ambiguous, both remain suppressed during history
reconciliation. Restore the ordinal subdirectories with the parent checkpoint.
[Configuration and limits](runtime.md).

The runner uses the shared account recovery policy above. A startup refresh
can be explicitly requested through `--refresh`. SIGINT and SIGTERM cancel
receives and handlers, finish any ongoing local commit and request a bounded
clean close. The journal records if the close could not be confirmed.


## Per-invocation failures and uncertain delivery

The host consumes a handled event even when one script fails. It persists the
processed cursor after dispatch and shares one account connection across room
handlers. An invocation error does not reconnect the account. A real transport
loss still goes through the existing bounded recovery policy. Storage
and continuity failures can stop runtime processing.

Every admitted outbound effect retains its pre-submission fence. A malformed
or missing ACK, interruption or cancellation can leave delivery uncertain.
The private room state keeps the most recent uncertain trigger in
`write-attempts/uncertain` independently of the processed cursor. No message
body is stored there. The current-process counters and sanitized diagnostic
reasons appear on the panel. Neither cursor is a receipt or permission to
replay a write. A crash before the uncertainty audit completes still leaves
the pre-submission fence in place. Back up the room checkpoint directory
together with the SQLite state.
