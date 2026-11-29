use sculk_script::GlobalCounters;
use std::path::Path;

#[cfg(unix)]
pub use unix::Storage;

#[cfg(not(unix))]
pub struct Storage;

#[cfg(not(unix))]
impl Storage {
    pub fn open(_: &Path) -> crate::Result<(Self, GlobalCounters)> {
        Err("private SQLite storage is supported on Unix".into())
    }
    pub fn save(&mut self, _: &GlobalCounters) -> crate::Result<()> {
        Err("private SQLite storage is supported on Unix".into())
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use rusqlite::{params, Connection, OpenFlags};
    #[cfg(feature = "live-validation")]
    use rusqlite::OptionalExtension;
    use sculk_script::StoredState;
    use std::{
        fs::{DirBuilder, File, OpenOptions},
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        time::Duration,
    };

    const COUNTERS_SCHEMA: &str =
        "CREATE TABLE counters (name TEXT PRIMARY KEY NOT NULL, value INTEGER NOT NULL) STRICT";
    const VARIABLES_SCHEMA: &str =
        "CREATE TABLE variables (name TEXT PRIMARY KEY NOT NULL, value BLOB NOT NULL) STRICT";

    const ACTIVITY_SCHEMA: &str =
        "CREATE TABLE activity (room INTEGER PRIMARY KEY NOT NULL, value BLOB NOT NULL) STRICT";
    #[cfg(feature = "live-validation")]
    const ACTIVITY_LIMIT: usize = 4 * 1024 * 1024;

    pub struct Storage {
        connection: Connection,
        prior: StoredState,
        _lock: File,
    }

    fn private_file(path: &Path) -> crate::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(path)
            .map_err(|_| "cannot open a private state file")?;
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.mode() & 0o077 != 0
            || metadata.nlink() != 1
            || metadata.uid() != rustix::process::geteuid().as_raw()
        {
            return Err(
                "state files require a private regular file owned by the current user".into(),
            );
        }
        Ok(file)
    }

    impl Storage {
        pub fn open(path: &Path) -> crate::Result<(Self, GlobalCounters)> {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .ok_or("state path requires a private parent directory")?;
            match DirBuilder::new().mode(0o700).create(parent) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("cannot create the state directory".into()),
            }
            let metadata = std::fs::symlink_metadata(parent)?;
            if !metadata.is_dir()
                || metadata.mode() & 0o077 != 0
                || metadata.uid() != rustix::process::geteuid().as_raw()
            {
                return Err("state directory must be private and owned by the current user".into());
            }
            let mut lock_path = path.as_os_str().to_owned();
            lock_path.push(".lock");
            let lock = private_file(Path::new(&lock_path))?;
            rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
                .map_err(|_| "state database is already in use")?;
            let _database = private_file(path)?;
            let mut connection = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .map_err(|_| "cannot open the SQLite state database")?;
            connection.busy_timeout(Duration::from_millis(250))?;
            // A bounded page count limits both integrity checks and data growth.
            let pages =
                connection.query_row("PRAGMA page_count", [], |row| row.get::<_, u32>(0))?;
            if pages > 4096 {
                return Err("state database exceeds its page limit".into());
            }
            connection.pragma_update(None, "max_page_count", 4096)?;
            connection.pragma_update(None, "trusted_schema", false)?;
            connection.pragma_update(None, "synchronous", "FULL")?;
            let check: String =
                connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
            if check != "ok" {
                return Err("state database failed integrity check".into());
            }
            let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            match version {
                0 => {
                    let existing: u32 =
                        connection.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |row| {
                            row.get(0)
                        })?;
                    if existing != 0 {
                        return Err("unrecognized unversioned state database".into());
                    }
                    let tx = connection.transaction()?;
                    tx.execute(COUNTERS_SCHEMA, [])?;
                    tx.execute(VARIABLES_SCHEMA, [])?;
                    tx.execute(ACTIVITY_SCHEMA, [])?;
                    tx.pragma_update(None, "user_version", 3)?;
                    tx.commit()?;
                }
                1 => {
                    verify_tables(&connection, 1)?;
                    let tx = connection.transaction()?;
                    tx.execute(VARIABLES_SCHEMA, [])?;
                    tx.execute(ACTIVITY_SCHEMA, [])?;
                    tx.pragma_update(None, "user_version", 3)?;
                    tx.commit()?;
                }
                2 => {
                    verify_tables(&connection, 2)?;
                    let tx = connection.transaction()?;
                    tx.execute(ACTIVITY_SCHEMA, [])?;
                    tx.pragma_update(None, "user_version", 3)?;
                    tx.commit()?;
                }
                3 => {}
                _ => return Err("unsupported state database version".into()),
            }
            verify_tables(&connection, 3)?;
            let counters = {
                let mut stmt = connection
                    .prepare("SELECT name, value FROM counters ORDER BY name LIMIT 257")?;
                let entries = stmt
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<(String, i64)>>>()?;
                entries
            };
            let variables = {
                let mut statement = connection
                    .prepare("SELECT name, value FROM variables ORDER BY name LIMIT 257")?;
                let entries = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                })?;
                entries
                    .map(|entry| -> crate::Result<_> {
                        let (name, bytes) = entry?;
                        if bytes.len() > 128 * 1024 {
                            return Err("stored variable exceeds its encoding limit".into());
                        }
                        let value = serde_json::from_slice(&bytes)
                            .map_err(|_| "invalid stored variable encoding")?;
                        Ok((name, value))
                    })
                    .collect::<crate::Result<Vec<_>>>()?
            };
            let counters = GlobalCounters::from_state(StoredState {
                counters,
                variables,
            })?;
            let prior = counters.snapshot_state()?;
            Ok((
                Self {
                    connection,
                    prior,
                    _lock: lock,
                },
                counters,
            ))
        }

        #[cfg(feature = "live-validation")]
        pub fn load_activity(
            &self,
            room: sculk_bot::RoomId,
            activity: &sculk_bot::Activity,
        ) -> crate::Result<()> {
            let bytes: Option<Vec<u8>> = self
                .connection
                .query_row(
                    "SELECT value FROM activity WHERE room = ?1",
                    [room.get()],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(bytes) = bytes {
                if bytes.len() > ACTIVITY_LIMIT {
                    return Err("stored activity exceeds its encoding limit".into());
                }
                let snapshot = serde_json::from_slice(&bytes)?;
                activity.restore_room(room, snapshot)?;
            }
            Ok(())
        }

        #[cfg(feature = "live-validation")]
        pub fn save_activity(
            &mut self,
            room: sculk_bot::RoomId,
            activity: &sculk_bot::Activity,
        ) -> crate::Result<()> {
            let bytes = serde_json::to_vec(&activity.snapshot_room(room)?)?;
            if bytes.len() > ACTIVITY_LIMIT {
                return Err("activity exceeds its encoding limit".into());
            }
            self.connection.execute(
                "INSERT INTO activity (room, value) VALUES (?1, ?2)
                 ON CONFLICT(room) DO UPDATE SET value = excluded.value",
                params![room.get(), bytes],
            )?;
            Ok(())
        }

        pub fn save(&mut self, counters: &GlobalCounters) -> crate::Result<()> {
            let snapshot = counters.snapshot_state()?;
            if snapshot == self.prior {
                return Ok(());
            }
            let tx = self.connection.transaction()?;
            if snapshot.counters != self.prior.counters {
                tx.execute("DELETE FROM counters", [])?;
                let mut insert =
                    tx.prepare("INSERT INTO counters (name, value) VALUES (?1, ?2)")?;
                for (name, value) in &snapshot.counters {
                    insert.execute(params![name, value])?;
                }
            }
            if snapshot.variables != self.prior.variables {
                tx.execute("DELETE FROM variables", [])?;
                let mut insert =
                    tx.prepare("INSERT INTO variables (name, value) VALUES (?1, ?2)")?;
                for (name, value) in &snapshot.variables {
                    let bytes =
                        serde_json::to_vec(value).map_err(|_| "cannot encode stored variable")?;
                    if bytes.len() > 128 * 1024 {
                        return Err("stored variable exceeds its encoding limit".into());
                    }
                    insert.execute(params![name, bytes])?;
                }
            }
            tx.commit()?;
            self.prior = snapshot;
            Ok(())
        }
    }

    fn verify_tables(connection: &Connection, version: u32) -> crate::Result<()> {
        let (expected, actual): (u32, u32) = connection.query_row(
            "SELECT COUNT(*), COUNT(CASE WHEN type = 'table' AND
                ((name = 'counters' AND sql = ?1) OR (?4 >= 2 AND name = 'variables' AND sql = ?2)
                 OR (?4 >= 3 AND name = 'activity' AND sql = ?3))
                THEN 1 END) FROM sqlite_schema WHERE sql IS NOT NULL",
            params![COUNTERS_SCHEMA, VARIABLES_SCHEMA, ACTIVITY_SCHEMA, version],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if expected != actual || expected != version {
            return Err("unexpected objects in the state database schema".into());
        }
        Ok(())
    }
}
