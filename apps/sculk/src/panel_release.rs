//! Hydrodactyl/Pterodactyl release selection. This code never loads bot configuration.
use crate::Result;
use reqwest::{redirect, Client, Response};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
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
const PANEL_START: &[u8] = include_bytes!("../../../deploy/hydrodactyl/start.sh");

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
    let root = Path::new(".sculk");
    let store = if args == ["install"] {
        Store::initialize(root)?
    } else {
        Store::open(root)?
    };
    let lock = store.lock()?;
    match args {
        ["install"] => {
            let policy = Policy::from_env();
            let commit = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(install_published(&store, &policy, GitHub::new))?;
            println!(
                "Installed verified Sculk {commit} for {}.",
                host_arch()?.name()
            );
            Ok(ExitCode::SUCCESS)
        }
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
        _ => Err("use panel-release install, launch, rollback or resume".into()),
    }
}

async fn install_published(
    store: &Store<'_>,
    policy: &Policy,
    connect: impl FnOnce() -> Result<GitHub>,
) -> Result<String> {
    if !policy.official || policy.channel != "main" {
        return Err("installation requires the official Sculk main distribution channel".into());
    }
    let pin = if policy.pin.is_empty() {
        None
    } else if hex(&policy.pin, 40) {
        Some(policy.pin.as_str())
    } else {
        return Err("SCULK_COMMIT must be a full lowercase Git commit SHA".into());
    };
    let _stage = store.lock_named("stage.lock")?;
    let current = store.installed()?;
    let arch = host_arch()?;
    let github = connect()?;
    let candidate = tokio::time::timeout(NETWORK_BUDGET, async {
        let candidate = github
            .candidate(None, pin, arch)
            .await?
            .ok_or("no verified installation candidate")?;
        github.install(store, None, arch, &candidate).await?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(candidate)
    })
    .await
    .map_err(|_| "release installation download timed out")??;
    store.install_launcher(&candidate.commit)?;
    store.activate(current.as_deref(), &candidate.commit)?;
    Ok(candidate.commit)
}

pub(super) async fn console_update(apply: bool) -> Result<()> {
    // Filesystem hashing and executable probes are isolated from the bot's
    // heartbeat scheduler, including when the panel uses a one-thread runtime.
    tokio::task::spawn_blocking(move || {
        if rustix::process::geteuid().is_root() {
            return Err("run update commands as the non-root panel user".into());
        }
        let store = Store::open(Path::new(".sculk"))?;
        let policy = Policy::from_env();
        if !policy.official || policy.channel != "main" || !policy.pin.is_empty() {
            return Err("updates require the official main channel without a commit pin".into());
        }
        if apply && store.held()? {
            return Err("resume updates while stopped before staging another release".into());
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            tokio::time::timeout(NETWORK_BUDGET, stage_update(&store, &GitHub::new()?, apply))
                .await
                .map_err(|_| "update check timed out")?
        })
    })
    .await?
}

async fn stage_update(store: &Store<'_>, github: &GitHub, apply: bool) -> Result<()> {
    let _stage = apply.then(|| store.lock_named("stage.lock")).transpose()?;
    let current = store.current()?;
    let arch = host_arch()?;
    let Some(candidate) = github.candidate(Some(&current), None, arch).await? else {
        println!("Sculk is current at {current}.");
        return Ok(());
    };
    if apply {
        github
            .install(store, Some(&current), arch, &candidate)
            .await?;
        let commit = candidate.commit.clone();
        store.save_stage(&Staged {
            from: current,
            commit: candidate.commit,
            artifact: candidate.artifact,
        })?;
        println!("Verified {commit} staged for the next restart.");
    } else {
        println!(
            "Verified update available: {} (installed {current}).",
            candidate.commit
        );
    }
    Ok(())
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
            return store.activate(Some(current), &policy.pin);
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
    } else if policy.official && policy.channel == "main" {
        // A single bounded attempt. No retry or runtime restart is triggered here.
        let update = async {
            if store.held()? {
                return Ok(());
            }
            if store.activate_staged(current)? {
                return Ok(());
            }
            if policy.auto {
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
    fn initialize(root: &'a Path) -> Result<Self> {
        for dir in [root.to_path_buf(), root.join("releases")] {
            match fs::DirBuilder::new().mode(0o750).create(&dir) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            if !fs::symlink_metadata(dir)?.is_dir() {
                return Err("unsafe panel release directories".into());
            }
        }
        Self::open(root)
    }

    fn open(root: &'a Path) -> Result<Self> {
        if !fs::symlink_metadata(root)?.is_dir()
            || !fs::symlink_metadata(root.join("releases"))?.is_dir()
        {
            return Err("unsafe panel release directories".into());
        }
        Ok(Self { root })
    }

    fn lock(&self) -> Result<File> {
        self.lock_named("startup.lock")
    }

    fn lock_named(&self, name: &str) -> Result<File> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(self.root.join(name))?;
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
        let commit = self.read_link(name)?;
        self.release(&commit)?;
        Ok(commit)
    }

    fn read_link(&self, name: &str) -> Result<String> {
        let link = fs::read_link(self.root.join(name))?;
        let commit = link
            .to_str()
            .and_then(|link| link.strip_prefix("releases/"))
            .filter(|commit| hex(commit, 40))
            .ok_or("invalid release link")?;
        Ok(commit.into())
    }

    fn installed(&self) -> Result<Option<String>> {
        let current = self.read_link("current").and_then(|commit| {
            self.release(&commit)?;
            Ok(commit)
        });
        match current {
            Ok(commit) => Ok(Some(commit)),
            Err(error) if missing_file(error.as_ref()) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn release(&self, commit: &str) -> Result<PathBuf> {
        if !hex(commit, 40) {
            return Err("invalid release commit".into());
        }
        let path = self.root.join("releases").join(commit);
        check_release(&path)?;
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

    fn install_launcher(&self, commit: &str) -> Result<()> {
        let stage = tempfile::tempdir_in(self.root)?;
        let launcher = stage.path().join("launcher");
        fs::hard_link(self.release(commit)?.join("sculk"), &launcher)?;
        fs::rename(launcher, self.root.join("launcher"))?;
        File::open(self.root)?.sync_all()?;
        Ok(())
    }

    fn activate(&self, current: Option<&str>, commit: &str) -> Result<()> {
        self.release(commit)?;
        if current != Some(commit) {
            let stage = tempfile::tempdir_in(self.root)?;
            symlink(
                Path::new("releases").join(commit),
                stage.path().join("current"),
            )?;
            if let Some(current) = current {
                symlink(
                    Path::new("releases").join(current),
                    stage.path().join("previous"),
                )?;
                fs::rename(stage.path().join("previous"), self.root.join("previous"))?;
                File::open(self.root)?.sync_all()?;
            }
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

    fn save_stage(&self, stage: &Staged) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(self.root)?;
        serde_json::to_writer(file.as_file_mut(), stage)?;
        file.as_file().sync_all()?;
        file.persist(self.root.join("staged.json"))?;
        File::open(self.root)?.sync_all()?;
        Ok(())
    }

    fn activate_staged(&self, current: &str) -> Result<bool> {
        if !self.root.join("staged.json").try_exists()? {
            return Ok(false);
        }
        let _stage = self.lock_named("stage.lock")?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(self.root.join("staged.json"))?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > 4096 {
            return Err("invalid staged release metadata".into());
        }
        let staged: Staged = serde_json::from_reader(file.take(4096))?;
        if staged.from != current {
            self.clear_stage()?;
            return Ok(false);
        }
        if !(64..=BINARY_LIMIT).contains(&staged.artifact.bytes)
            || !hex(&staged.artifact.sha256, 64)
        {
            return Err("invalid staged artifact limits".into());
        }
        let binary = self.release(&staged.commit)?.join("sculk");
        staged.artifact.verify(&binary)?;
        host_arch()?.probe(&binary, &staged.commit)?;
        self.activate(Some(current), &staged.commit)?;
        self.clear_stage()?;
        Ok(true)
    }

    fn clear_stage(&self) -> Result<()> {
        match fs::remove_file(self.root.join("staged.json")) {
            Ok(()) => File::open(self.root)?.sync_all()?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    fn rollback(&self) -> Result<String> {
        let _stage = self.lock_named("stage.lock")?;
        let current = self.current()?;
        let previous = self.link("previous")?;
        if previous == current {
            return Err("no distinct previous release is installed".into());
        }
        self.hold(true)?;
        self.clear_stage()?;
        self.activate(Some(&current), &previous)?;
        Ok(previous)
    }
}

fn missing_file(error: &(dyn std::error::Error + 'static)) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound)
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

struct Candidate {
    name: String,
    commit: String,
    artifact: Artifact,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Staged {
    from: String,
    commit: String,
    artifact: Artifact,
}

#[derive(Deserialize, Serialize)]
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
        let _stage = store.lock_named("stage.lock")?;
        if let Some(candidate) = self.candidate(Some(current), pin, arch).await? {
            self.install(store, Some(current), arch, &candidate).await?;
            store.activate(Some(current), &candidate.commit)?;
        }
        Ok(())
    }

    async fn candidate(
        &self,
        current: Option<&str>,
        pin: Option<&str>,
        arch: Arch,
    ) -> Result<Option<Candidate>> {
        let pin_filter = pin.map_or_else(String::new, |pin| format!("&head_sha={pin}"));
        let runs: Runs = self
            .metadata(&format!(
                "/actions/workflows/distribution.yml/runs?branch=main&event=push&status=success&per_page=1{pin_filter}"
            ))
            .await?;
        let run = runs
            .workflow_runs
            .into_iter()
            .next()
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
        if current == Some(&run.head_sha) {
            return Ok(None);
        }
        if let Some(current) = current.filter(|_| pin.is_none()) {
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

        Ok(Some(Candidate {
            name,
            commit: run.head_sha,
            artifact,
        }))
    }

    async fn install(
        &self,
        store: &Store<'_>,
        current: Option<&str>,
        arch: Arch,
        candidate: &Candidate,
    ) -> Result<()> {
        let Candidate {
            name,
            commit,
            artifact,
        } = candidate;
        let releases = store.root.join("releases");
        let target = releases.join(commit);
        let replaced = match target.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {
                let verified = verify_release(&target, artifact, arch, commit);
                if verified.is_ok() || current.is_some() {
                    return verified;
                }
                // An older Egg can have built this exact revision locally.
                // Keep that directory intact until the published copy is ready.
                Some(releases.join(format!(".legacy-{commit}")))
            }
            Ok(_) => return Err("unsafe release directory".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if let Some(replaced) = &replaced {
            match replaced.symlink_metadata() {
                Ok(_) => {
                    verify_release(replaced, artifact, arch, commit)?;
                    return swap_release(&releases, replaced, &target);
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        // The shared stage lock excludes another download. Bound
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
        let bootstrap = (current.is_none()
            && option_env!("SCULK_DISTRIBUTION_COMMIT") == Some(commit))
        .then(|| env::current_exe().ok())
        .flatten()
        .filter(|path| artifact.verify(path).is_ok());
        if let Some(bootstrap) = bootstrap {
            fs::copy(bootstrap, &binary)?;
        } else {
            self.download(name, arch, artifact, &binary).await?;
        }
        artifact.verify(&binary)?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700))?;
        arch.probe(&binary, commit)?;
        let launcher = stage.path().join("start");
        if let Some(current) = current {
            fs::copy(store.release(current)?.join("start"), &launcher)?;
        } else {
            let mut start = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&launcher)?;
            start.write_all(PANEL_START)?;
        }
        File::open(&binary)?.sync_all()?;
        File::open(&launcher)?.sync_all()?;
        File::open(stage.path())?.sync_all()?;
        fs::rename(stage.path(), replaced.as_ref().unwrap_or(&target))?;
        File::open(&pending)?.sync_all()?;
        File::open(&releases)?.sync_all()?;
        if let Some(replaced) = &replaced {
            swap_release(&releases, replaced, &target)?;
        }
        Ok(())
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

fn check_release(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err("unsafe release directory".into());
    }
    for name in ["sculk", "start"] {
        let metadata = fs::symlink_metadata(path.join(name))?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return Err("release is incomplete or unsafe".into());
        }
    }
    Ok(())
}

fn verify_release(path: &Path, artifact: &Artifact, arch: Arch, commit: &str) -> Result<()> {
    check_release(path)?;
    let binary = path.join("sculk");
    artifact.verify(&binary)?;
    arch.probe(&binary, commit)
}

fn swap_release(releases: &Path, staged: &Path, target: &Path) -> Result<()> {
    // Both names share a parent. A legacy installation can contain
    // root-owned directories, even when the volume belongs to the bot UID.
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        staged,
        rustix::fs::CWD,
        target,
        rustix::fs::RenameFlags::EXCHANGE,
    )?;
    File::open(releases)?.sync_all()?;
    Ok(())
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
