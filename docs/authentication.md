# Experimental Android authentication and owner validation

The optional `android-auth` feature now implements the **actual documented HTTP
requests**, followed by the existing native LOCO connection sequence. Current
KakaoTalk acceptance is unverified. No live account test has been authorized or
run in this workspace. Do not interpret source fixtures or local-server success
as a live login.

## Provider behavior

`protocol_profile` selects `android-legacy` (default) or `android-tablet`.
The offline check validates the selected profile and its route prerequisites
before any password prompt. The same profile drives login, session transport
and WRITE. [Profile requirements and owner checks](advanced-compatibility.md).

The fixed HTTPS origin is `https://katalk.kakao.com/android/account/`. The
provider uses ordinary certificate/name validation, system roots (including
supported SSL_CERT_FILE/SSL_CERT_DIR configuration), inherited HTTP(S) proxies,
no redirects and explicitly disabled HTTP retries. It sends no forced login.

- Initial `login.json`: form fields password, device_name/model_name, forced=false,
  permanent=true, email and the persisted device UUID. Agent/User-Agent/X-VC are
  derived from the selected Android profile and exact email, as in the pinned
  Agent Messenger source.
- `status=-100` only produces NeedsApproval. It sends no challenge or registration
  request. The application must ask the user, then call approve_device_registration.
- `passcodeLogin/generate`: JSON with email/password/permanent and nested device
  name/uuid/model/osVersion. The returned code is displayed deliberately to the
  approving human; raw authentication responses are never logged.
- `passcodeLogin/registerDevice`: bounded polling while the human confirms in the
  legitimate KakaoTalk device. Only -100 with a server interval of 1–30 seconds
  permits another poll. At most ten polls and five minutes; rejection stops.
  A successful registration permits exactly one subsequent login. There is no
  challenge bypass, automatic registration approval or occupied-slot replacement.
- `oauth2_token.json`: one **explicit** refresh using the documented Android
  headers, device-id derivation, access_token/refresh_token and grant_type. A
  rejected refresh is not repeated. Rotation is preserved; an omitted replacement
  refresh token retains the existing one. No refresh loop or background retry runs.

Expected numeric KakaoTalk user ID is mandatory, positive and within signed
64-bit range. Login must return that exact JSON integer. Fractional values,
wrong identities, duplicate known fields and malformed bodies are rejected.
Refresh stays bound to the previously validated account/device and checks any
returned userId. A refresh response without userId does not independently confirm
the new token's account: subsequent LOGINLIST still validates it exactly.

Credentials are zeroizing in-memory values with redacted Debug. The native
account owner retains the access and refresh tokens for the process lifetime,
scoped to the approved account and device. A reported `expires_in` is bounded
by the native 24-hour local maximum or an explicit `credential_age_seconds`.
A provider-reported deadline or an explicit operator age limit still bounds
the authenticated session. The generic SDK provider and explicit SDK lease
settings retain their bounded expiration contracts.

When the native provider omits `expires_in` and the operator did not set an
age limit, the existing 15-minute policy only limits credential admission to
another LOGINLIST. The 900-second value came from Sculk's original provider
configuration. There is no source-backed KakaoTalk lifetime for this case.
An exact identity-verified LOGINLIST keeps its existing transport until liveness
fails, the peer revokes it, or the owner closes it. The admission deadline
neither starts another authentication attempt nor stops heartbeat, reads or
writes on that transport. After a real disconnect past the admission window,
reauthorization is required. A local admission expiry or unavailable refresh
token permits fresh explicit approval through the existing safeguards. Automatic
renewal requires a provider-reported expiry and an available refresh token. The operator can still explicitly
request a probe refresh. Renewal is checked in a new LOGINLIST after the
previous socket is retired. Ambiguous or rejected renewal requires intervention.

Sculk persists the device identity and the recovery ledger. Ordinary process or
host restart discards in-memory tokens and requires owner approval. The Ubuntu
launcher hands systemd a temporary password input under `/run` for that start.
That input is not a persistent credential store. A supported opt-in vault
would need host- or operator-controlled key protection, stable account, profile
and device binding, trusted expiration information, durable atomic token
rotation, and a fail-closed ledger check before restoring or refreshing any
secret. No common vault has been enrolled for Ubuntu and hosting-panel installs.
Backups preserve the intervention record even when no reusable secret exists.
[Recovery](recovery.md)

DeviceIdentity::load_or_create uses OS randomness, exclusive 0600 creation,
owner/permission checks, a private real parent directory, bounded reads and final
symlink rejection on Unix. It never overwrites or silently regenerates an existing
identity. Startup file I/O is blocking: run it before Tokio or in spawn_blocking.
Persistent-file support fails explicitly on non-Unix platforms; the HTTP provider
can use a caller-supplied legitimate identity via from_uuid instead.

## Safe, reproducible owner procedure

1. Use a separate account you own and explicitly authorize for this experimental
   test. Obtain its **numeric KakaoTalk user ID**, consistent Android sub-device
   profile and trusted current LOCO public key through legitimate means. A REST
   bearer token is not assumed to be LOCO-capable. Do not guess another account's
   ID, bypass phone verification or disable endpoint identity checks.
2. Configure approved HTTPS access to katalk.kakao.com and TCP access to
   Booking, selected Checkin and assigned chat endpoints. Select direct TCP
   or HTTP CONNECT explicitly. Both validate the exact endpoint allowlist.
   Verify the machine's DNS, egress policy and authorized routes before testing.
3. Create a private directory (`mkdir -m 700 ~/.config/sculk`), store the trusted
   PKCS#1 RSA-2048 public DER key there with mode 600, and create a mode-600 JSON
   configuration. Replace **all** owner/profile/path/endpoint placeholders below:

```json
{
  "expected_user_id": 0,
  "email": "YOUR_OWN_ACCOUNT_EMAIL",
  "device_file": "/ABSOLUTE/PRIVATE/DIRECTORY/device.identity",
  "server_key_file": "/ABSOLUTE/PRIVATE/DIRECTORY/trusted-public.der",
  "server_key_sha256": "OWNER_VERIFIED_64_HEX_DIGIT_SHA256",
  "tcp_proxy_host": "proxy",
  "tcp_proxy_port": 8088,
  "allowed_endpoints": [
    {"host": "booking-loco.kakao.com", "port": 443},
    {"host": "OWNER_APPROVED_CHECKIN_HOST", "port": 995},
    {"host": "OWNER_APPROVED_CHAT_HOST", "port": 5223}
  ],
  "app_version": "25.9.2",
  "os_version": "13",
  "api_level": "33",
  "device_name": "SM-T870"
}
```

The zero ID, fingerprint and endpoint/path placeholders are deliberately not runnable defaults.
The profile values reproduce the public reference, not a guarantee of current
acceptance. Confirm the legitimately approved profile before use. The test public
key fixture is **not automatically chosen** or declared trusted for production.
Do not store the password or tokens in this JSON. Configuration, device identity
and public-key files belong outside the repository. Keep the same identity for
subsequent approved runs; do not rotate UUIDs to evade device restrictions.

4. Build/help/configuration validation are safe without account requests:

```sh
cargo run -p sculk-auth-client --features live --locked -- --help
cargo run -p sculk-auth-client --features live --locked -- --check-config /ABSOLUTE/config.json
```

`--check-config` checks local structure, private-file permissions, profile and key
format. It neither creates an identity nor resolves/dials endpoints, verifies the
key's real-world provenance, or authenticates. These modes were exercised here
with synthetic configuration only.

5. Only after the above account, identity and network authorization, run from a
   real terminal:

```sh
cargo run -p sculk-auth-client --features live --locked -- --live /ABSOLUTE/config.json
```

The CLI separately requires the exact word `authorize`, prompts for the password
without echo, and, only when -100 is returned, separately asks for `register`.
It displays the approval code privately on the controlling terminal for confirmation in your legitimate app. Ctrl-C
cancels network operations. Never share the password, passcode, token or raw
response in chat or issue reports. `--refresh` is an additional explicit option
for a single refresh **before** LOCO connection; it is not an automatic rejection
recovery path.

6. Success is reported as LIVE only after LOGINLIST acknowledges the exact account.
   The example then disconnects; it sends no messages. Failure is terminal and
   reports only safe status/type information. Stop after rejection, challenge
   failure, key/certificate mismatch, disallowed endpoint, timeout or unknown
   status. Investigate the actual current profile/flow with the account owner
   before another explicit attempt; do not cycle versions, UUIDs or transport modes.

A changing assigned endpoint must pass both configured network policy and the
operator's allowlist. Verify its provenance before updating that list. Booking
TLS checks the endpoint name. Tablet chat TLS checks the profile's fixed
`kakao.com` service name on the assigned host and its approved port 10009.
GCM requires the configured trusted RSA key and valid authenticated records.

## What remains unverified or intentionally absent

No live credential issuance, phone approval, refresh, expiry contract, routing or
LOCO login has been reproduced against KakaoTalk. macOS/Windows account providers,
credential/token persistence, automatic refresh scheduling, forced login,
automatic registration, profile probing, account recovery and message sending
are not implemented by this provider. A successful HTTP provider result is not
called an authenticated LOCO session until the protocol identity check succeeds.

The next minimal owner test is the above one-time authorization/connection only.
After it succeeds, validate a read-only room lookup before an explicitly authorized
single text send. No package push/publication is part of that procedure.

## Phase 5 tool update — 2026-10-26

The private configuration now **requires** a `server_key_sha256` string: the exact
64 hexadecimal digits obtained from an independently trusted source for your
actual server key. Add it beside server_key_file in the phase-4 template. Do not
populate production configuration automatically from the synthetic-test pin.
A missing/mismatching pin stops before password input or network authentication.
Matching a local file's hash verifies consistency, not the key's provenance or
current service acceptance. Profile values and routing remain unverified live.

Use --dry-run as the explicit local-only mode (--check-config remains an alias):

```sh
cargo run -p sculk-auth-client --features live --locked -- --dry-run /ABSOLUTE/config.json --report /PRIVATE/new-dry-run-report.json
```

This mode was executed here with synthetic private configuration. Its report
recorded local-validation-complete, completed, and live_connection_verified=false;
no identity was created, password requested or network connection opened.
Reports are new owner-only 0600 files and existing paths are never overwritten.
They contain only mode, last_stage, outcome, and live_connection_verified; no
secrets, raw errors/responses, personal IDs, email or room data are recorded.

For an explicitly authorized owner account with verified profile, pin and routes:

```sh
cargo run -p sculk-auth-client --features live --locked -- --live /ABSOLUTE/config.json --read-only --report /PRIVATE/new-live-report.json
```

--read-only performs **one** LCHATLIST page after exact LOGINLIST account validation;
it prints only count/eof and does not send messages, mark chats read, or moderate.
Partial pages are not called complete room lists. No room/member content is logged.
Drop --read-only for connection/identity validation only. Any failure is terminal:
keep the sanitized last-stage/result and safe numeric error, investigate, and do
not repeat login automatically. A post-login read failure can still truthfully
record live_connection_verified=true with outcome=failed; the boolean refers
only to the preceding successful LOGINLIST identity check.

State labels and booking/checkin/loginlist stages are visible without exposing
credential values. Separate registration consent now has a cancellable terminal
read and 120-second limit. Approval codes are intentionally displayed only on the
controlling /dev/tty for the human, never stdout/stderr or reports. Use an unrecorded
local terminal; do not capture approval codes in terminal recordings/screenshots.
Passwords are dropped as soon as the HTTP login/approval stage finishes. Old tokens
are dropped after explicit refresh; provider/source credentials are dropped before
LOCO setup. Primary zeroizing values are cleared, but kernel, allocator, HTTP/TLS
and serialized-packet copies still prevent a comprehensive memory-erasure claim.

**No authorized live account was supplied here.** API execution cannot safely
collect the owner's interactive password or phone approval, and no account test
was attempted. The procedure above is the next validation action for the owner;
GitHub upload authorization is not live-account or device-registration consent.
Current Android endpoint/profile acceptance, LOCO-capable credentials, key identity,
network grants and actual device approval remain the exact live prerequisites.

## Phase 6 receive-only window and failure categories

The owner CLI accepts `--listen SECONDS` only in `--live` mode (1..300 seconds).
It subscribes after authenticated LOGINLIST and optionally after the one read-only
page. It prints only message/unknown/malformed counts; no content, identity or
attachment is logged. Lag, session expiry and transport closure stop the window
with a failure. Ctrl-C closes the session as for the read-only path. This is not
initial sync, history loading or a claim of continuous/recoverable delivery.

Reports now include `failure_category`, null on success, from a fixed typed list
such as `credentials-rejected`, `dial-or-policy`, `tls-handshake-or-verification`,
`key-exchange`, `invalid-loco-response` and `timeout`. `last_stage` locates the
HTTP operation or Booking/CHECKIN/LOGINLIST stage; transport internals are not
fabricated when the underlying error cannot distinguish them. Report categories
never serialize raw peer/HTTP error strings or secret-bearing sources.

No credentials, authorized account approval, accepted profile or Kakao route grants
are configured in the Phase 6 environment. Its HTTP policy permits development
sources/package registries; its raw TCP grant list is empty. Thus no live attempt
was made and no compatibility claim was upgraded. The tool continues to require
owner approval and independently trusted key/endpoint identity on a properly
configured route. No live send flag exists; text encoding tests authorize no
real-room message transmission.

## Phase 7 single controlled receive procedure

Live compatibility is still unverified. Before testing, the owner must supply an
authorized account with known numeric identity, consistent accepted client profile,
stable device identity, an independently verified server key/fingerprint and approved
HTTPS/CONNECT routes for Booking, advertised CHECKIN and assigned chat endpoints.
Do not paste passwords/tokens or private configuration into chat or commit them.
Development has none of these prerequisites configured and did not contact an account.

1. In the existing owner-private config, add numeric `test_room_id` for a quiet test
   room the operator owns or is authorized to use. Positive Int64 IDs remain exact;
   do not pass them through JavaScript floating-point conversions.
2. Run the existing --dry-run procedure. It remains local/network-free and cannot
   enable --receive-one. A successful dry run validates configuration, not service
   access, account approval, public-key provenance or current compatibility.
3. Run `--live CONFIG --receive-one 60 --report NEW_PRIVATE_REPORT`. Authenticate
   only after the account approval prompt; give the separate `receive` room consent.
   If registration is required, the existing separate approval and legitimate phone
   confirmation remain mandatory. Rejections do not trigger another login attempt.
4. Confirm the tool reaches Booking → CHECKIN → LOGINLIST for the configured account.
   Wait for READY; subscription is established before that output.
5. Send exactly one controlled text in the selected quiet room using the official
   client. Sculk sends nothing. Other-room ordinary messages are filtered; malformed
   or unknown events, lag, cancellation, transport closure and expiry fail validation.
6. The first selected-room text must have valid positive log/sender IDs and a server
   Unix timestamp within 300 seconds of local time. This is an explicit clock/freshness
   policy, not a researched server guarantee. Room/type/ID parsing is source-backed.
   No content matching or global sender-account identity inference is performed.
7. The CLI reports static success and disconnects. Its report adds only
   `controlled_receive_verified`; it records no body, room, sender, account or log ID.
   A passed run proves this one owner's observed path, not universal compatibility.

--receive-one accepts 1..300 seconds and is mutually exclusive with --listen.
Default timeouts and the local session lease still apply; a long window may expire
rather than silently refresh/reconnect. Ctrl-C cancels the operation and closes the
session. This validation mode does not load history, run recovery loops, mark read,
send a message or perform moderation. A quiet room and operator control are needed
because the first matching fresh text is not cryptographically tied to an external
content challenge. No private content is printed for correlation.

SDK recovery uses only already-approved, still-valid credentials supplied through
an explicit connector. It does not re-run password acquisition/device approval,
rotate identities or force device replacement. Expired/rejected credentials and
ambiguous LOGINLIST timeouts require intervention; a coordinator with a permanent
failure cannot be restarted silently. See recovery.md for processing boundaries.

## Phase 8 owner execution and diagnostic evidence — 2026-10-29

No live test was performed in this environment. Phase 7 exists locally at full
commit `3d0325e4b3d692666654234c2ce06dc48586e93e`; GitHub main was still `6476179`
when inspected. Phase 8 uses the recovered local code rather than reconstructing it.

The smallest missing prerequisite is an owner-prepared private configuration and
interactive approval session with permitted network access. The current environment
has no configured account credentials/approval or owner-verified key/profile settings,
no Kakao HTTP destination grant and no raw-TCP domain/IP grants. A copied public
key fixture is not trusted production key provenance. Do not provide passwords or
tokens in chat, source, command arguments or reports.

On a trusted terminal controlled by the account owner:

1. Prepare the existing 0600 configuration with the exact expected account ID,
   email, consistent accepted Android profile, stable device-file path, independently
   verified public DER key/fingerprint, approved CONNECT proxy and exact endpoint
   allowlist. Include numeric `test_room_id` for the quiet authorized test room.
   Permit the HTTPS authentication origin and Booking/GETCONF, advertised CHECKIN
   and assigned chat routes through the supported network policy. Discovered endpoints
   remain untrusted and must pass the allowlist; a policy failure is not permission
   to use a fallback route or repeat authentication automatically.
2. Run local preflight, using a NEW report path:

   ```sh
   cargo run -p sculk-auth-client --features live --locked -- --dry-run /ABSOLUTE/private/config.json --report /ABSOLUTE/private/preflight-new.json
   ```

   This performs no network operation or device-identity creation. Configuration/key
   bits mean local parsing, public-key format and matching configured SHA-256 bytes;
   they do not attest real-world key provenance, route access or account compatibility.
3. For the actual explicitly authorized test, omit refresh/listen/history modes:

   ```sh
   cargo run -p sculk-auth-client --features live --locked -- --live /ABSOLUTE/private/config.json --receive-one 60 --report /ABSOLUTE/private/live-new.json
   ```

4. Approve the account and selected room separately, enter the password at the
   hidden terminal prompt, and complete legitimate phone/device confirmation only
   after the separate registration-approval prompt if required. Approval codes are
   displayed solely in the deliberate controlling-terminal verification UI, never
   diagnostic streams or reports. A rejected operation is terminal; inspect the
   sanitized result before any new owner-authorized run.
5. Inspect the individual GETCONF/CHECKIN/LOGINLIST milestones. The tool now performs
   read-only CHATINFO for the selected room and checks the echoed exact room ID before
   READY. It subscribes before that query so buffered pushes retain explicit lag.
   No CHATONROOM, read mark or room-entry mutation is used.
6. Only after READY, send one controlled text from the official client in the quiet
   authorized room. Sculk sends nothing. It validates exact log/sender/room IDs,
   text type and the existing +/-300-second timestamp policy; no content/IDs are
   printed. Unsupported/malformed events, lag, timeout, cancellation or stale metadata
   fail the receive milestone. This remains first-matching-message validation, not
   a cryptographic content challenge or proof of global sender identity.
7. The tool attempts checked local shutdown, retains a primary reception failure
   while recording shutdown separately, writes the sanitized report and exits.
   Ctrl-C cancels work; an interrupted/unconfirmed close is not reported as clean.

Report schema version 2 retains `mode`, `last_stage`, `outcome`, `failure_category`,
`live_connection_verified` (LOGINLIST only) and `controlled_receive_verified`. It adds
`milestones` booleans: configuration, server_key, https_authentication,
device_registration_approved, getconf, checkin, loginlist, selected_room,
controlled_message and shutdown. False means no success evidence was established;
registration approval can remain false when not requested. The last failed operation
is preserved even if later shutdown succeeds. An outcome of completed covers the
requested mode only; --live without --receive-one cannot establish controlled reception.

`server_status` and `http_status` contain only known typed status fields, otherwise
null; they never contain account IDs or raw responses. Dial permission/refusal/reset/
timeout categories are separate static labels. Generic HTTP/TLS failures remain
honestly combined where the existing provider cannot distinguish them. Unknown error
sources are not formatted to stderr. Local error explanations are compile-time static
strings. Reports are exclusively created owner-private files and refuse overwrite.

A successful HTTP authentication, LOGINLIST, selected-room query, controlled receive
and local close are separate evidence. AsyncWrite shutdown completion is a local
transport result, not a server logout acknowledgment or recipient-delivery claim.
All live milestones remain untested in the Phase 8 development environment.


## Direct TCP and the controlled send stage

Existing private JSON configurations select HTTP CONNECT by default.
Set `"connection_mode": "direct"` and omit both `tcp_proxy_host` and
`tcp_proxy_port` to choose system DNS and outbound TCP on an authorized route.
Either mode requires an exact `allowed_endpoints` list that covers Booking and
each independently approved server-assigned destination. A route failure stops
the attempt. Apply any network-level address restrictions at the host firewall
or approved egress provider.

After independently validating routing, credentials, protocol profile and
controlled reception, the account owner can invoke the single-message check.
Use the private configuration and text file described in [messaging](messaging.md).

```sh
cargo run -p sculk-auth-client --locked --features live --   --live /absolute/private/config.json --send-one 5 --report /absolute/private/send-report.json
```

Complete the interactive account flow and confirm the shown room and escaped
message in the controlling terminal. The report's `milestones.write_acknowledged`
flag records a correlated peer acknowledgment. This uses the historical basic
WRITE profile and requires owner testing of current server acceptance.

## Executable checks and one-command validation

Build the executable with the live-validation feature. sculk auth check
reports missing or invalid account identity, client-profile fields, device
file, key file and fingerprint, allowlist and selected room. An absent device
file is reported without creating one. Registration, when required, still asks
for separate approval. A matching fingerprint checks the supplied key bytes
against the owner-supplied value. Stated profile validation is an operator
attestation based on live results.

sculk auth preflight accepts the route settings independently of account,
device and key settings. It checks only the configured DNS/TCP or CONNECT
routes. The stage report distinguishes an open route from account and LOCO
milestones.

Run the read-only, receive and single-send checks above before trying a script
command. Prepare a mode-0600 text file containing the trigger, for example
!ping followed by one newline. Choose a dedicated authorized test room. Start
the bot validator, confirm the account and exact room in the terminal, confirm
script WRITE permission, then wait for live/validation-ready before sending
the trigger from another authorized test client.

~~~sh
sculk --config /private/sculk.toml run --live /private/auth.json \
  --validate-command /private/trigger.txt --report /private/bot-report.json
~~~

The validator has a 90-second receive window after room verification. It reports
command dispatch and the correlated acknowledgment separately. It never resumes
a failed validation by replaying the trigger. Review the peer-visible outcome if
delivery is unknown. Start continuous operation only after testing the specific
profile, transport and room. [Ubuntu service setup](ubuntu.md).

### Automatically assigned tablet routes

A direct Android Tablet profile can set `follow_assigned_endpoints: true` after explicit operator approval. Only the fixed TLS Booking endpoint must be preconfigured. CHECKIN uses the exact port advertised by verified Booking (443, 995 or an unprivileged port), and chat only from the authenticated CHECKIN response on TCP 10009, with the existing pinned-key GCM and fixed `kakao.com` TLS verification. Automatically assigned routes resolve once, filter out private/special IPv4 and all IPv6 addresses, bound the number of results, and connect only to the checked public IPv4 addresses. Mixed A/AAAA DNS results no longer reject usable IPv4 addresses. No arbitrary route, proxy fallback, certificate bypass, or trust-on-first-use is permitted. Explicit static allowlists remain the default for existing CLI/proxy/legacy configurations; preflight still probes only explicitly listed destinations. Live availability remains unverified.
