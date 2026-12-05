use crate::{storage::Storage, Result};
use sculk_bot::RoomId;
use sculk_client::{
    checkpoint::FileStore,
    synchronization::{CheckpointStore, Cursor, MemoryStore},
};
use sculk_script::GlobalCounters;
use std::{
    fs::{DirBuilder, File},
    io::ErrorKind,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

struct Disk {
    checkpoint: FileStore,
    attempts: Option<FileStore>,
    uncertain: Option<FileStore>,
    effects: Vec<FileStore>,
    storage: Option<Arc<Mutex<Storage>>>,
}

/// A single runner stages commits through the Tracker's existing store interface.
/// The disk CAS must succeed before the runner continues or reports a commit.
pub(super) struct State {
    room: RoomId,
    pub staged: MemoryStore,
    pub committed: Cursor,
    pub attempted: Cursor,
    pub initialized: bool,
    pub counters: Arc<GlobalCounters>,
    activity: Option<Arc<sculk_bot::Activity>>,
    disk: Option<Arc<Mutex<Disk>>>,
    max_writes: u8,
}

fn create_directory(path: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {
            let parent = path.parent().ok_or("live state directory has no parent")?;
            File::open(parent)?.sync_all()?;
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err("cannot create private live state directory".into()),
    }
}

// Keep a legacy room's checkpoint and write fences in place.
fn legacy_room(path: &Path) -> Result<Option<RoomId>> {
    match path.symlink_metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let bytes = sculk_client::auth::read_private_file(path, 128)?;
    let mut lines = std::str::from_utf8(&bytes)?.lines();
    if lines.next() != Some("SCULK-CHECKPOINT-2") {
        return Err("unsupported legacy checkpoint format".into());
    }
    let id = lines.next().ok_or("missing legacy room")?.parse::<i64>()?;
    Ok(Some(RoomId::new(id)?))
}

impl State {
    pub fn scoped_directory(room: RoomId, path: &Path) -> Result<PathBuf> {
        let path = std::path::absolute(path)?;
        create_directory(&path)?;
        if !path.symlink_metadata()?.is_dir() {
            return Err("invalid checkpoint root".into());
        }
        let legacy = legacy_room(&path.join("checkpoint"))?;
        let attempts_path = path.join("write-attempts");
        let attempts = match attempts_path.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => legacy_room(&attempts_path.join("checkpoint"))?,
            Ok(_) => return Err("invalid legacy write directory".into()),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if legacy.is_some() && attempts.is_some() && legacy != attempts {
            return Err("legacy checkpoint and write fence disagree".into());
        }
        let owner = legacy.or(attempts);
        if owner.is_none() && attempts_path.symlink_metadata().is_ok() {
            return Err("unbound legacy write directory".into());
        }
        if path.join("checkpoint.next").symlink_metadata().is_ok() {
            return Err("unfinished legacy checkpoint".into());
        }
        // FileStore validates directory ownership, locks and checkpoint checksum.
        let root = FileStore::open(&path, owner.unwrap_or(room))?;
        if let Some(id) = attempts {
            let attempt = FileStore::open(&attempts_path, id)?;
            attempt.load(id)?;
        }
        drop(root);
        if owner == Some(room) {
            return Ok(path);
        }
        Ok(path.join(format!("room-{}", room.get())))
    }

    pub fn open(
        room: RoomId,
        path: &Path,
        writes: bool,
        max_writes: u8,
        storage_path: Option<&Path>,
    ) -> Result<Self> {
        if !(1..=4).contains(&max_writes) || (max_writes > 1 && !writes) {
            return Err("invalid durable write-attempt limit".into());
        }
        let path = std::path::absolute(path)?;
        create_directory(&path)?;
        let checkpoint = FileStore::open(&path, room)?;
        let committed = checkpoint.load(room)?;
        // A persisted zero is a real empty-room anchor. Only an entirely
        // absent checkpoint may bootstrap past earlier history.
        let initialized = match path.join("checkpoint").symlink_metadata() {
            Ok(_) => true,
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };

        let attempt_path = path.join("write-attempts");
        let attempts = if writes || attempt_path.symlink_metadata().is_ok() {
            create_directory(&attempt_path)?;
            Some(FileStore::open(&attempt_path, room)?)
        } else {
            None
        };
        let attempted = attempts
            .as_ref()
            .map(|store| store.load(room))
            .transpose()?
            .unwrap_or_default();
        let uncertainty_path = attempt_path.join("uncertain");
        let uncertain = if writes || uncertainty_path.symlink_metadata().is_ok() {
            create_directory(&uncertainty_path)?;
            let store = FileStore::open(&uncertainty_path, room)?;
            if store.load(room)?.get() > attempted.get() {
                return Err("uncertain write is ahead of the event write fence".into());
            }
            Some(store)
        } else {
            None
        };

        let mut effects = Vec::new();
        if max_writes > 1 {
            for position in 1..=max_writes {
                let directory = attempt_path.join(format!("effect-{position}"));
                create_directory(&directory)?;
                let store = FileStore::open(&directory, room)?;
                if store.load(room)?.get() > attempted.get() {
                    return Err("effect attempt is ahead of the event write fence".into());
                }
                effects.push(store);
            }
        }

        let (storage, counters) = match storage_path {
            Some(path) => {
                let (storage, counters) = Storage::open(path)?;
                (Some(Arc::new(Mutex::new(storage))), Arc::new(counters))
            }
            None => (None, Arc::default()),
        };
        Ok(Self {
            room,
            staged: MemoryStore::new(room, committed),
            committed,
            attempted,
            initialized,
            counters,
            activity: None,
            max_writes,
            disk: Some(Arc::new(Mutex::new(Disk {
                checkpoint,
                attempts,
                uncertain,
                effects,
                storage,
            }))),
        })
    }

    #[cfg(feature = "web")]
    pub fn share_storage(&mut self, owner: &Self) -> Result<()> {
        let storage = owner
            .disk
            .as_ref()
            .ok_or("missing shared durable state")?
            .lock()
            .map_err(|_| "private state lock failed")?
            .storage
            .clone();
        let mut disk = self
            .disk
            .as_ref()
            .ok_or("missing room durable state")?
            .lock()
            .map_err(|_| "private state lock failed")?;
        disk.storage = storage;
        self.counters = owner.counters.clone();
        Ok(())
    }

    pub fn probe(room: RoomId) -> Self {
        Self {
            room,
            staged: MemoryStore::new(room, Cursor::default()),
            committed: Cursor::default(),
            attempted: Cursor::default(),
            initialized: false,
            counters: Arc::default(),
            activity: None,
            disk: None,
            max_writes: 1,
        }
    }

    pub fn attach_activity(&mut self, activity: Arc<sculk_bot::Activity>) -> Result<()> {
        if let Some(disk) = &self.disk {
            let disk = disk.lock().map_err(|_| "private state lock failed")?;
            if let Some(storage) = &disk.storage {
                storage
                    .lock()
                    .map_err(|_| "shared storage lock failed")?
                    .load_activity(self.room, &activity)?;
            }
        }
        self.activity = Some(activity);
        Ok(())
    }

    /// Record the upper bound of live messages allowed to attempt a WRITE
    /// before handing the event to script code. No message body is persisted.
    pub async fn fence(&mut self, next: Cursor) -> Result<()> {
        if next.get() <= self.attempted.get() {
            return Err("write attempt already fenced".into());
        }
        if let Some(disk) = self.disk.clone() {
            let (room, expected) = (self.room, self.attempted);
            tokio::task::spawn_blocking(move || {
                let mut disk = disk.lock().map_err(|_| "private state lock failed")?;
                let store = disk.attempts.as_mut().ok_or("write fence unavailable")?;
                store
                    .commit(room, expected, next)
                    .map_err(|_| "write fence commit failed")
            })
            .await??;
        }
        self.attempted = next;
        Ok(())
    }

    pub fn admission(&self) -> Admission {
        Admission {
            room: self.room,
            event: self.attempted,
            disk: self.disk.clone(),
            max_writes: self.max_writes,
        }
    }

    /// Preserve the latest uncertain trigger independently of the observation
    /// cursor. This is an audit watermark, never a signal to replay a write.
    pub async fn record_uncertainty(&self) -> Result<()> {
        if let Some(disk) = self.disk.clone() {
            let (room, event) = (self.room, self.attempted);
            tokio::task::spawn_blocking(move || {
                let mut disk = disk.lock().map_err(|_| "private state lock failed")?;
                let store = disk
                    .uncertain
                    .as_mut()
                    .ok_or("uncertain write store unavailable")?;
                let prior = store
                    .load(room)
                    .map_err(|_| "uncertain write read failed")?;
                if event.get() > prior.get() {
                    store
                        .commit(room, prior, event)
                        .map_err(|_| "uncertain write checkpoint failed")?;
                }
                Ok::<(), &'static str>(())
            })
            .await??;
        }
        Ok(())
    }

    /// Persist script counters before publishing the processed cursor. A failed
    /// commit stops dispatch. Recovery treats historical messages as read-only.
    pub async fn flush(&mut self, save_counters: bool) -> Result<()> {
        let next = self.staged.load(self.room)?;
        if let Some(disk) = self.disk.clone() {
            let (room, expected) = (self.room, self.committed);
            let initialize = !self.initialized;
            let counters = self.counters.clone();
            let activity = self.activity.clone();
            tokio::task::spawn_blocking(move || {
                let mut disk = disk.lock().map_err(|_| "private state lock failed")?;
                if save_counters {
                    if let Some(storage) = &disk.storage {
                        let mut storage =
                            storage.lock().map_err(|_| "shared storage lock failed")?;
                        storage
                            .save(&counters)
                            .map_err(|_| "live counter commit failed")?;
                        if let Some(activity) = &activity {
                            storage
                                .save_activity(room, activity)
                                .map_err(|_| "live activity commit failed")?;
                        }
                    }
                }
                if initialize || next != expected {
                    disk.checkpoint
                        .commit(room, expected, next)
                        .map_err(|_| "live checkpoint commit failed")?;
                }
                Ok::<(), &'static str>(())
            })
            .await??;
        }
        self.committed = next;
        self.initialized = true;
        Ok(())
    }
}

/// Owned token for the active fenced event. No content is stored in an attempt.
pub(super) struct Admission {
    room: RoomId,
    event: Cursor,
    disk: Option<Arc<Mutex<Disk>>>,
    max_writes: u8,
}

impl Admission {
    pub fn room(&self) -> RoomId {
        self.room
    }

    pub fn limit(&self) -> usize {
        usize::from(self.max_writes)
    }

    pub async fn record(&self, index: usize) -> Result<()> {
        if self.max_writes == 1 {
            return Ok(());
        }
        let disk = self.disk.clone().ok_or("per-effect write store missing")?;
        let (room, event) = (self.room, self.event);
        tokio::task::spawn_blocking(move || {
            let mut disk = disk.lock().map_err(|_| "private state lock failed")?;
            let parent = disk.attempts.as_ref().ok_or("write fence unavailable")?;
            if parent.load(room).map_err(|_| "write fence read failed")? != event {
                return Err("active write fence changed");
            }
            let effect = disk
                .effects
                .get_mut(index)
                .ok_or("write attempt outside its count limit")?;
            let previous = effect
                .load(room)
                .map_err(|_| "effect write boundary read failed")?;
            if previous.get() >= event.get() {
                return Err("effect write was already fenced");
            }
            effect
                .commit(room, previous, event)
                .map_err(|_| "effect write boundary commit failed")
        })
        .await??;
        Ok(())
    }
}
