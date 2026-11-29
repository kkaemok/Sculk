use sculk_bot::{Decision, MemoryPermissions, PermissionId, RoomId, SenderId};
use sculk_script::Limits;
use serde::Deserialize;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const CONFIG_BYTES: u64 = 65_536;

#[derive(Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    pub bot: BotSettings,
    pub limits: LimitsSettings,
    pub storage: StorageSettings,
    pub live: LiveSettings,
    pub statistics: StatisticsSettings,
    pub web: WebSettings,
    pub offline_schedule: OfflineSchedule,
    pub permissions: Vec<Permission>,
    pub rooms: Vec<RoomSettings>,
    pub http: crate::http::Settings,
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebSettings {
    pub enabled: bool,
    pub bind: std::net::IpAddr,
    pub port: u16,
    pub public_origin: Option<String>,
    pub trusted_proxy: Option<std::net::IpAddr>,
    pub session_timeout_minutes: u64,
}
impl Default for WebSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            bind: std::net::Ipv4Addr::LOCALHOST.into(),
            port: 8080,
            public_origin: None,
            trusted_proxy: None,
            session_timeout_minutes: 30,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OfflineSchedule {
    pub run_for_ms: u64,
    pub timers: Vec<OfflineTimer>,
}
impl Default for OfflineSchedule {
    fn default() -> Self {
        Self {
            run_for_ms: 10_000,
            timers: Vec::new(),
        }
    }
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfflineTimer {
    pub room: i64,
    pub after_ms: u64,
    pub every_ms: Option<u64>,
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatisticsSettings {
    pub enabled: bool,
    pub member_capacity: usize,
    pub timezone_offset_minutes: i16,
}
impl Default for StatisticsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            member_capacity: 1024,
            timezone_offset_minutes: 0,
        }
    }
}
impl StatisticsSettings {
    pub fn open(&self, rooms: &[RoomId]) -> crate::Result<Option<Arc<sculk_bot::Activity>>> {
        if self.enabled {
            Ok(Some(Arc::new(sculk_bot::Activity::new(
                rooms,
                self.member_capacity,
                self.timezone_offset_minutes,
            )?)))
        } else {
            Ok(None)
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BotSettings {
    pub scripts: PathBuf,
    pub default_prefixes: Vec<String>,
    pub case_sensitive: bool,
    pub offline_room: i64,
    pub offline_sender: i64,
}

impl Default for BotSettings {
    fn default() -> Self {
        Self {
            scripts: "scripts".into(),
            default_prefixes: vec!["!".into(), "/".into()],
            case_sensitive: true,
            offline_room: 1,
            offline_sender: 2,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsSettings {
    pub event_capacity: usize,
    pub handler_ms: u64,
}
impl Default for LimitsSettings {
    fn default() -> Self {
        Self {
            event_capacity: 16,
            handler_ms: 100,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageSettings {
    pub enabled: bool,
    pub path: PathBuf,
    pub commit_every: usize,
}
impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            path: "data/sculk.db".into(),
            commit_every: 1,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LiveSettings {
    #[cfg_attr(not(all(unix, feature = "live-validation")), allow(dead_code))]
    pub checkpoint_dir: Option<PathBuf>,
    #[cfg_attr(not(all(unix, feature = "live-validation")), allow(dead_code))]
    pub enable_write: bool,
    #[cfg_attr(not(all(unix, feature = "live-validation")), allow(dead_code))]
    pub member_directory: bool,
    pub write_interval_seconds: u64,
    pub max_writes_per_event: u8,
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self {
            checkpoint_dir: None,
            enable_write: false,
            member_directory: false,
            write_interval_seconds: 2,
            max_writes_per_event: 1,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    pub name: String,
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub sender: i64,
    pub room: i64,
    pub grant: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomSettings {
    pub id: i64,
    #[serde(default)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    pub blocked_members: Vec<i64>,
}

impl Configuration {
    pub fn read(path: &Path) -> crate::Result<Self> {
        let file = File::open(path).map_err(|_| "cannot open Sculk configuration")?;
        let mut bytes = Vec::new();
        file.take(CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > CONFIG_BYTES {
            return Err("configuration exceeds 64 KiB".into());
        }
        let text = std::str::from_utf8(&bytes)?;
        let config: Self = toml::from_str(text).map_err(|_| "invalid Sculk TOML configuration")?;
        if config.web.port == 0
            || !(5..=120).contains(&config.web.session_timeout_minutes)
            || config
                .web
                .public_origin
                .as_ref()
                .is_some_and(|origin| origin.len() > 256)
            || (config.web.enabled
                && !config.web.bind.is_loopback()
                && config.web.trusted_proxy.is_none())
        {
            return Err("invalid web port, origin, proxy or session timeout".into());
        }
        if !(1..=128).contains(&config.limits.event_capacity)
            || !(1..=30_000).contains(&config.limits.handler_ms)
            || config.permissions.len() > 128
            || config.rooms.len() > 128
        {
            return Err("configuration limit exceeded".into());
        }
        if !(1..=256).contains(&config.storage.commit_every) {
            return Err("storage.commit_every must be within 1..256".into());
        }
        if !(1..=60).contains(&config.live.write_interval_seconds) {
            return Err("write_interval_seconds must be within 1..60".into());
        }
        if !(1..=4).contains(&config.live.max_writes_per_event)
            || (config.live.max_writes_per_event > 1
                && (!config.live.enable_write
                    || config.limits.handler_ms
                        <= u64::from(config.live.max_writes_per_event - 1)
                            * config.live.write_interval_seconds
                            * 1000))
        {
            return Err("multi-write requires enabled live writes and a handler deadline above the minimum pacing time".into());
        }
        let valid_delay = |ms| (10..=604_800_000).contains(&ms);
        if !(10..=300_000).contains(&config.offline_schedule.run_for_ms)
            || config.offline_schedule.timers.len() > 128
            || config.offline_schedule.timers.iter().any(|timer| {
                !valid_delay(timer.after_ms)
                    || timer.every_ms.is_some_and(|ms| !valid_delay(ms))
                    || if config.rooms.is_empty() {
                        timer.room != config.bot.offline_room
                    } else {
                        !config.rooms.iter().any(|room| room.id == timer.room)
                    }
            })
        {
            return Err("invalid offline schedule, delay or room scope".into());
        }
        if !(1..=4096).contains(&config.statistics.member_capacity)
            || !(-840..=840).contains(&config.statistics.timezone_offset_minutes)
        {
            return Err("invalid bounded statistics configuration".into());
        }
        let default_room = RoomId::new(config.bot.offline_room)?;
        SenderId::new(config.bot.offline_sender)?;
        let mut rooms = std::collections::HashSet::new();
        for room in &config.rooms {
            if !rooms.insert(RoomId::new(room.id)?) {
                return Err("duplicate room configuration".into());
            }
        }
        if !rooms.is_empty() && !rooms.contains(&default_room) {
            return Err("offline_room must appear in the configured room list".into());
        }
        Ok(config)
    }

    pub fn script_limits(&self) -> Limits {
        Limits {
            handler_time: Duration::from_millis(self.limits.handler_ms),
            ..Limits::default()
        }
    }

    pub fn install_permissions(&self, bot: &mut sculk_bot::Bot) -> crate::Result<()> {
        let mut store = MemoryPermissions::default();
        for setting in &self.permissions {
            let permission = PermissionId::new(&setting.name)?;
            bot.permission(permission.clone(), setting.default)?;
            let mut seen = std::collections::HashSet::new();
            for rule in &setting.rules {
                let (sender, room) = (SenderId::new(rule.sender)?, RoomId::new(rule.room)?);
                if !seen.insert((sender, room)) {
                    return Err("duplicate permission rule".into());
                }
                store.set(
                    permission.clone(),
                    sender,
                    Some(room),
                    if rule.grant {
                        Decision::Grant
                    } else {
                        Decision::Deny
                    },
                )?;
            }
        }
        bot.permission_store(Arc::new(store));
        let mut blocklist = sculk_bot::Blocklist::default();
        for room in &self.rooms {
            let room_id = RoomId::new(room.id)?;
            for &member in &room.blocked_members {
                if !blocklist.insert(room_id, sculk_bot::RoomMemberId::new(member)?)? {
                    return Err("duplicate local room blocklist member".into());
                }
            }
        }
        bot.blocklist(blocklist);
        Ok(())
    }
}
