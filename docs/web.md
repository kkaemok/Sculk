# Optional web management

Sculk embeds a small HTML, CSS and JavaScript application. The `web` feature
uses Axum and includes `live-validation`. CLI-only builds retain the terminal
flow without linking the web listener. The web frontend passes owner decisions
to the same Android provider, device lock, LOCO connector, script compiler and
durable runtime as the CLI.

```sh
cargo build -p sculk --release --locked --features web
target/release/sculk --config /path/to/sculk.toml init
target/release/sculk --config /path/to/sculk.toml web
```

Create the configuration directory before running init. Add this local-only
listener to the generated configuration.

```toml
[web]
enabled = true
bind = "127.0.0.1"
port = 8080
session_timeout_minutes = 30

[live]
checkpoint_dir = "private/checkpoint"
```

Open `http://127.0.0.1:8080` on that machine. Bind loopback only for HTTP. Remote
management requires a dedicated HTTPS origin and an explicitly trusted reverse
proxy. The socket peer must be that exact IP and the proxy must overwrite
`X-Forwarded-Proto` with the single value `https`. Set the `Host` upstream to
the canonical public authority. The Sculk-to-proxy hop is plaintext, so keep it
on a trusted, isolated host or container network. Firewall the app port to that
proxy. Direct app TLS and automatic certificate issuance are unavailable.
[Hydrodactyl setup and HTTPS example](../deploy/hydrodactyl/README.md)

```toml
[web]
enabled = true
bind = "0.0.0.0"
port = 8080
public_origin = "https://sculk.example.com"
trusted_proxy = "10.1.0.2"
session_timeout_minutes = 30
```

An unconfigured web panel prints a single-use setup token to the private host
console. Its ten-minute lifetime is process local. You can also configure the
administrator from the CLI before the first web start.

## Panel workspace

Overview shows the running bot, process metrics, session health and authorized
room scope. Console shows bounded sanitized runtime activity and protocol
metadata. The browser and hosting consoles run the same `sculk` commands. Use
Tab to complete a command and the arrow keys to recall commands accepted
without arguments. Browser command history is local to the active page session.
Clearing the view affects only that browser. Download a sanitized report using
**Console → Export sanitized JSON**. It includes the full build commit and
excludes command inputs, command results, credentials and message bodies.

Rooms allows explicit selection from the verified listing and shows partial
results when the server reports them. Scripts opens the shared script directory
in the editor. Save before validating to include current edits. Settings holds
appearance, language, administrator password, runtime policy and updates. The
browser stores only the theme and language preferences. Staging an update leaves
the process running and displays which version is waiting for restart.

## Account authentication status

The Account page keeps the last submission, current stage, timestamps, LOGINLIST
write state, and durable recovery restriction visible while it polls. Use
**Refresh** if the last status read failed. If a submission response was lost,
check status before deciding whether to give a new approval. Passwords are
submitted only once per approved browser action. Once the account is verified,
use **Manage rooms** to continue to room selection.

The local administrator sign-in cooldown, network preflight cooldown, account
start cooldown, and durable recovery intervention have separate labels. A
provider HTTP status or LOCO code is shown separately when available. The recovery
ledger remains read-only in the Account page and the console. Use
`sculk account status` or `sculk account recovery status` to inspect it.
[Recovery and operator procedure](recovery.md)

The panel embeds JetBrains Mono v2.304 under the SIL Open Font License and uses a
local system fallback for glyphs such as Korean. The browser uses no remote font
service. [Font license](../apps/sculk/src/web/assets/JetBrainsMono-OFL.txt)

To reproduce the Account-page regression tests with local fixtures, build
with `--features web` and run
`CHROMIUM_PATH=/usr/bin/chromium node scripts/web-auth-smoke.cjs target/release/sculk`
with Playwright installed.

With the Debian Egg image installed locally, run
`python3 scripts/hydrodactyl-account-smoke.py target/release/sculk` to check
both account status commands through the Egg's non-TTY stdin. The test uses
a temporary fixture and runs the container with networking disabled.

## Administrative console

Enter `sculk help` in the **running** process's stdin. The Egg uses its
server console for stdin. Start the bundled Docker image with `-i` and use
the attached terminal or `docker attach`. The leading `sculk` identifies an
administrative line. Quote arguments that contain spaces. The parser accepts
Unicode and passes no commands through a shell. Stdin EOF leaves web and live
services running. In offline mode EOF still ends the interactive simulation.

```text
sculk status
sculk version
sculk syntax search "member nickname"
sculk script check --json
sculk script reload
sculk account status
sculk rooms list
sculk bot stop
sculk bot restart
```

| Command group | Running console behavior |
| --- | --- |
| `help`, `version`, `status`, `doctor`, `syntax` | Shared help and read-only diagnostics. |
| `script list/check/commands/reload` | Inspects the configured scripts and reloads the active program. A failed reload preserves the active program. |
| `account status/disconnect`, `auth status` | Inspects or disconnects the current account. A terminal-owned live run ends after disconnection. |
| `auth check/preflight` | The web console uses the saved profile. Network preflight requires `sculk auth preflight --confirm`. |
| `rooms list/info`, `protocol status/monitor/stats` | Reads verified room information and sanitized protocol diagnostics for the existing process. Web room data comes from the current verified listing. |
| `bot start [ROOM_ID ...]`, `bot stop/restart` | Controls the web runtime on its existing verified connection. Console starts and restarts are read-only. Restart retains the enabled room scope. |
| `password status/set/reset` | Reports panel password state and directs setup or changes to the browser. |
| `update check/apply` | For managed native Linux deployments. Checks for an update or stages a verified release for the next restart without switching the running executable. |
| `init`, `run ...`, `web` | Use the native CLI or hosting panel for these process and release boundaries. The internal release probe remains packaging-only. |

A fresh KakaoTalk login, device registration, live test writes and write
approval still use the owner-authorized browser or dedicated native CLI flow.
The running console operates on one already verified account. Standalone
terminal invocations do not attach to a separate running process. Use its
stdin for runtime-scoped operations. Treat access to the hosting console as
administrative access.

### Change the administrator password while running

In the browser, open **Settings → Administrator password** and enter
the current and new administrator passwords. Successful changes replace the
verifier atomically and expire the administrator browser session and any
outstanding setup token. Sign in with the new password. The existing verified
KakaoTalk account is separate.

If locked out, enter `sculk password reset` in the private server console.
It prints a five-minute, single-use **setup token**. Reload the sign-in page,
select **Use an administrator reset token**, and enter the token and a new
administrator password. With no configured administrator, `sculk password set`
issues a fresh token for the initial setup screen. Keep console logs private
while the token is valid. Keep all passwords in the browser password fields.

### Manage the administrator password locally

Run these commands as the same OS user that runs the web panel. They resolve
`private/web-admin.json` beside the selected TOML file. The browser and CLI use
the same password policy and salted PBKDF2-HMAC-SHA256 verifier with 600,000
iterations. Passwords must be 14–256 UTF-8 bytes without control characters.

```sh
sculk --config /path/to/sculk.toml panel password status
sculk --config /path/to/sculk.toml panel password set
sculk --config /path/to/sculk.toml panel password reset
```

`status` works while the panel runs. Stop the panel before `set` or `reset`.
They hold the same `private/web.lock` as the web process and fail if the state
is in use. Each change writes an owner-private verifier by atomic replacement.
After restart, previous administrator sessions and setup tokens are invalid.
A bot hosted by the web process also restarts when you restart that process.
These commands operate only on the panel administrator verifier.

`set` prompts twice with hidden input. `reset` generates a password from 32
random bytes and displays it once through a controlling terminal. Use a private
terminal with session recording disabled. For automation, pipe one UTF-8
password from your secret provider into `panel password set --stdin`. The
command reads to EOF and accepts an optional final LF or CRLF. Keep the value
out of command arguments, startup settings and shell history.

With systemd, stop the web service and run the command as its service user.
An enrolled encrypted systemd credential can supply the pipe. With Docker,
stop the web container and use a one-shot container with the same volume and
runtime UID. For the layout used by the bundled image, run:

```sh
docker run --rm -it --log-driver=none \
  -v /path/to/private/sculk:/var/lib/sculk sculk-web panel password set
```

For a managed Docker deployment, use `-i` and `panel password set --stdin`
with input piped from the secret provider. Keep the panel stopped until the
helper exits. [한국어 Hydrodactyl 안내](../deploy/hydrodactyl/README.md#중지-상태에서-cli로-관리자-비밀번호-설정)

The browser uses an expiring SameSite=Strict, HttpOnly cookie. HTTPS uses the
`__Host-sculk` name and Secure flag. A new login rotates the cookie and revokes
the old administrator session. Every state change is same-origin and mutations
after login require the session CSRF header. The listener limits concurrent
connections, headers, request bodies, connection time and password attempts.
Strict response policies block framing, cache storage and remote assets.
Browser fields and private approval data remain in transient page memory.

## Account and script operation

The web profile is the ordinary private auth JSON at `private/auth.json`. CLI
owner probes can use this same file, with the same device and lock. Only the
registered device name and identity availability are returned to the browser.
The managed key path, device path and profile attestation are controlled by
Sculk. An administrator must supply independent key provenance and the approved
route list. An existing device configuration cannot be reassigned to a
different account or profile through the browser. When editing an existing
operator-owned CLI profile placed at the managed location, Sculk retains the
configured device path and the existing key path for the same fingerprint. The first-use registration
sequence requires approval before challenge creation and uses the existing
bounded confirmation and login operations. Its code appears only to the
authorizing administrator session.

The single handoff connects the probe session to the production runner on
activation. GETCONF, CHECKIN, LOGINLIST identity, selected-room verification,
receive, send and command dispatch have independent results. The room metadata
check validates the selected room ID and read response. The protocol evidence
does not establish server management roles. The browser can retrieve a bounded
account room listing and a partial or complete member snapshot for the selected
room. The test room can be selected after login without entering an ID.
For normal web bot operation, explicitly select up to 16 listed rooms and
approve that scope before starting. The account session is shared, with
independent room checkpoints and write fences. Approved rooms can be enabled
or disabled while running. Re-enabling starts at the current live watermark
under the live-only policy; no old messages are replayed into scripts.
Controlled command checks remain bound to the selected test room.

One-shot send review freezes the exact destination and text behind an expiring
one-use ticket. The write ledger stores only its room and outcome and is
committed before transmission. Ambiguity blocks another web test write and the
write-enabled bot until the operator reviews the result after disconnecting.
The separate controlled-command flow invokes the existing executable command
fence. Before authorizing a command test, review the loaded script and the
expected effect. Sticky write policy still requires consent for each run.
Owner attestation is available only after successful identity, room, fresh
message and correlated send checks on the same configuration.

Script operations use descriptor-relative access, bounded filenames and sizes,
regular-file checks and symlink and hardlink rejection. Save and rename detect
a changed version and require reopening. Reload validates and compiles a
replacement through the same compiler at the existing event boundary. A
failure keeps the previous program. File-manager edits can be validated and
reloaded in the browser. The highlighted editor, compiler diagnostics,
line navigation and search are bundled in the binary. Browser autocomplete
is still limited. The `sculk syntax` CLI remains available for discovery.

Diagnostics retain a bounded protocol metadata ring with command, sizes,
latencies and correlation outcomes, omitting raw packets, credentials, codes,
message bodies and room or member identifiers. The status page uses bounded
polling, which pauses to a slower interval in background tabs. Its displayed
counts come from the runtime or OS. Approval codes and test previews are
separate owner-only responses and are excluded from reports. Sign out before
sharing access to an open browser. A party who controls the hosting
environment, reverse proxy or browser can observe or replace the local process
or page and belongs to the trust boundary.

## Container without a hosting panel

For Hydrodactyl or Pterodactyl, import the Egg to install a verified precompiled
Linux binary without building on the deployment host. Use `SCULK_VERSION` to pin a published stable release. [Panel installation and migration](../deploy/hydrodactyl/README.md)

For standalone Docker, run the optional build from a clean checkout. Mount an owner-private
state directory writable by UID 1000. Configure the HTTPS proxy as described
above. Use the same volume for initialization and start.

```sh
docker build -f deploy/container/Dockerfile -t sculk-web .
docker run --rm -v /path/to/private/sculk:/var/lib/sculk sculk-web init
# Edit sculk.toml in the mounted directory and configure a trusted reverse proxy.
docker run --name sculk -p 127.0.0.1:8080:8080 \
  -v /path/to/private/sculk:/var/lib/sculk sculk-web web
docker stop sculk
```

The Overview shows the running Sculk version. Settings → Updates exposes
the release channel, pin, verified available version, and any pending restart
on managed panel deployments. Checking is read-only. Staging uses the same
verified updater as `sculk update apply` and takes effect after a restart.

In a managed network that requires a private registry CA, supply the independently
trusted build CA with `docker build --secret id=cargo-root-ca,src=/path/to/ca.pem`.
The build CA is used only for Cargo dependency downloads and stays out of the
final image.

A stable app port mapping does not configure the certificate or reverse-proxy
trust. Entrypoint execution forwards SIGTERM directly to the native binary.
Native Linux CI builds the web feature on x86-64 and AArch64. Panel deployment,
actual KakaoTalk compatibility and an Oracle soak require their own tests.
[Ubuntu and SSH](ubuntu.md) · [Hydrodactyl/Pterodactyl Egg](../deploy/hydrodactyl/README.md)

### First-use room discovery

The web profile may leave the selected room ID blank. After explicit account consent and the existing exact account identity and secure route checks, the browser lists the account's rooms without enabling writes, script dispatch, member snapshots, receive tests or attestation. Select an observed room and explicitly approve it. The current session checks CHATINFO for that exact room, persists its decimal ID without floating-point conversion, and only then enters the selected-room test workflow. The bounded list may be partial; optional names are obtained from a limited number of read-only CHATINFO requests. No automatic join or activation occurs. Existing profiles with a room and CLI workflows retain their behavior. The exact account ID, trusted public key and authorized endpoints are still required.

### First-use account discovery

The web onboarding form no longer requires a manually entered numeric account ID. The fixed HTTPS provider requires a positive exact userId on a successful first owner-authorized login. The existing CHECKIN/LOGINLIST identity checks use that identity, and only after LOGINLIST succeeds is the private profile pinned to it. Subsequent logins must match it. CLI and service profiles still require an explicit positive account ID. Account discovery is forbidden with a preselected room or prior live attestation. No password or token is persisted. Basic login and advanced connection settings share one email field. Saving settings validates them. The independently trusted production key and exact route allowlist must still be provisioned by the operator; no fixture or unverified route is promoted to production trust. Documented profile metadata is prefilled, not live-verified.

New browser Tablet/Direct TCP profiles default to the authenticated assigned-route policy (explicit approval on save); only `booking-loco.kakao.com:443` is required in the fixed route list. No guessed chat hostname or port entry is required. An operator-supplied trusted key remains necessary. See authentication.md for restrictions and live verification status.

### Reference preset and activation

A fresh browser profile can use the bundled public-source RSA reference key, pinned to SHA-256 `c64be379ff4333c91346e7d8685ab11c0ab15cf46183f5316853eb9ae4f1d3ed`, with the documented Android Tablet metadata and authenticated assigned direct routes. The preset requires separate explicit operator consent and never replaces an existing profile. The key's source is Agent Messenger/OpenKakao (see THIRD_PARTY_NOTICES.md); its current real-server validity and independent production provenance remain unverified. Advanced manual configuration is retained. The key is checked against its pinned digest and the protocol's existing authentication remains in place. No live login is implied by saving a preset. Read-only continuous activation needs verified account and selected room, not a test write. Write-enabled continuous activation still requires the existing successful receive and acknowledged-send checks, owner attestation, enabled host policy, no unresolved test write, and explicit run authorization. Host policy changes are read from disk without a panel restart. Disconnect and clear the selected room to choose a new one on the next login without changing account or key.

Connection failures are included in sanitized diagnostics and the overview, with typed route denial categories, denied port and numeric server/HTTP status when available. No peer body, address, password or token is exported. CHECKIN uses the actual verified Booking-advertised port (443/995 or unprivileged ports), not a guessed fixed port; the chat port remains 10009. Mixed DNS answers are filtered to eligible public IPv4 addresses before dialing.

A single account-session monitor sends bounded PINGs before and after bot
activation. It continues during room selection, compatibility checks and
asynchronous script work. The authenticated account and the management cookie
have independent lifetimes. The receive test ignores unrelated pushes and
non-text messages while requiring a validated fresh text message in the selected
room. Unknown write outcomes remain fenced. [Recovery](recovery.md)

The overview provides Start/Stop bot, selected-room reply consent, active script filenames and optional test sends. Web activation does not require a manual compatibility attestation; CLI validation policy is unchanged. A failed startup preparation returns to the connected probe. Stopping a runner or a runtime failure returns to the selected room using the existing in-memory authorized account, without a new password login when its credential remains valid. The durable write fence and unresolved test-send protections remain. The same verified connection returns to the probe when the runner stops while the transport is healthy.

An explicit web Start begins at the selected room's current authenticated CHATINFO watermark if the durable write-attempt boundary is already covered by the committed cursor. Messages received while the bot was stopped are not replayed. Pending write attempts still require strict recovery, and reconnects within the running bot retain the existing history reconciliation. This policy is superseded by the live-only default described below. Failed SYNCMSG parsing reports only known BSON field types, without message text or identifiers.

Web live message dispatch is best-effort: a valid, newly observed message may be dispatched even if its predecessor is absent or differs from the last processed ID. Malformed messages are skipped with a diagnostic rather than causing history requests. Older and duplicate IDs remain suppressed, room binding and write fences remain enforced, and actual reconnect/queue-lag handling now follows the live-only default described below. This mode does not promise gap-free delivery or replay of unobserved messages. The CLI also uses the live-only policy.

Normal live runs (web and CLI) no longer automatically request SYNCMSG, including reconnects and queue lag. They resume from the authenticated room watermark after reconnect and process retained queued pushes after lag; no offline commands are replayed. The monotonic cursor and durable attempted-write fence still suppress old or already attempted events. The explicit SDK synchronization API remains available independently. When both statistics and storage are enabled, live statistics are restored from and saved to the SQLite state database (schema version 3). A bounded room snapshot is saved after completed message dispatch; no message bodies are stored. Older releases cannot open a version 3 state database without migration or a backup.

### Room management

The Rooms view presents listed account rooms equally, with name, exact ID, member count when available, and an enable switch. Overview displays the selected or active room identities before a bot start. Advanced connection settings can save up to 16 operating room IDs separately from authentication in the private `web-rooms.json` file; this preference is not authorization. Login still works with no configured operating rooms. Test sends require explicit review of a target room and exact message; during normal bot operation they are serialized through the active shared session, existing rate policy, and the durable test-write ledger. Read-only or disabled rooms cannot receive runtime test sends. Uncertain writes must be reconciled before another test.

### Independent account and management lifetimes

Once account identity is verified, closing the browser, signing out, or the administrator cookie expiring does not cancel the account job or the running bot. A fresh administrator login takes over the verified job; previous session review tickets are discarded. Stop bot suspends scripts without disconnecting the account. Disconnect account cancels both. Incomplete authentication and registration still require the original administrator session. Process shutdown and provider-enforced authentication failures can terminate the account connection; no account password is persisted.

The CLI and web runtimes share the same restart-resistant connection budget.
Known credential expiry may use the validated provider refresh path once per
credential generation. An open circuit, account rejection, revocation or a
failed renewal requires operator intervention. The web job reports stage and
category without exposing credentials or private server payloads. [Recovery](recovery.md)
