//! Descriptor-relative script and private state access. HTTP parameters are leaf names.
use crate::Result;
use rustix::fs::{self, Dir, Mode, OFlags, RenameFlags};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

pub(super) struct Files {
    pub scripts: Arc<Folder>,
    pub private: Folder,
    pub config: Folder,
    pub private_path: PathBuf,
    _owner: File,
}

pub(crate) struct Folder(File);

impl Folder {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let absolute = std::path::absolute(path)?;
        let mut dir = fs::open(
            "/",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        for component in absolute.components() {
            match component {
                Component::Normal(segment) => {
                    dir = fs::openat(
                        dir,
                        segment,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::empty(),
                    )?;
                }
                Component::RootDir | Component::CurDir => {}
                _ => return Err("unsafe managed directory".into()),
            }
        }
        Ok(Self(dir.into()))
    }

    pub fn read(&self, name: &str, limit: usize) -> io::Result<Vec<u8>> {
        let file: File = fs::openat(
            &self.0,
            name,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?
        .into();
        let stat = file.metadata()?;
        if !stat.is_file()
            || stat.nlink() != 1
            || stat.uid() != rustix::process::geteuid().as_raw()
            || stat.len() > limit as u64
            || stat.mode() & 0o022 != 0
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    pub fn exists(&self, name: &str) -> io::Result<bool> {
        match fs::statat(&self.0, name, fs::AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => Ok(true),
            Err(rustix::io::Errno::NOENT) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    pub fn atomic(&self, name: &str, bytes: &[u8], replace: bool) -> Result<()> {
        let temporary = format!(".sculk-{}.tmp", super::security::token()?);
        let mut file: File = fs::openat(
            &self.0,
            temporary.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?
        .into();
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            if replace {
                fs::renameat(&self.0, temporary.as_str(), &self.0, name)?;
            } else {
                fs::renameat_with(
                    &self.0,
                    temporary.as_str(),
                    &self.0,
                    name,
                    RenameFlags::NOREPLACE,
                )?;
            }
            self.0.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::unlinkat(&self.0, temporary.as_str(), fs::AtFlags::empty());
        }
        result
    }

    pub fn rename(&self, name: &str, next: &str) -> Result<()> {
        self.read(name, 65_536)?;
        fs::renameat_with(&self.0, name, &self.0, next, RenameFlags::NOREPLACE)?;
        self.0.sync_all()?;
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        self.read(name, 65_536)?;
        fs::unlinkat(&self.0, name, fs::AtFlags::empty())?;
        self.0.sync_all()?;
        Ok(())
    }

    pub fn entries(&self, prefix: &str, suffix: &str) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for (index, entry) in Dir::read_from(&self.0)?.enumerate() {
            if index >= 4096 {
                return Err("directory entry limit".into());
            }
            let entry = entry?;
            if let Ok(name) = entry.file_name().to_str() {
                if name.starts_with(prefix) && name.ends_with(suffix) {
                    names.push(name.to_owned());
                }
            }
        }
        Ok(names)
    }

    pub fn scripts(&self) -> Result<Vec<String>> {
        use std::os::unix::ffi::OsStrExt;
        let mut names = Vec::new();
        for (index, entry) in Dir::read_from(&self.0)?.enumerate() {
            if index >= 4096 {
                return Err("script directory entry limit".into());
            }
            let entry = entry?;
            let file = OsStr::from_bytes(entry.file_name().to_bytes());
            if let Some(name) = file.to_str().filter(|name| script_name(name)) {
                self.read(name, 65_536)?;
                names.push(name.into());
                if names.len() > 16 {
                    return Err("script count limit".into());
                }
            }
        }
        names.sort_unstable();
        Ok(names)
    }
}

impl Files {
    pub fn open(root: &Path, scripts: &Path) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let private_path = std::path::absolute(root.join("private"))?;
        match std::fs::DirBuilder::new().mode(0o700).create(&private_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let private = Folder::open(&private_path)?;
        let metadata = private.0.metadata()?;
        if metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.permissions().mode() & 0o077 != 0
        {
            return Err("web private directory must be owned by Sculk and mode 0700".into());
        }
        let lock: File = fs::openat(
            &private.0,
            "web.lock",
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?
        .into();
        let metadata = lock.metadata()?;
        if !metadata.is_file()
            || metadata.nlink() != 1
            || metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.mode() & 0o077 != 0
        {
            return Err("unsafe web ownership lock".into());
        }
        lock.try_lock().map_err(|_| "web state is already in use")?;
        Ok(Self {
            scripts: Arc::new(Folder::open(&root.join(scripts))?),
            private,
            config: Folder::open(root)?,
            private_path,
            _owner: lock,
        })
    }
}

pub(super) fn script_name(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(extension, "sc" | "sculk")
        && !stem.is_empty()
        && name.len() <= 128
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
}
