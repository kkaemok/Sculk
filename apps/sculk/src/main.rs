#[cfg(all(unix, feature = "live-validation"))]
mod account_status;
mod admin_command;
mod build_version;
mod config;
mod fixtures;
mod http;
#[cfg(all(unix, feature = "live-validation"))]
mod live;
mod offline_schedule;
#[cfg(all(target_os = "linux", feature = "web"))]
mod panel_release;
mod storage;
#[cfg(all(unix, feature = "web"))]
mod web;

#[cfg(all(test, unix, feature = "live-validation"))]
#[path = "../../../crates/sculk-client/tests/support/mod.rs"]
mod tls_support;

use admin_command::{Command as AdminCommand, Invocation};
use config::Configuration;
use sculk_bot::{Bot, BoxFuture, Event, Message, Outbound, OutboundError, OutboundReceipt, RoomId};
use sculk_protocol::{Command, Packet};
use sculk_script::{CompiledScripts, Compiler, GlobalCounters};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use storage::Storage;
use tokio::sync::watch;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const STARTER_CONFIG: &str = "\
[bot]
scripts = \"scripts\"
default_prefixes = [\"!\", \"/\"]

[limits]
event_capacity = 16
handler_ms = 100

[storage]
enabled = false
path = \"data/sculk.db\"
";

const STARTER_SCRIPT: &str = include_str!("../../../examples/openchat-bot/scripts/chat.sculk");

fn main() -> ExitCode {
    match cli(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sculk: {error}");
            ExitCode::FAILURE
        }
    }
}

fn cli(args: Vec<String>) -> Result<ExitCode> {
    let mut tail = args.as_slice();
    let mut path = Path::new("sculk.toml");
    if let [flag, value, rest @ ..] = tail {
        if flag == "--config" {
            path = Path::new(value);
            tail = rest;
        }
    }
    let names = tail.iter().map(String::as_str).collect::<Vec<_>>();
    let invocation = admin_command::resolve(&names)?;
    let Invocation {
        command,
        action,
        args,
    } = invocation;
    if common(invocation)? {
        return Ok(ExitCode::SUCCESS);
    }
    match command {
        AdminCommand::Init => {
            admin_command::empty(args)?;
            init(path)?;
        }
        AdminCommand::Doctor | AdminCommand::Status => {
            admin_command::empty(args)?;
            doctor(&Host::load(path)?)?;
        }
        AdminCommand::Script => return local_scripts(path, action, args),
        AdminCommand::Release => {
            #[cfg(all(target_os = "linux", feature = "web"))]
            {
                let options = std::iter::once(action)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>();
                return panel_release::run(&options);
            }
            #[cfg(not(all(target_os = "linux", feature = "web")))]
            return Err(
                "managed release commands require a Linux build with --features web".into(),
            );
        }
        AdminCommand::Password => {
            #[cfg(all(unix, feature = "web"))]
            {
                let options = std::iter::once(action)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>();
                web::password::run(path, &options)?;
            }
            #[cfg(not(all(unix, feature = "web")))]
            return Err(
                "panel password management requires a Unix build with --features web".into(),
            );
        }
        AdminCommand::Web => {
            admin_command::empty(args)?;
            #[cfg(all(unix, feature = "web"))]
            return web::launch(path);
            #[cfg(not(all(unix, feature = "web")))]
            return Err("web management requires a Unix build with --features web".into());
        }
        AdminCommand::Run => match (action, args) {
            ("offline", []) => Host::load(path)?.run_offline(path)?,
            ("offline", ["--schedule"]) => offline_schedule::run(&Host::load(path)?)?,
            ("live" | "live-service", [auth, options @ ..]) => {
                return run_live(path, action, auth, options)
            }
            _ => return Err("invalid runtime options. Use sculk help run.".into()),
        },
        AdminCommand::Account if matches!(action, "status" | "recovery") => match args {
            [] => {
                #[cfg(all(unix, feature = "live-validation"))]
                println!(
                    "{}",
                    account_status::recovery(&config_directory(path).join("private/auth.json"))
                );
                #[cfg(not(all(unix, feature = "live-validation")))]
                println!("Recovery status requires --features live-validation.");
            }
            [profile] if action == "recovery" => {
                #[cfg(all(unix, feature = "live-validation"))]
                println!("{}", account_status::recovery(Path::new(profile)));
                #[cfg(not(all(unix, feature = "live-validation")))]
                {
                    let _ = profile;
                    return Err("recovery status requires --features live-validation".into());
                }
            }
            _ => return Err("use sculk account recovery status [PRIVATE_JSON]".into()),
        },
        AdminCommand::Account if matches!(action, "check" | "preflight" | "login") => {
            let [private, options @ ..] = args else {
                return Err("a private auth JSON path is required".into());
            };
            return match action {
                "login" => owner_probe(
                    std::iter::once(*private).chain(options.iter().copied()),
                    None,
                ),
                "check" => run_probe("--check-room", args.iter().copied()),
                _ => run_probe("--preflight", args.iter().copied()),
            };
        }
        AdminCommand::Protocol | AdminCommand::Rooms => {
            let [private, options @ ..] = args else {
                return Err(
                    "provide a private auth JSON path, or use this command in the running console"
                        .into(),
                );
            };
            return match (command, action, options) {
                (AdminCommand::Protocol, "status", []) => run_probe("--check-config", [*private]),
                (AdminCommand::Protocol, "monitor" | "stats", _) => owner_probe(
                    args.iter().copied(),
                    Some(if action == "monitor" {
                        "--protocol-monitor"
                    } else {
                        "--protocol-stats"
                    }),
                ),
                (AdminCommand::Rooms, "list", []) => owner_probe([*private], Some("--read-only")),
                (AdminCommand::Rooms, "info", []) => owner_probe([*private], Some("--room-info")),
                _ => Err("invalid protocol or room arguments".into()),
            };
        }
        AdminCommand::Update => return local_update(action, args),
        AdminCommand::Bot | AdminCommand::Account => {
            return Err("enter this command in the running server console".into())
        }
        AdminCommand::Help | AdminCommand::Version | AdminCommand::Syntax => {
            unreachable!("handled by common commands")
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn common(invocation: Invocation<'_>) -> Result<bool> {
    let Some(output) = common_output(invocation)? else {
        return Ok(false);
    };
    print!("{output}");
    Ok(true)
}

fn common_output(invocation: Invocation<'_>) -> Result<Option<String>> {
    let output = match invocation.command {
        AdminCommand::Help => admin_command::help(invocation)?,
        AdminCommand::Version => {
            admin_command::empty(invocation.args)?;
            admin_command::version()
        }
        AdminCommand::Syntax => syntax(invocation.action, invocation.args)?,
        _ => return Ok(None),
    };
    Ok(Some(output))
}

fn doctor(host: &Host<'_>) -> Result<()> {
    let (_, program) = host.compile(Arc::default())?;
    println!(
        "Offline configuration valid. Handlers: {}. SQLite: {}. Target: {} {}.",
        program.handlers().len(),
        if host.config.storage.enabled {
            "enabled"
        } else {
            "disabled"
        },
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    Ok(())
}

fn local_scripts(path: &Path, action: &str, args: &[&str]) -> Result<ExitCode> {
    match (action, args) {
        ("check", []) => {
            let (_, program) = Host::load(path)?.compile(Arc::default())?;
            println!(
                "Script check passed. Handlers: {}.",
                program.handlers().len()
            );
        }
        ("check", ["--json"]) => return script_diagnostics(path),
        ("commands", [] | ["--all"]) => {
            let host = Host::load(path)?;
            let (_, program) = host.compile(Arc::default())?;
            script_commands(&program, !args.is_empty());
        }
        ("list", []) => list(&Host::load(path)?.script_paths()?),
        ("reload", []) => return Err("enter sculk script reload in the running console".into()),
        _ => return Err("invalid script arguments. Use sculk help script.".into()),
    }
    Ok(ExitCode::SUCCESS)
}

fn script_commands(program: &CompiledScripts, hidden: bool) {
    print!("{}", script_command_output(program, hidden));
}

fn script_command_output(program: &CompiledScripts, hidden: bool) -> String {
    use std::fmt::Write as _;
    let mut output = String::new();
    for command in program
        .commands()
        .filter(|command| !command.hidden || hidden)
    {
        let _ = writeln!(
            &mut output,
            "{} prefixes={:?} aliases={:?} cooldown-ms={:?}",
            command.name, command.prefixes, command.aliases, command.cooldown_ms
        );
        if let Some(description) = &command.description {
            let _ = writeln!(&mut output, "  {}", description.escape_debug());
        }
        if let Some(usage) = &command.usage {
            let _ = writeln!(&mut output, "  Usage {}", usage.escape_debug());
        }
        for arg in command.arguments {
            let _ = writeln!(
                &mut output,
                "  {} {:?} optional={}",
                arg.name,
                arg.kind,
                arg.optional()
            );
        }
    }
    output
}

fn local_update(action: &str, args: &[&str]) -> Result<ExitCode> {
    admin_command::empty(args)?;
    #[cfg(all(target_os = "linux", feature = "web"))]
    {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(panel_release::console_update(action))?;
        Ok(ExitCode::SUCCESS)
    }
    #[cfg(not(all(target_os = "linux", feature = "web")))]
    {
        let _ = action;
        Err("startup updates require a managed Linux deployment with --features web".into())
    }
}

fn syntax(action: &str, options: &[&str]) -> Result<String> {
    use std::fmt::Write as _;
    let mut output = String::new();
    use sculk_script::{syntax_catalog, SyntaxCategory};
    let catalog = syntax_catalog();
    if let ("export", ["--format", "json"]) = (action, options) {
        let mut counts = std::collections::BTreeMap::new();
        for entry in &catalog {
            *counts.entry(entry.category.name()).or_insert(0usize) += 1;
        }
        counts.insert(
            "domain_types",
            catalog
                .iter()
                .filter(|entry| entry.category == SyntaxCategory::Type && entry.group == "domain")
                .count(),
        );
        counts.insert(
            "aliases",
            catalog.iter().map(|entry| entry.aliases.len()).sum(),
        );
        let entries: Vec<_> = catalog.iter().map(|entry| serde_json::json!({
            "name": entry.name, "category": entry.category.name(), "group": entry.group,
            "signature": entry.signature, "context": entry.context,
            "capability": entry.capability, "availability": entry.availability,
            "runtime_cost": entry.cost, "description": entry.description, "aliases": entry.aliases,
        })).collect();
        writeln!(
            &mut output,
            "{}",
            serde_json::json!({"schema_version": 1, "counts": counts, "entries": entries})
        )?;
        return Ok(output);
    }
    let (mode, filter) = match (action, options) {
        ("list", []) => ("all", ""),
        ("list", ["--category", group]) => ("category", *group),
        ("search" | "info", [term]) if !term.trim().is_empty() => (action, *term),
        _ => return Err("invalid syntax options. Run sculk --help".into()),
    };
    let lower = filter.to_lowercase();
    let mut found = false;
    for entry in catalog {
        let matches = match mode {
            "all" => true,
            "category" => entry.category.name() == filter || entry.group == filter,
            "search" => [entry.name, entry.description, entry.signature]
                .into_iter()
                .chain(entry.aliases.iter().copied())
                .any(|text| text.to_lowercase().contains(&lower)),
            _ => entry.name == filter || entry.aliases.contains(&filter),
        };
        if !matches {
            continue;
        }
        found = true;
        writeln!(
            &mut output,
            "{} / {} / {}",
            entry.category.name(),
            entry.group,
            entry.name
        )?;
        if action == "info" {
            writeln!(&mut output, "  {}", entry.signature)?;
            writeln!(&mut output, "  {}", entry.description)?;
            writeln!(
                &mut output,
                "  Context {} | Capability {} | Status {} | Base cost {}",
                entry.context, entry.capability, entry.availability, entry.cost
            )?;
            if !entry.aliases.is_empty() {
                writeln!(&mut output, "  Aliases {}", entry.aliases.join(", "))?;
            }
        }
    }
    if !found {
        return Err("no matching implemented syntax".into());
    }
    Ok(output)
}

fn script_diagnostics(path: &Path) -> Result<ExitCode> {
    let mut diagnostics = Vec::new();
    let mut handler_count = None;
    match Host::load(path).and_then(|host| {
        let program = host.load_program(Arc::default())?;
        if let Ok(program) = &program {
            host.install(program)?;
        }
        Ok(program)
    }) {
        Ok(Ok(program)) => handler_count = Some(program.handlers().len()),
        Ok(Err(errors)) => diagnostics.extend(errors.into_iter().map(|error| serde_json::json!({
            "filename": error.filename, "category": error.category.code(), "message": error.explanation,
            "start": error.span.start, "end": error.span.end,
            "line": error.span.line, "column": error.span.column,
        }))),
        Err(_) => diagnostics.push(serde_json::json!({
            "category": "host", "message": "configuration, script loading or handler registration failed",
        })),
    }
    let ok = handler_count.is_some();
    println!(
        "{}",
        serde_json::json!({
            "schema_version": 1, "ok": ok, "handlers": handler_count, "diagnostics": diagnostics,
        })
    );
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(all(unix, feature = "live-validation"))]
fn run_live(path: &Path, mode: &str, auth: &str, options: &[&str]) -> Result<ExitCode> {
    eprintln!(
        "Starting the Sculk {} live runtime.",
        build_version::display()
    );
    live::launch(path, mode == "--live-service", Path::new(auth), options)
}

#[cfg(not(all(unix, feature = "live-validation")))]
fn run_live(_: &Path, _: &str, _: &str, _: &[&str]) -> Result<ExitCode> {
    Err("live operation requires a Unix build with --features live-validation".into())
}

fn owner_probe<'a>(
    args: impl IntoIterator<Item = &'a str>,
    option: Option<&'a str>,
) -> Result<ExitCode> {
    run_probe("--live", args.into_iter().chain(option))
}

#[cfg(feature = "live-validation")]
fn run_probe<'a>(mode: &'a str, args: impl IntoIterator<Item = &'a str>) -> Result<ExitCode> {
    let args = std::iter::once(mode)
        .chain(args)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Ok(sculk_auth_client::run_cli(&args))
}

#[cfg(not(feature = "live-validation"))]
fn run_probe<'a>(_: &str, _: impl IntoIterator<Item = &'a str>) -> Result<ExitCode> {
    Err("build with --features live-validation to use the owner probe".into())
}

fn init(path: &Path) -> Result<()> {
    if path.try_exists()? {
        return Err("configuration already exists".into());
    }
    let script_dir = config_directory(path).join("scripts");
    fs::create_dir_all(&script_dir)?;
    match private_new(&script_dir.join("chat.sculk")) {
        Ok(mut file) => file.write_all(STARTER_SCRIPT.as_bytes())?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    private_new(path)?.write_all(STARTER_CONFIG.as_bytes())?;
    println!("Created Sculk configuration. Start with sculk run --offline.");
    Ok(())
}

fn private_new(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn config_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

struct Host<'a> {
    config: Configuration,
    directory: &'a Path,
}

impl<'a> Host<'a> {
    fn load(path: &'a Path) -> Result<Self> {
        Ok(Self {
            config: Configuration::read(path)?,
            directory: config_directory(path),
        })
    }

    fn script_paths(&self) -> Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        let dir = self.directory.join(&self.config.bot.scripts);
        for (index, entry) in fs::read_dir(dir)?.enumerate() {
            if index == 4096 {
                return Err("script directory entry limit exceeded".into());
            }
            let entry = entry?;
            let path = entry.path();
            if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("sculk" | "sc")
            ) {
                if !entry.file_type()?.is_file() {
                    return Err("script entries must be regular files".into());
                }
                paths.push(path);
                if paths.len() > self.config.script_limits().scripts {
                    return Err("script count exceeds configured limits".into());
                }
            }
        }
        paths.sort_unstable();
        if paths.is_empty() {
            return Err("script directory has no .sculk or .sc files".into());
        }
        Ok(paths)
    }

    fn compile(&self, counters: Arc<GlobalCounters>) -> Result<(Bot, CompiledScripts)> {
        let program = self.load_program(counters)?.map_err(|diagnostics| {
            for diagnostic in diagnostics {
                eprintln!("{diagnostic}");
            }
            "script compilation failed"
        })?;
        let bot = self.install(&program)?;
        Ok((bot, program))
    }

    fn load_program(
        &self,
        counters: Arc<GlobalCounters>,
    ) -> Result<std::result::Result<CompiledScripts, Vec<sculk_script::Diagnostic>>> {
        Ok(self.compiler(counters)?.load_files(&self.script_paths()?))
    }

    fn compiler(&self, counters: Arc<GlobalCounters>) -> Result<Compiler> {
        Ok(Compiler::new(self.config.script_limits())
            .case_sensitive(self.config.bot.case_sensitive)
            .default_prefixes(self.config.bot.default_prefixes.clone())
            .with_globals(counters)
            .with_registry(http::registry(&self.config.http, self.directory)?)
            .capabilities([sculk_script::addon::Capability::Http]))
    }

    fn install(&self, program: &CompiledScripts) -> Result<Bot> {
        let mut bot = Bot::new(sculk_bot::Config {
            case_sensitive: self.config.bot.case_sensitive,
            event_capacity: self.config.limits.event_capacity,
            ..sculk_bot::Config::default()
        })?;
        self.config.install_permissions(&mut bot)?;
        let mut bot = program.install(bot)?;
        bot.invocation_diagnostics(print_invocation_failure);
        for room in &self.config.rooms {
            if !room.prefixes.is_empty() {
                bot.room_prefixes(RoomId::new(room.id)?, &room.prefixes)?;
            }
        }
        Ok(bot)
    }

    fn open_storage(&self) -> Result<(Option<Storage>, Arc<GlobalCounters>)> {
        if self.config.storage.enabled {
            let (storage, counters) =
                Storage::open(&self.directory.join(&self.config.storage.path))?;
            Ok((Some(storage), Arc::new(counters)))
        } else {
            Ok((None, Arc::default()))
        }
    }

    fn offline_rooms(&self) -> Result<Vec<RoomId>> {
        if self.config.rooms.is_empty() {
            return Ok(vec![RoomId::new(self.config.bot.offline_room)?]);
        }
        Ok(self
            .config
            .rooms
            .iter()
            .map(|room| RoomId::new(room.id))
            .collect::<std::result::Result<_, _>>()?)
    }

    fn run_offline(&self, path: &Path) -> Result<()> {
        let (mut storage, counters) = self.open_storage()?;
        let (mut bot, _) = self.compile(counters.clone())?;
        bot.outbound(Arc::new(ConsoleMock));
        let rooms = self.offline_rooms()?;
        let activity = self.config.statistics.open(&rooms)?;
        let mut fixtures = fixtures::Fixtures::new(&rooms)?;
        if let Some(directory) = &fixtures.directory {
            bot.directory(directory.clone());
        }
        if let Some(activity) = &activity {
            bot.activity(activity.clone());
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (_signal, cancel) = watch::channel(false);
        let stdin = io::stdin();
        let interactive = stdin.is_terminal();
        let mut reader = stdin.lock();
        let mut id = 0_i64;
        let mut uncommitted = 0;
        let (mut completed, mut commands, mut failures) = (0_u64, 0_u64, 0_u64);
        let mut room = self.config.bot.offline_room;
        let mut bytes = Vec::new();
        println!(
            "Sculk scripts loaded in offline mode ({}). Enter a message or :quit.",
            build_version::display()
        );
        loop {
            if interactive {
                print!("> ");
                io::stdout().flush()?;
            }
            bytes.clear();
            if (&mut reader).take(16_386).read_until(b'\n', &mut bytes)? == 0 {
                break;
            }
            if bytes.len() == 16_386 && bytes.last() != Some(&b'\n') {
                reader.skip_until(b'\n')?;
                eprintln!("Offline input exceeded its size or text limit.");
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                eprintln!("Offline input must be UTF-8.");
                continue;
            };
            let text = text.strip_suffix('\n').unwrap_or(text);
            let text = text.strip_suffix('\r').unwrap_or(text);
            if text.len() > 16_384 || text.contains('\0') {
                eprintln!("Offline input exceeded its size or text limit.");
                continue;
            }
            let text = if admin_command::is_command(text) {
                let handled = (|| -> Result<bool> {
                    let tokens = admin_command::tokenize(text)?;
                    let args = tokens.iter().map(String::as_str).collect::<Vec<_>>();
                    let invocation = admin_command::resolve(&args)?;
                    if common(invocation)? {
                        return Ok(false);
                    }
                    let Invocation {
                        command,
                        action,
                        args,
                    } = invocation;
                    match (command, action, args) {
                        (AdminCommand::Script, "reload", []) => return Ok(true),
                        (AdminCommand::Script, _, _) => {
                            if local_scripts(path, action, args)? != ExitCode::SUCCESS {
                                return Err("script check failed".into());
                            }
                        }
                        (AdminCommand::Status, _, []) => println!("Offline events completed={completed}, commands={commands}, failures={failures}."),
                        (AdminCommand::Doctor, _, []) => doctor(self)?,
                        (AdminCommand::Account, "status", []) => println!("Offline mode owns no account connection."),
                        (AdminCommand::Rooms, "list", []) => println!("{}", serde_json::json!(rooms.iter().map(|room| room.get().to_string()).collect::<Vec<_>>())),
                        (AdminCommand::Update, _, _) => { let _ = local_update(action, args)?; }
                        _ => return Err(admin_command::unavailable(invocation)),
                    }
                    Ok(false)
                })();
                match handled {
                    Ok(true) => ":reload",
                    Ok(false) => continue,
                    Err(error) => {
                        eprintln!("sculk: {error}");
                        continue;
                    }
                }
            } else {
                text
            };
            match text {
                ":quit" => break,
                ":status" => {
                    println!("Offline events completed={completed}, commands={commands}, failures={failures}.");
                    continue;
                }
                ":reload" => {
                    match self.compile(counters.clone()) {
                        Ok((updated, _)) => {
                            bot = updated;
                            bot.outbound(Arc::new(ConsoleMock));
                            if let Some(directory) = &fixtures.directory {
                                bot.directory(directory.clone());
                            }
                            if let Some(activity) = &activity {
                                bot.activity(activity.clone());
                            }
                            println!("Scripts reloaded.");
                        }
                        Err(error) => eprintln!(
                            "Reload failed. Continuing with the previous scripts. {error}"
                        ),
                    }
                    continue;
                }
                ":list" => {
                    match self.script_paths() {
                        Ok(paths) => list(&paths),
                        Err(error) => eprintln!("{error}"),
                    }
                    continue;
                }
                text if text.starts_with(":room ") => {
                    if let Ok(candidate) = text[6..].parse::<i64>() {
                        if self.config.rooms.iter().any(|room| room.id == candidate) {
                            room = candidate;
                            println!("Switched synthetic room.");
                            continue;
                        }
                    }
                    eprintln!("Choose a configured synthetic room.");
                    continue;
                }
                _ => {}
            }
            let room_id = RoomId::new(room)?;
            let event = match fixtures.parse(text, room_id, self.config.bot.offline_sender) {
                Ok(Some(event)) => event,
                Err(error) => {
                    eprintln!("Fixture: {error}");
                    continue;
                }
                Ok(None) => {
                    id = id
                        .checked_add(1)
                        .ok_or("offline message sequence exhausted")?;
                    let mut body = bson::doc! { "chatId":room, "chatLog": {
                        "logId":id, "authorId":self.config.bot.offline_sender, "type":1,
                        "sendAt":i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?,
                        "message":text,
                    } };
                    let member = sculk_bot::RoomMemberId::new(self.config.bot.offline_sender)?;
                    if let Some(name) = fixtures
                        .directory
                        .as_ref()
                        .and_then(|directory| {
                            directory.member(room_id, member, std::time::Instant::now())
                        })
                        .and_then(|member| member.name)
                    {
                        body.insert("authorNickname", &*name);
                    }
                    let packet = Packet::from_document(0, Command::new("MSG")?, &body)?;
                    Event::Message(Message::from_packet(packet)?)
                }
            };
            let (sender, source) = sculk_bot::channel(1)?;
            sender.try_send(event)?;
            drop(sender);
            let report = runtime.block_on(bot.run_source(source, cancel.clone()));
            completed = completed.saturating_add(report.completed);
            commands = commands.saturating_add(report.commands);
            failures = failures.saturating_add(report.failures);
            if let Some(storage) = &mut storage {
                uncommitted += 1;
                if uncommitted == self.config.storage.commit_every {
                    storage
                        .save(&counters)
                        .map_err(|_| "cannot commit script counters")?;
                    uncommitted = 0;
                }
            }
            if report.stop != sculk_bot::StopReason::Exhausted || report.shutdown.is_err() {
                return Err("offline dispatch stopped before drain".into());
            }
            match report.first_failure {
                Some(sculk_bot::Failure::UnknownCommand) => eprintln!("Unknown command."),
                Some(sculk_bot::Failure::PermissionDenied) => eprintln!("Permission denied."),
                Some(sculk_bot::Failure::Cooldown) => eprintln!("Command is on cooldown."),
                Some(sculk_bot::Failure::Parse(_)) => eprintln!("Invalid command arguments."),
                _ => {}
            }
        }
        if uncommitted != 0 {
            if let Some(storage) = &mut storage {
                storage
                    .save(&counters)
                    .map_err(|_| "cannot commit script counters")?;
            }
        }
        Ok(())
    }
}

fn print_invocation_failure(failure: sculk_bot::InvocationDiagnostic) {
    eprintln!(
        "script/invocation-failed source={}:{}:{} handler={} category={} elapsed-ms={} deadline-ms={} reason={}",
        failure.filename.escape_debug(),
        failure.line,
        failure.column,
        failure.handler,
        failure.category,
        failure.elapsed_ms,
        failure.deadline_ms,
        failure.reason,
    );
}

fn list(paths: &[PathBuf]) {
    for path in paths {
        if let Some(name) = path.file_name() {
            println!("{}", name.to_string_lossy().escape_debug());
        }
    }
}

struct ConsoleMock;
impl Outbound for ConsoleMock {
    fn send<'a>(
        &'a self,
        _: RoomId,
        text: &'a str,
        _: watch::Receiver<bool>,
    ) -> BoxFuture<'a, std::result::Result<OutboundReceipt, OutboundError>> {
        Box::pin(async move {
            println!("Bot (mock): {}", text.escape_debug());
            Ok(OutboundReceipt::MockAccepted)
        })
    }

    fn send_message<'a>(
        &'a self,
        _: RoomId,
        message: &'a sculk_bot::OutgoingMessage,
        _: watch::Receiver<bool>,
    ) -> BoxFuture<'a, std::result::Result<OutboundReceipt, OutboundError>> {
        Box::pin(async move {
            let kind = if message.kind() == sculk_bot::MessageType::Reply {
                "quote"
            } else {
                "structured"
            };
            println!("Bot (mock {kind}): {}", message.text().escape_debug());
            Ok(OutboundReceipt::MockAccepted)
        })
    }
}
