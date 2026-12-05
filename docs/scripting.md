# Sculk scripting

`sculk-script` is a small, compiled Skript-inspired language above `sculk-bot`.
It works offline with synthetic events and explicit mock outbound adapters. It
adds no authentication, connection ownership or verified live KakaoTalk sending.

## Quick start

```sh
cargo run -p sculk-script-bot --locked
cargo test -p sculk-script --locked
cargo bench -p sculk-script --bench runtime --locked
```

The example loads actual `hello.sculk` and `commands.sc` files from
`examples/script-bot/scripts/` at startup. Edit those files and run again, or use
the Rust loader below for your own files. It feeds five synthetic messages,
prints `User (synthetic)` / `Bot (mock)`, then drains and disconnects its local
source. `MockAccepted` means no real server received anything.

```text
User (synthetic): 안녕
Bot (mock): 안녕하세요!
User (synthetic): /ping
Bot (mock): Pong!
User (synthetic): !ping
Bot (mock): Pong!
User (synthetic): >>greet Sculk
Bot (mock): Hello, Sculk!
```

Both `.sculk` (recommended) and `.sc` use **one lexer, parser, compiler and runtime**.
Extensions are case-sensitive; other extensions are rejected. There is no legacy
mode, extension-specific grammar or runtime source evaluation.

## Layout, literals and comments

Use four spaces per indentation level; indentation tabs, unexpected jumps and
empty blocks are errors. Blank lines and `#` comments are ignored. `#` inside a
quoted string is data. UTF-8 and CRLF source are supported. Keywords are lowercase.

Strings use double quotes and support `\n`, `\r`, `\t`, `\"`, `\\` and `\%`.
Write Unicode directly; other escape forms are unsupported. Literals also include
`true`, `false` and signed 64-bit decimal integers, including `-9223372036854775808`.
Overflow is rejected. No floating-point conversion is used for identifiers.

## Events

```vb
on message:
    if message is "안녕":
        reply "안녕하세요!"
```

Supported headers map directly to existing bot events:

| Script header | Existing bot notification |
|---|---|
| `on message:` | Typed real-time incoming message |
| `on connection:` | Local session state / terminal loss observation |
| `on synchronization:` | Explicit room/checkpoint/gap snapshot |
| `on unknown:` | Preserved unknown or malformed client packet |
| `on lag:` | Explicit lost-packet count notification |

Connection and synchronization notifications come from the host. The script context
exposes only fields valid for the event. Unknown packets remain intact in the bot
context, with no script access to raw packet bodies. See the event inventory below
for membership observations, content filters and fixture availability.

General event handlers execute in registration order before a matching command,
following the bot's FIFO policy. `on message` also sees command text. A `stop`
stops only that script handler, not other handlers or command dispatch. Handler
failures are reported through the normal bot error system and do not replay work.

## Commands, prefixes and aliases

```vb
options:
    prefixes: "/", "!"

command ping:
    aliases: p, 도움말
    trigger:
        reply "Pong!"

command greet <name>:
    prefixes: "!", ">>", "봇아 "
    trigger:
        reply "Hello, %arg-1%!"
```

`options` may appear once before handlers; its only property is `prefixes`.
Defaults apply to that file. Each command needs one nonempty `trigger:` block.
Properties use the same indentation as `trigger` and may appear before or after it.

Prefix precedence:

1. Explicit punctuation prefix in the declaration, such as `command /ping:`.
2. A command's `prefixes` property.
3. That file's `options.prefixes`.
4. Compiler/framework fallback, `!` by default.

Convenient explicit headers include `/ping`, `!help`, `?info`, `.status` and
`>>debug`. Use quoted properties for word prefixes or meaningful whitespace:
`prefixes: "봇아 "` matches `봇아 greet`. An explicit header plus a different
`prefixes` list is a compile error. A redundant identical singleton is accepted.
Comma-separated prefix strings are preserved exactly, without trimming.

Prefix matching belongs to **sculk-bot**, not a script dispatcher. A startup-built
byte trie selects the longest matching prefix globally, then one hash lookup
selects the complete command/alias name. It never falls back to a shorter prefix
because a name was unknown. `!pingextra` cannot invoke `!ping`. Prefix matching is
exact, including case/whitespace. At most 128 unique prefixes of 64 UTF-8 bytes,
16 per command, are registered. Control characters are rejected.

Empty prefixes are refused unless the host sets `Limits.allow_prefixless = true`.
Installation then explicitly opts the consuming bot into prefixless commands.
An empty prefix is the fallback after any longer registered prefix, including the
bot's default. Ordinary text may therefore become an unknown-command notification.

Names and aliases are 1..64 UTF-8 bytes of Unicode alphanumerics, `_` and `-`.
Script declaration/argument names are word tokens: an ASCII digit at the start
is parsed as an integer, so those names must start with another name character. Combining marks are not standalone
name characters; there is no Unicode normalization. Set both `Compiler` and
`Bot::Config` case sensitivity consistently; default is case-sensitive. When false,
Unicode lowercase is used, without locale rules or full Unicode case folding.
Aliases share one handler, arguments and permissions. Colliding `(prefix, name)`
pairs, repeated aliases and ambiguous definitions across loaded files fail during
compilation. Conflicts with preexisting native commands fail during installation.

A host can set room-specific prefixes through the bot registry. Room prefixes
replace command prefixes in that room. Native and script commands share the
same name lookup and ambiguity checks. [Configuration](runtime.md).

## Arguments and permissions

`<name>` declares a required positional argument, up to 64. Read it as `arg-1`,
`arg-2`, etc. Missing required values fail before any script effect. References
beyond the declared positions fail at compile time. Extra arguments are accepted
but have no additional named script positions. Names must be distinct.

```text
!greet "John Smith"
!greet '한글 😀'
```

The existing bot parser handles whitespace, both quote styles, concatenated
quoted/unquoted segments and backslash escaping. Its 16 KiB input / 64-argument
bounds apply unchanged. Script source strings themselves use double quotes.

Optional permissions reuse the host registry:

```vb
command private:
    permissions: "commands.private"
    trigger:
        reply "Authorized"
```

The Rust host must register those permission IDs/defaults and grants before
installation. Scripts cannot grant permissions, invent server roles or change
the permission store. The bot checks all requirements before invocation; direct
trusted-host execution also checks context permissions. Event handlers have no
implicit command permission requirement, so a host must review their allowed
effects and outbound adapter. No live sender is installed by default.

## Expressions, variables and control flow

| Expression | Type / availability |
|---|---|
| `message` | Full message string in message/command handlers |
| `sender`, `sender-id` | Exact signed 64-bit sender in message/command handlers |
| `room`, `room-id`, `event-room` | Exact signed 64-bit room in message/command/synchronization handlers |
| `arg-N` | String at a declared command position |
| `"text"`, integer, `true` / `false` | Literal string / integer / boolean |
| `{_name}` | Previously assigned local value |
| `{global::name}` | Shared integer counter with a default of zero |
| `message-id`, `message-type`, `sent-at` | Exact log ID, wire type and Unix-second timestamp in message handlers |

Unavailable contexts fail at compile time where known. A typed non-text incoming
message can still lack text; evaluating `message` then returns a runtime context
error rather than fabricating an empty string.

```vb
on message:
    set {_text} to message
    set {_답변} to "unknown"
    if {_text} is "hello" or {_text} is "hi":
        if sender is 42:
            set {_답변} to "Hello, operator"
        else:
            set {_답변} to "Hello"
    else:
        stop
    reply {_답변}
```

`is` / `is not` compare values of the same type. String equality compares exact
UTF-8 text. `and` / `or` require booleans and short-circuit; precedence is comparison,
then `and`, then `or`. Parentheses group expressions. An `if` condition must be
boolean. It can be followed by else if and else branches. Nesting is bounded.

Locals use `{_name}` with Unicode alphanumerics/underscore after the initial `_`.
Assignment defines a value or replaces an existing value of the same type. Using
a local before assignment, changing its type or reading a branch-local outside
its branch is an error. Assigning an outer local inside a branch updates it.
All slots belong to one invocation and are released afterward; immutable compiled
programs can be shared by concurrent bots without sharing local values.

## Interpolation and effects

```vb
command greet <name>:
    trigger:
        set {_name} to arg-1
        reply "Hello, %{_name}%! Your sender is %sender%."
        send "Received %arg-1%" to event-room
```

`%expression%` placeholders are parsed and type-checked during compilation, then
stored as reusable segments. Strings, integers and booleans can be interpolated.
Use `\%` for a literal percent; empty/unclosed/unknown placeholders are errors.
Runtime arguments and variable text are appended as data and **never reparsed**.
Nested placeholder delimiters are unsupported.

Effects are `reply <string expression>`, `send <string expression> to event-room`,
`set {_local} to <expression>` and `stop`. Both messaging spellings use exactly
`Context::reply` and the host's explicit outbound adapter; there is no arbitrary
target-room send, script-owned connection, live WRITE adapter or automatic retry.
Empty/NUL/oversized outbound text is refused by the existing bot adapter boundary.

## Rust loading and runtime limits

```rust
use sculk_script::{Compiler, Limits};
use sculk_bot::{Bot, Config};

let compiler = Compiler::new(Limits::default());
let program = compiler.load_files(&["scripts/hello.sculk", "scripts/commands.sc"])
    .expect("valid startup scripts");
let bot = Bot::new(Config::default()).unwrap();
let bot = program.install(bot).expect("compatible registrations");
// Configure Outbound before install, then run with a bounded EventSource/cancellation.
```

Compiler errors are a `Vec<Diagnostic>`; applications should print each safe
diagnostic or convert that collection into their own startup error type. See the
example's explicit handling. `compile(&[Source { filename, text }])` avoids file
I/O. `default_prefixes` changes the framework fallback; `case_sensitive` must match
the bot. Files are loaded synchronously at startup with a byte bound before UTF-8
decoding. The host explicitly chooses trusted paths; scripts have no file loader.

The pipeline is lexer → indentation parser → typed AST → semantic checks →
immutable instructions/templates → existing bot registration. Sources/ASTs are
discarded. Instructions contain only forward jumps; no source tokenization occurs
on incoming events. Installation consumes the startup bot, so failure cannot
expose a partially installed runnable bot. It starts no tasks or I/O.

| Configurable `Limits` field | Default | Hard maximum |
|---|---:|---:|
| `file_bytes` (each UTF-8 file) | 65,536 | 1,048,576 |
| `scripts` | 16 | 128 |
| `depth` (blocks and expressions) | 16 | 64 |
| `instructions` (bundle; includes expression nodes) | 4,096 | 16,384 |
| `steps` (per invocation; includes expression evaluation) | 8,192 | 100,000 |
| `string_bytes` | 16,384 | 65,536 |
| `interpolation_bytes` (also capped by `string_bytes`) | 16,384 | 16,384 |
| `locals` (per handler) | 64 | 256 |
| `handler_time` (includes awaiting effects) | 100 ms | 30 s |
| `diagnostics` | 32 | 128 |

Nonzero bounds are required. Larger explicit string limits do not increase the
bot's 16 KiB outbound policy. Bot queue/body/registration limits remain separate;
the compiler also validates their static metadata limits. Hard ceilings are not
recommended settings for a 1 GB deployment. Defaults bound aggregate source to
1 MiB before compilation, aggregate compiled work, and per-invocation local/output
memory. No timer/background polling occurs for an inactive compiled program.

Runtime checks cancellation, steps and elapsed time during evaluation, yields at
instruction boundaries after bounded work, and applies an async deadline around
effects. It owns no tasks, connections or another dispatcher. Bot cancellation
can drop a handler before its own error is observed. Timeout/cancellation can
leave **partial effects or unknown delivery**; no automatic replay or transaction
rollback is claimed. Event loss/dedup/shutdown follow [bot semantics](bot.md).

## Diagnostics and restrictions

Diagnostics include filename, one-based line/Unicode-scalar column, category and
explanation. Independent errors are accumulated up to the configured cap. Default
Display/Debug never includes source literals, message text, account IDs or raw
adapter errors. `Diagnostic::with_excerpt(source)` explicitly opts into showing
only the implicated line, bounded to 256 characters; source can contain private
literals, so callers must decide when this is safe.

`install_with_errors(bot, sink)` optionally receives bounded metadata per runtime
failure; the sink is synchronous trusted host code and must not block or panic.
Normal bot error handling still receives one handler/command failure. Runtime
errors distinguish context/argument/permission failures, step/output limits,
deadline/cancellation and outbound refusal/unknown delivery. There is no silent
retry, effect rollback or exactly-once guarantee.

Script code operates on its compiled language and registered addon capabilities.
Filesystem, environment variables, arbitrary networking and credentials are
outside that interface. The [typed native addon registry](addons.md) runs
trusted statically linked Rust with explicit capability checks.
Floating point, imports, background timers, and server moderation remain
unsupported.

## Functions and iteration

~~~vb
function greet(name: text) -> text:
    return "Hello, %name%!"

function increment():
    add 1 to {global::messages}

command greet <name>:
    trigger:
        call increment()
        reply greet(arg-1)
~~~

Declare functions anywhere at the top level. They are scoped to their source
file. Call typed functions in expressions, including interpolation, and use
call name() for void functions. A void function can return without a value
or finish its block. Typed functions require a value on each return path.
Each call gets fresh locals. Function arguments use bare names and types
text, integer, boolean or the collections below. Functions can call other
functions and synchronous addon expressions. Network effects and wait belong
in handlers, and event context is passed as explicit values.

Arithmetic uses checked i64 operations. Use +, - (with spaces), *, /, and
mod, with multiplication, division and remainder evaluated before addition
and subtraction. Integer division truncates toward zero. Compare integers
with <, <=, > or >=. Text comparisons support contains, starts with and
ends with. Use not to negate a condition. Evaluation reports division by zero
and overflow as runtime errors.

~~~vb
on message:
    set {_labels} to text-list("first", "second")
    set {_i} to 0
    repeat length({_labels}) times:
        reply item({_labels}, {_i})
        set {_i} to {_i} + 1
~~~

repeat evaluates its integer count once and accepts 0 through 10,000. while
reevaluates a boolean condition before each iteration. Both share the
caller's budget, which also covers nested functions and addon calls. A
function call can nest up to 16 frames. An infinite loop ends with a budget
or deadline error. wait 10 milliseconds suspends the current handler
within its cancellation and deadline limits. It schedules no detached work.

## Typed command arguments and replies

```text
command greet <count: integer> <shown: boolean = true> <name: remaining-text = "친구">:
    trigger:
        if arg-2:
            reply to event-message with "안녕하세요, %arg-3%! Count %arg-1%."
```

Legacy `<name>` stays a required text argument. Typed arguments accept
`text`, `remaining-text`, `integer`, `boolean`, `duration`, `room`, `member`
and `message`. Durations use `ms`, `s`, `m` or `h` and bind exact integer
milliseconds. Room, member and message references validate against the
current event and preserve exact integer values. Required arguments precede
defaults. Text, integer and boolean defaults are explicit source literals,
and `remaining-text` is final. Invalid values stop the command before its
script effects. `sculk script commands` shows command metadata and
`sculk script check --json` produces versioned diagnostics.

Use a property such as `cooldown: 1000 milliseconds` to limit repeated
invocations per room and sender. Aliases share a command's cooldown. The
in-memory cooldown starts again when the program is replaced.

Ordinary `reply` sends room text. `reply to event-message with` constructs a
quoted WRITE and requires the current message. Live quotes share the same
write authorization, rate policy and durable one-attempt boundary as text.
The offline console marks mock quotes separately.

## Collections and counters

text-list(...), integer-list(...) and boolean-list(...) construct
homogeneous lists. item(list, index), length(collection) and contains(list,
value) read them. append(list, value) and remove(list, index) return a new
list that can be assigned back to a local variable. Indexing starts at zero.

text-map(), integer-map() and boolean-map() construct empty maps with
text keys. put(map, key, value) and remove-key(map, key) return updated maps.
Use has-key(map, key) before get(map, key) if the key can be missing.
key-at(map, index) and value-at(map, index) let a bounded loop traverse
entries in key order. Missing keys and out-of-range indices give runtime
errors. Collections are bounded to 128 entries. Map keys are at most 128
UTF-8 bytes. Constructors use the same 16-argument bound as functions.

Read shared integer counters with {global::name}. set {global::name} to 10
assigns a value, add 1 to {global::name} increments atomically, and
delete {global::name} removes it. Separate operations can interleave between
concurrent host invocations. For an atomic increment use add rather than
read, calculate and set. An application can preserve the same counters across
reloads through Compiler::with_globals. The CLI optionally persists them in
SQLite. [Persistence and restart](runtime.md#persistence).

### Scoped and typed state

Use `{global::room::name}` to scope a counter to the current room.
`counter-exists({global::name})` distinguishes zero from an absent counter.
Typed state is separate from counters.

```text
command save:
    trigger:
        set {state::text::room::greeting} to "안녕하세요"
        set {state::integer-list::ids} to integer-list(9223372036854775807)
command show:
    trigger:
        reply state-or({state::text::room::greeting}, "없음")
```

Use `state-exists` to test for a value, `state-or` for a type-checked default,
and `delete` to remove it. Text, integers, booleans and homogeneous lists and
maps use the same types as locals. The shared store has 256 combined entries,
and typed values have independent byte and collection bounds. Individual
reads, assignments, deletions and counter increments are atomic. An enabled
SQLite host saves typed values with counters. `break` and `continue` target
the innermost repeat or while loop and consume the same execution budget.

## Scheduled events

A Rust host can dispatch explicitly room-scoped timers using
`sculk_bot::ScheduledSource`. Scripts may handle an `on scheduled:` event
with the bound room and the host's outbound policy. The CLI currently has no
declarative timer configuration. The checkpointed executable does not
schedule outbound writes outside an admitted message trigger.

## Korean syntax aliases

```text
메시지를 받았을 때:
    메시지가 "안녕"이면:
        "안녕하세요 😀"라고 답장
```

These message, comparison and reply forms use the same compiler, type
checker and runtime as their English equivalents in both script extensions.


## Typed standard library and syntax catalog

Run these commands locally. The JSON format is versioned and uses the same
metadata as the compiler's built-in expression registry.

```sh
sculk syntax list
sculk syntax list --category members
sculk syntax search "message"
sculk syntax info quoted-reply
sculk syntax export --format json
sculk script check --json
sculk script commands
sculk script commands --all
```

The catalog groups canonical syntax by category and lists alternate spellings on
the same row. It records parameters and returned types, event context, capabilities,
availability and base cost. Existing Rust addon registrations also expose typed
descriptors through `Registry::descriptor`. The shipped CLI lists its built-ins.
Compiler diagnostics carry UTF-8 byte ranges and one-based Unicode scalar line and
column positions. Editor completion can use the catalog and those diagnostics.

| Area | Runnable syntax | Source and bounds |
| --- | --- | --- |
| Event objects | `event-message`, `sender-member`, `event-member`, `current-room` | Typed, room-bound when applicable. Invalid event contexts fail compilation. |
| Identifiers | `id of current-room`, `id of sender`, `id of event-message`, `openlink-of(current-room)` | Exact integer-backed types. A room-scoped member ID includes its room in equality. Account, member, room, message and OpenLink IDs have distinct types. |
| Message metadata | `text of event-message`, `type-of(event-message)`, `timestamp-of(event-message)`, `message-reference(event-message)`, `quoted-message(event-message)`, `previous-message-id(event-message)`, `thread-id(event-message)` | SDK fields, including explicit optional values. Thread metadata does not grant routing privileges. |
| Attachment metadata | `attachment-count(event-message)`, `first-attachment(event-message)`, `file-name({_attachment})`, `file-size({_attachment})`, `media-width({_attachment})` | Metadata inspection only. Use `value-or` with a same-typed fallback to unwrap an optional value. |
| Room metadata | `name of current-room`, `member count of event-room`, `member snapshot of event-room` | Read from an admitted, unexpired observation. `snapshot-status` reports completeness and freshness. |
| Members | `name of sender`, `member named "홍길동" in event-room`, `member with id 2 in event-room` | The sender's packet or selected room snapshot can supply a name. Exact nickname lookup rejects ambiguity. |
| Availability | `if name of sender is available:`, `if member snapshot of event-room is complete:`, `value-or(name of sender, "이름 정보 없음")` | The fallback must have the optional value's inner type. An absent value cannot be interpolated. |
| Commands | `command name`, `command prefix`, `argument count`, `arg-1` | Available inside a command. `description:`, `usage:` and `hidden:` control CLI help. |
| Collections | `loop {_list}:`, `loop {_map}:`, `loop-index`, `loop-value`, `loop-key` | Up to 128 entries, stable snapshot order and a shared instruction budget. Map keys are sorted and loop indexes are one-based. |
| Strings | `uppercase(message)`, `substring(message, 0, 2)`, `join(split(message, " "), ", ")` | String length and indexing count Unicode scalar values. A combined grapheme may occupy several positions. |
| Numbers | `abs(-10)`, `sum(integer-list(1, 2))`, `random integer between 1 and 6` | Checked signed integers and inclusive non-cryptographic random ranges. |
| Time | `now`, `today`, `yesterday`, `wait 2 seconds`, `format(now, "yyyy년 MM월 dd일 HH:mm:ss", "Asia/Seoul")` | Unix-millisecond timestamps, durations in milliseconds, UTC day anchors and explicit fixed offsets. Asia/Seoul formatting uses UTC+09:00. |
| Logging | `log warning "일부 정보가 없습니다."` | At most 256 bytes of literal or static option text, escaped with script name and line. Debug statements are suppressed. Dynamic message and identity interpolation is rejected. |

`sender`, `sender-id`, `message`, `room`, `room-id` and `event-room` keep
their legacy types. Their typed counterparts are `sender-member`,
`event-message` and `current-room`. For natural forms like `name of sender` or
`send … to event-room`, the compiler chooses the typed value for that operand.
Addons and old arithmetic continue to see the existing integer expressions.
Typed identity literals cannot be silently substituted for integers. Script
values that contain domain objects live within an invocation and cannot be
stored as SQLite state. Typed scalar identifiers render as exact decimal digits.
Room, member and message equality uses their identifiers and scope rather than
mutable nicknames, text or metadata. Composite values need explicit accessors
and generally cannot be interpolated.

The existing `member`, `room`, `message` and `duration` argument declarations
still return integers. Use `room-member`, `room-id`, `message-id`, `timestamp`,
`user-id` and `duration-value` to opt into the new types. The declaration
`<target: member = sender>` opts into the room-member value with the current
sender as its default. Named member arguments must resolve within the current
room. A typed room or message argument must match the currently admitted object.
These arguments do not authorize discovery in other rooms.

File options support static text, Boolean and integer constants. Reference
`{@name}` in an expression or in a quoted template. Options reject duplicate,
undefined and recursively interpolated declarations. Escape `\{` to include a
literal opening brace as part of a reference-like string. String contents are
never parsed as script source.

## Host-admitted events and messaging

The message filters include text, image, video, audio, file, emoticon, sticker and
quoted reply. `on connect`, `on disconnect`, `on reconnect`, `on synchronization`
and `on history gap` describe observed runtime transitions. Content metadata
depends on the packet. `on scheduled` consumes an event from the existing Rust
scheduler when the host supplies one. The standalone offline timer run
exposes the scoped `event-timer` value. [Timer configuration](runtime.md).

`on member join`, `on member leave`, `on member rejoin`, `on bot join` and
`on bot ready` accept explicit host-admitted events. The equivalent Korean join
forms use those same handlers. A departure has unknown cause. An own-room join
needs a verified membership addition for the bot's independently known scoped
member ID. An explicit `Ready` event names an approved room and does not imply a
join. The production runner does not synthesize these events from login, reload
or reconnect. NEWMEM and DELMEM can invalidate a cached snapshot. The current
Android evidence is insufficient to activate script join, leave or bot-introduction
effects from those packets. Session KICKOUT remains a connection-level signal.

`reply "…"` sends ordinary text. `reply to event-message with "…"` or
`reply to {_target} with "…"` constructs a quote from the typed original message.
A structured builder preserves SDK mention metadata. Use these forms to compose a
mention, or send one directly with `send mention of sender to event-room`.

```vb
command 멘션 <target: member = sender>:
    trigger:
        set {_draft} to message builder
        append mention of arg-1 to {_draft}
        append "님, 안녕하세요! 😀" to {_draft}
        send {_draft} to event-room
```

Mentions require current, complete membership evidence for the exact room and
member. Korean BMP nicknames and names containing spaces work. The contract
supports emoji in surrounding text and rejects non-BMP characters in mention
display names until wire units are verified. Text interpolation does not turn a
nickname or tag into a protocol mention. The production executable defaults to one attempt per live message. The
owner can configure a bounded sequence in the selected room. A server ACK
confirms the request, with no recipient-delivery guarantee. Possibly submitted
writes are never replayed. [Durable effect boundaries](runtime.md).

## Room-scoped counters and optional activity

`{user::%sender-id%::messages}` is a counter scoped by both the active room
and the event sender. `{room::%room-id%::counter}` uses the existing room
namespace. Legacy global counters and typed `{state::text::room::greeting}`
still use the existing persistence and durability settings.

`[statistics]` is disabled by default. With it enabled, each process retains only
bounded room and member counters, observation timestamps and a recent duplicate
window in memory. It counts admitted live messages, excluding recovered history.
Commands are counted when admitted by the command dispatcher, after prefix, permission and cooldown checks. A handler can still fail. The collection start is
available through `activity-start(current-room)`. The configured UTC offset
controls day, Monday-to-Sunday week and month boundaries. In live runs, enabling
both `[storage]` and `[statistics]` persists room-scoped totals, time windows and
recent message IDs in SQLite; restarting restores them. Without storage, or in
offline simulations, activity remains in memory. Only observed live messages
are counted; missing messages are not backfilled.
At capacity, ranking and active-member totals are unavailable. The Rust host can
clear a room through `Activity::clear_room`. There is no nickname history or raw
message archive.

```toml
[statistics]
enabled = true
member_capacity = 1024
timezone_offset_minutes = 540
```

Use `message count of sender`, `message count of sender today`,
`messages-this-week(sender-member)`, `messages-this-month(sender-member)`,
`image-count(sender-member)`, `command-count(sender-member)` and
`activity-rank(sender-member)`. Membership timestamps and counts mean observed
events only. Initial member snapshots do not establish when anyone joined. A
last message establishes observed activity, with no global online-state inference.

[Runnable Korean example](../examples/openchat-bot/advanced.sculk) ·
[Runtime setup](runtime.md) · [Protocol capability matrix](advanced-compatibility.md).


Local warning counters are separate from KakaoTalk moderation. The sender can
read their own count with `warnings of sender`. Viewing another member's count,
`warn <member>`, `add 2 to warnings of <member>` and
`clear warnings of <member>` require the room's application permission
`moderation.warn`. The target must be scoped to the current room.
The counters share the existing bounded state store and persist only when
SQLite is enabled. No warning reason, nickname, message or server mutation
is stored as part of a warning. This permission does not grant native roles.


## Regular expressions and JSON

Compile a pattern once from a literal or static file option. A script can use
`regex "[0-9]+"` inline or bind the compiled value to a local. Patterns have
size and nesting limits and consume the shared compilation budget.
`message matches regex "[0-9]+"` searches the text. Add anchors for an entire
line. In a Sculk literal, write `\\` to pass one backslash to the regex
engine. Unicode character classes such as Hangul are supported.

```vb
on message:
    if message matches regex "^[0-9]+$":
        reply "숫자만 포함되어 있습니다."
```

`json(text)` parses local input within 16 KiB, 12 levels and 256 nodes.
`json-text`, `json-integer` and `json-boolean` return typed optional fields.
`json-value` and `json-item` inspect nested values and arrays.
`json-has` makes an explicit null distinguishable from a missing key.
`json-string` returns bounded serialized text. Exact signed integer access
rejects decimal JSON numbers and values outside the signed 64-bit range.
These facilities have no HTTP, secret, filesystem or cross-room access.

## External HTTP APIs

Configure named HTTPS origins and secret header environment variables in `sculk.toml`:

```toml
[limits]
handler_ms = 15000

[http.profiles.gemini]
origin = "https://generativelanguage.googleapis.com"
headers = { "x-goog-api-key" = "GEMINI_API_KEY" }
```

Set GEMINI_API_KEY in the server process environment. Header values above are
environment variable names, not the secrets themselves. Do not place API keys in
scripts, URLs or messages. Restart or reload with the updated configuration.

```vb
command /ask <question>:
    trigger:
        set {_q} to json quote arg-1
        set {_body} to "{\"contents\":[{\"parts\":[{\"text\":%{_q}%}]}]}"
        http request "POST" to "/v1beta/models/gemini-2.5-flash:generateContent" with {_body} using "gemini"
        if http response status is 200:
            reply (http json text at "/candidates/0/content/parts/0/text")
        else:
            reply "API error: %http response status%"
```

Choose a model available to your account. Quote multiword arguments. Methods are
GET, HEAD, POST, PUT, PATCH and DELETE. GET and HEAD require an empty body.
The latest status and body are local to one invocation. JSON text uses JSON
Pointer. Missing or malformed JSON and transport errors stop the handler.
Non-2xx responses remain readable. JSON quote safely encodes a string literal.
Limits: two requests per invocation, 16 KiB request/response, 12 seconds per
request within the existing handler deadline. HTTPS only, no redirects, no
proxy, no automatic retry. Slow requests delay subsequent runtime events.
Only explicitly configured origins are allowed; data sent to those services
may incur charges. Review commands and use cooldowns.

## Previous message replies

```vb
command !답장하기 <text: remaining-text>:
    trigger:
        set {_target} to previous message of event-room
        if {_target} is available:
            reply to {_target} with arg-1
        else:
            reply "이전 채팅을 확인할 수 없습니다."
```

`last message of event-room` is an alias. The expression returns an optional
full message, not merely a log ID. It excludes the current event, uses only
previously observed messages from the same room, and checks the server's
previous ID when supplied. It does not fetch pre-start chat history.
A reconnect, known gap, malformed message or room reactivation invalidates
cached history. Messages exceeding 64 KiB are not cached. Quoted replies use
the existing room-scoped structured send path and write policy. The remaining-text argument preserves multiword replies.

## Open-chat moderation

```vb
command !강퇴 <id: integer>:
    permissions: "moderation.kick"
    trigger:
        kick arg-1
```

The `kick` effect requires an explicit `moderation.kick` permission for the current actor and room, and live writes. The bot account must have the KakaoTalk host/co-host role. It accepts an exact positive integer ID or a room-scoped member (including an available optional member). The client resolves the open link via CHATINFO and sends one KICKMEM request; it does not retry ambiguous delivery or pretend a message log ID exists. A kick consumes one existing per-event write slot. Exact protocol fields are corroborated by node-kakao stable and Agent Messenger; live Sculk compatibility is not verified. Whether the peer accepts a departed user ID remains unverified. No local blocklist entry is misrepresented as a server kick.

Register the permission in `sculk.toml` with a room-specific grant (replace the example IDs with exact values):

```toml
[[permissions]]
name = "moderation.kick"
default = false

[[permissions.rules]]
sender = 123456789
room = 987654321
grant = true
```

The web console also manages these grants in Settings → Kick permissions. Choose a room, search its member list by nickname, and select the administrator. IDs are handled internally; identical nicknames are distinguished by their exact room-local IDs. Stop the bot before editing; start it again to load the saved configuration. Account authentication stays separate. Existing permissions are preserved.


## Native message and ban-list moderation

A final `room-member` command argument consumes the remaining input. Quoting
still works, and spaces between tokens are preserved. Member names are exact
and case-sensitive. A complete, current snapshot is required for nickname
resolution. The `member` integer form retains its previous meaning.

```text
command /정보 <대상: room-member>:
    trigger:
        if name of arg-1 is available:
            reply "%name of arg-1%"
```

Configure room-scoped actor grants in `[[permissions]]`. The bot must have
live outbound enabled, and KakaoTalk independently decides whether its account
may perform a requested action. Each mutation uses the existing per-event
attempt fence and rate limit. An acknowledgment means the peer accepted the
request. It cannot confirm what another client displays.

| Script syntax | Required local permission | Operation |
| --- | --- | --- |
| `hide event-message` | `moderation.hide` | Native OpenChat hiding through REWRITE |
| `delete last sent message` | `moderation.delete-own` | DELETEMSG for the session account's own acknowledged message |
| `read native ban list into {_ids}` | `moderation.banlist.read` | Read exact integer IDs in the current room from KLSYNC |
| `unban arg-1` | `moderation.unban` | Resolve a native list entry, then send KLDELITEM once |

Hide and delete accept the full incoming message, an available previous message,
or a typed reference from a quote. A missing target fails the invocation.
`last sent message` is optional and starts empty when the bot starts. A ban-list
read fails on an absent or malformed list and scripts can retain up to 128 IDs
in a collection. The existing `kick` effect continues to accept an exact
room-scoped ID without a current-member lookup.

```text
on message:
    if message contains "금지어":
        hide event-message

command !삭제:
    trigger:
        if last sent message is available:
            delete last sent message

command !차단해제 <id: integer>:
    trigger:
        unban arg-1

on message edit:
    if changed message revision is available:
        log info "Message edit notice received"
```

The typed notices are `on message hide`, `on message delete`,
`on message edit`, `on administrator message delete` and
`on member role change`. The administrator event requires an explicit provider
host flag. The same host-marked deletion also matches a generic deletion
handler when both are registered. Available context includes `event-room`,
`changed message id`, the optional `changed message revision`,
`changed message author id`, and `moderation actor id`. Role handlers
provide `changed member id` and `new role`. These notices have no current
text message context and do not run ordinary chat commands or native moderation
effects. They are dispatched from live input only, with a bounded deduplication
window per room. All new network paths are source-backed and offline-tested.
[Protocol details](messaging.md)
