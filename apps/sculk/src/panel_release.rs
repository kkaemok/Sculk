//! Hydrodactyl/Pterodactyl release selection. This code never loads bot configuration.
use crate::Result;
use reqwest::{redirect, Client, Response};
use ring::digest::{Context, SHA256};
use serde::Deserialize;
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        fs::{symlink, DirBuilderExt, OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::Duration,
};

const REPOSITORY: &str = "kkaemok/Sculk";
const API: &str = "https://api.github.com/repos/kkaemok/Sculk";
const DOWNLOADS: &str = "https://github.com/kkaemok/Sculk/releases/download";
const WORKFLOW: &str = ".github/workflows/distribution.yml";
const METADATA_LIMIT: usize = 128 * 1024;
const BINARY_LIMIT: u64 = 64 * 1024 * 1024;
const NETWORK_BUDGET: Duration = Duration::from_secs(30);

pub(super) fn run(args: &[&str]) -> Result<ExitCode> {
    if let ["probe", args @ ..] = args {
        match args {
            [] => {}
            [commit] if Some(*commit) == option_env!("SCULK_DISTRIBUTION_COMMIT") => {}
            _ => return Err("unexpected distribution commit".into()),
        }
        return Ok(ExitCode::SUCCESS);
    }
    if rustix::process::geteuid().is_root() {
        return Err("run the panel launcher as its non-root service user".into());
    }
    let store = Store::open(Path::new(".sculk"))?;
    let lock = store.lock()?;
    match args {
        ["launch"] => {
            let policy = Policy::from_env();
            let current = store.current()?;
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(startup(&store, &current, &policy, GitHub::new))?;
            let selected = store.current()?;
            eprintln!("Sculk panel starting {selected}.");
            // Keep the lock in the versioned start script and its final exec.
            // Both the installer and subsequent launches use the same flock.
            rustix::io::fcntl_setfd(&lock, rustix::io::FdFlags::empty())?;
            Err(Command::new(store.release(&selected)?.join("start"))
                .exec()
                .into())
        }
        ["rollback"] => {
            let previous = store.rollback()?;
            println!("Selected {previous}. Automatic updates are paused.");
            Ok(ExitCode::SUCCESS)
        }
        ["resume"] => {
            store.hold(false)?;
            println!("Removed the local rollback hold. Startup settings still apply.");
            Ok(ExitCode::SUCCESS)
        }
        _ => Err("use panel-release launch, rollback or resume".into()),
    }
}

#[derive(Default)]
struct Policy {
    auto: bool,
    official: bool,
    channel: String,
    pin: String,
}

impl Policy {
    fn from_env() -> Self {
        Self {
            auto: env::var("SCULK_AUTO_UPDATE").map_or(true, |value| value == "true"),
            official: env::var("SCULK_REPOSITORY")
                .map_or(true, |value| value == "https://github.com/kkaemok/Sculk"),
            channel: env::var("SCULK_UPDATE_CHANNEL").unwrap_or_else(|_| "main".into()),
            pin: env::var("SCULK_COMMIT").unwrap_or_default(),
        }
    }
}

async fn startup(
    store: &Store<'_>,
    current: &str,
    policy: &Policy,
    connect: impl FnOnce() -> Result<GitHub>,
) -> Result<()> {
    if !policy.pin.is_empty() {
        if !hex(&policy.pin, 40) {
            return Err("SCULK_COMMIT must be a full lowercase Git commit SHA".into());
        }
        if store.release(&policy.pin).is_ok() {
            return store.activate(current, &policy.pin);
        }
        if !policy.official || policy.channel != "main" {
            return Err("install the pinned commit before starting this deployment".into());
        }
        let github = connect()?;
        tokio::time::timeout(
            NETWORK_BUDGET,
            github.update(store, current, Some(&policy.pin), host_arch()?),
        )
        .await
        .map_err(|_| "pinned release download timed out")??;
    } else if policy.auto && policy.official && policy.channel == "main" {
        // A single bounded attempt. No retry or runtime restart is triggered here.
        let update = async {
            if !store.held()? {
                connect()?
                    .update(store, current, None, host_arch()?)
                    .await?;
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        match tokio::time::timeout(NETWORK_BUDGET, update).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("Sculk startup update skipped: {error}."),
            Err(_) => eprintln!("Sculk startup update timed out; keeping the installed release."),
        }
    }
    Ok(())
}

struct Store<'a> {
    root: &'a Path,
}

impl<'a> Store<'a> {
    fn open(root: &'a Path) -> Result<Self> {
        if !fs::symlink_metadata(root)?.is_dir()
            || !fs::symlink_metadata(root.join("releases"))?.is_dir()
        {
            return Err("unsafe panel release directories".into());
        }
        Ok(Self { root })
    }

    fn lock(&self) -> Result<File> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(self.root.join("startup.lock"))?;
        if !lock.metadata()?.is_file() {
            return Err("invalid panel startup lock".into());
        }
        lock.try_lock()
            .map_err(|_| "panel already running or release operation in progress")?;
        Ok(lock)
    }

    fn current(&self) -> Result<String> {
        self.link("current")
    }

    fn link(&self, name: &str) -> Result<String> {
        let link = fs::read_link(self.root.join(name))?;
        let commit = link
            .to_str()
            .and_then(|link| link.strip_prefix("releases/"))
            .ok_or("invalid release link")?;
        self.release(commit)?;
        Ok(commit.into())
    }

    fn release(&self, commit: &str) -> Result<PathBuf> {
        if !hex(commit, 40) {
            return Err("invalid release commit".into());
        }
        let path = self.root.join("releases").join(commit);
        if !fs::symlink_metadata(&path)?.is_dir() {
            return Err("unsafe release directory".into());
        }
        for name in ["sculk", "start"] {
            let metadata = fs::symlink_metadata(path.join(name))?;
            if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
                return Err("release is incomplete or unsafe".into());
            }
        }
        Ok(path)
    }

    fn held(&self) -> Result<bool> {
        match self.root.join("hold").symlink_metadata() {
            Ok(metadata) if metadata.is_file() => Ok(true),
            Ok(_) => Err("invalid release hold file".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn hold(&self, enabled: bool) -> Result<()> {
        let path = self.root.join("hold");
        if enabled {
            if !self.held()? {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)?
                    .sync_all()?;
            }
        } else if self.held()? {
            fs::remove_file(path)?;
        }
        File::open(self.root)?.sync_all()?;
        Ok(())
    }

    fn activate(&self, current: &str, commit: &str) -> Result<()> {
        self.release(commit)?;
        if commit != current {
            let stage = tempfile::tempdir_in(self.root)?;
            symlink(
                Path::new("releases").join(current),
                stage.path().join("previous"),
            )?;
            symlink(
                Path::new("releases").join(commit),
                stage.path().join("current"),
            )?;
            fs::rename(stage.path().join("previous"), self.root.join("previous"))?;
            File::open(self.root)?.sync_all()?;
            fs::rename(stage.path().join("current"), self.root.join("current"))?;
            // If the final fsync fails the pointer has already changed. The
            // target is still complete and the launcher re-reads the pointer.
            if File::open(self.root)
                .and_then(|dir| dir.sync_all())
                .is_err()
            {
                eprintln!("Sculk could not sync the new release pointer to disk.");
            }
        }
        Ok(())
    }

    fn rollback(&self) -> Result<String> {
        let current = self.current()?;
        let previous = self.link("previous")?;
        if previous == current {
            return Err("no distinct previous release is installed".into());
        }
        self.hold(true)?;
        self.activate(&current, &previous)?;
        Ok(previous)
    }
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Copy)]
enum Arch {
    X86_64,
    Aarch64,
}

fn host_arch() -> Result<Arch> {
    match env::consts::ARCH {
        "x86_64" => Ok(Arch::X86_64),
        "aarch64" => Ok(Arch::Aarch64),
        _ => Err("no panel distribution for this architecture".into()),
    }
}

impl Arch {
    fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }

    fn verify_elf(self, path: &Path) -> Result<()> {
        let mut header = [0; 20];
        File::open(path)?.read_exact(&mut header)?;
        let machine = match self {
            Self::X86_64 => 62,
            Self::Aarch64 => 183,
        };
        if header[..7] != *b"\x7fELF\x02\x01\x01"
            || u16::from_le_bytes([header[18], header[19]]) != machine
        {
            return Err("binary architecture does not match this Linux host".into());
        }
        Ok(())
    }

    fn probe(self, binary: &Path, commit: &str) -> Result<()> {
        self.verify_elf(binary)?;
        let compatible = Command::new("/usr/bin/timeout")
            .args(["--kill-after=1s", "5s"])
            .arg(fs::canonicalize(binary)?)
            .args(["panel-release", "probe", commit])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !compatible.success() {
            return Err("new binary failed its native execution and commit check".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
struct GitHub {
    client: Client,
    api: String,
    downloads: String,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    id: u64,
    run_attempt: u64,
    head_sha: String,
    head_branch: String,
    event: String,
    path: String,
    status: String,
    conclusion: Option<String>,
    head_repository: Repository,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

#[derive(Deserialize)]
struct GitObject {
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct GitRef {
    object: GitObject,
}

#[derive(Deserialize)]
struct Tag {
    object: GitObject,
    tag: String,
    message: String,
}

#[derive(Deserialize)]
struct Comparison {
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    commit: String,
    run_id: u64,
    run_attempt: u64,
    x86_64: Artifact,
    aarch64: Artifact,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    sha256: String,
    bytes: u64,
}

impl GitHub {
    fn new() -> Result<Self> {
        let client = Client::builder()
            .user_agent("Sculk-panel-release/1")
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(22))
            .redirect(redirect::Policy::custom(|attempt| {
                let from = attempt.previous();
                let url = attempt.url();
                if from.len() == 1
                    && from[0].host_str() == Some("github.com")
                    && url.scheme() == "https"
                    && url.port_or_known_default() == Some(443)
                    && matches!(
                        url.host_str(),
                        Some(
                            "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                    )
                {
                    attempt.follow()
                } else {
                    attempt.error("unapproved release redirect")
                }
            }))
            .build()?;
        Ok(Self {
            client,
            api: API.into(),
            downloads: DOWNLOADS.into(),
        })
    }

    async fn metadata<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let mut response = self
            .client
            .get(format!("{}{path}", self.api))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(|_| "GitHub release metadata unavailable")?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "incomplete release metadata")?
        {
            if bytes.len() + chunk.len() > METADATA_LIMIT {
                return Err("release metadata exceeds size limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| "invalid GitHub release metadata".into())
    }

    async fn update(
        &self,
        store: &Store<'_>,
        current: &str,
        pin: Option<&str>,
        arch: Arch,
    ) -> Result<()> {
        let pin_filter = pin.map_or_else(String::new, |pin| format!("&head_sha={pin}"));
        let runs: Runs = self
            .metadata(&format!(
                "/actions/workflows/distribution.yml/runs?branch=main&event=push&status=success&per_page=1{pin_filter}"
            ))
            .await?;
        let run = runs
            .workflow_runs
            .first()
            .ok_or("no verified main distribution was found")?;
        if run.path != WORKFLOW
            || run.event != "push"
            || run.head_branch != "main"
            || run.status != "completed"
            || run.conclusion.as_deref() != Some("success")
            || run.head_repository.full_name != REPOSITORY
            || run.id == 0
            || run.run_attempt == 0
            || !hex(&run.head_sha, 40)
            || pin.is_some_and(|pin| pin != run.head_sha)
        {
            return Err("release workflow provenance did not match".into());
        }
        if run.head_sha == current {
            return Ok(());
        }
        if pin.is_none() {
            // GitHub includes the changed files only on page 1. Only the
            // comparison status is needed here, even for a large update.
            let compare: Comparison = self
                .metadata(&format!(
                    "/compare/{current}...{}?per_page=1&page=2",
                    run.head_sha
                ))
                .await?;
            if compare.status != "ahead" {
                return Err("published commit is not a descendant of the installed release".into());
            }
        }
        let name = format!("sculk-main-{}-{}-{}", run.head_sha, run.id, run.run_attempt);
        let git_ref: GitRef = self.metadata(&format!("/git/ref/tags/{name}")).await?;
        if git_ref.object.kind != "tag" || !hex(&git_ref.object.sha, 40) {
            return Err("expected an annotated distribution tag".into());
        }
        let tag: Tag = self
            .metadata(&format!("/git/tags/{}", git_ref.object.sha))
            .await?;
        if tag.tag != name || tag.object.kind != "commit" || tag.object.sha != run.head_sha {
            return Err("distribution tag does not match the workflow commit".into());
        }
        let manifest: Manifest =
            serde_json::from_str(&tag.message).map_err(|_| "invalid distribution manifest")?;
        if manifest.schema != 1
            || manifest.commit != run.head_sha
            || manifest.run_id != run.id
            || manifest.run_attempt != run.run_attempt
        {
            return Err("manifest does not match the workflow run".into());
        }
        let artifact = match arch {
            Arch::X86_64 => manifest.x86_64,
            Arch::Aarch64 => manifest.aarch64,
        };
        if !(64..=BINARY_LIMIT).contains(&artifact.bytes) || !hex(&artifact.sha256, 64) {
            return Err("invalid distribution artifact limits".into());
        }

        let releases = store.root.join("releases");
        let target = releases.join(&run.head_sha);
        if target.symlink_metadata().is_ok() {
            let binary = store.release(&run.head_sha)?.join("sculk");
            artifact.verify(&binary)?;
            arch.probe(&binary, &run.head_sha)?;
            return store.activate(current, &run.head_sha);
        }
        // Only the launcher holding startup.lock can stage a release. Bound
        // abandoned downloads to one staging area across abrupt termination.
        let pending = releases.join(".pending");
        match pending.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(&pending)?,
            Ok(_) => return Err("unsafe staging directory".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        fs::DirBuilder::new().mode(0o700).create(&pending)?;
        let stage = tempfile::tempdir_in(&pending)?;
        let binary = stage.path().join("sculk");
        self.download(&name, arch, &artifact, &binary).await?;
        artifact.verify(&binary)?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700))?;
        arch.probe(&binary, &run.head_sha)?;
        let launcher = stage.path().join("start");
        fs::copy(store.release(current)?.join("start"), &launcher)?;
        File::open(&binary)?.sync_all()?;
        File::open(&launcher)?.sync_all()?;
        File::open(stage.path())?.sync_all()?;
        fs::rename(stage.path(), target)?;
        File::open(&pending)?.sync_all()?;
        File::open(&releases)?.sync_all()?;
        store.activate(current, &run.head_sha)
    }

    async fn download(
        &self,
        name: &str,
        arch: Arch,
        artifact: &Artifact,
        destination: &Path,
    ) -> Result<()> {
        let url = format!("{}/{name}/sculk-linux-{}", self.downloads, arch.name());
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(|_| "distribution binary unavailable")?;
        if response
            .content_length()
            .is_some_and(|size| size != artifact.bytes)
        {
            return Err("binary length does not match the manifest".into());
        }
        let mut downloaded = 0;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(destination)?;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "binary download was interrupted")?
        {
            downloaded += chunk.len() as u64;
            if downloaded > artifact.bytes {
                return Err("binary exceeds its verified size".into());
            }
            file.write_all(&chunk)?;
        }
        if downloaded != artifact.bytes {
            return Err("binary download was truncated".into());
        }
        Ok(())
    }
}

impl Artifact {
    fn verify(&self, binary: &Path) -> Result<()> {
        let file = File::open(binary)?;
        if file.metadata()?.len() != self.bytes {
            return Err("binary size does not match the manifest".into());
        }
        let mut file = file.take(self.bytes + 1);
        let mut hash = Context::new(&SHA256);
        let mut buffer = [0; 32 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
        }
        let actual: String = hash
            .finish()
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual != self.sha256 {
            return Err("binary SHA-256 verification failed".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
