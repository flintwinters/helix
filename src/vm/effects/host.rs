//! Caller-owned grants, ceilings and shared file authorization, separate from dispatch.
use std::{collections::{BTreeMap,BTreeSet}, path::{Path,PathBuf}, sync::{Arc,atomic::AtomicBool}};
use yaml_rust2::Yaml;
use super::{command::{self,CommandPolicy,ProgressCallback}, ssh::SshTarget, failure::{Reply,Failure,fault,io_fault}};

#[derive(Clone, Debug)]
pub struct ServerPolicy {
    pub connections: usize,
    pub handlers: usize,
    pub actors: usize,
    pub mailbox: usize,
    pub headers: usize,
    pub body: usize,
    pub static_file: usize,
    pub deadline_ms: u64,
}
impl Default for ServerPolicy {
    fn default() -> Self {
        Self { connections: 32, handlers: 8, actors: 8, mailbox: 64, headers: 16 * 1024,
            body: 256 * 1024, static_file: 1024 * 1024, deadline_ms: 10_000 }
    }
}
impl ServerPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.connections == 0 || self.connections > 4096 || self.handlers == 0 || self.handlers > 256
            || self.actors > 256 || self.mailbox == 0 || self.mailbox > 4096 || self.headers < 8192
            || self.headers > 1024 * 1024 || self.body == 0 || self.body > 1024 * 1024
            || self.static_file == 0 || self.static_file > 16 * 1024 * 1024
            || self.deadline_ms == 0 || self.deadline_ms > 86_400_000 {
            Err("invalid HTTP server policy bounds".into())
        } else { Ok(()) }
    }
}
pub type ServerProgress = Box<dyn FnMut(&serde_json::Value) -> Reply + Send>;

/// One host library: the effect operation names it claims and the function serving them.
/// Libraries are the extension point of the effect interface: the evaluator only submits
/// `(operation, payload)` requests, and the caller decides which libraries answer them.
#[derive(Clone)]
pub struct EffectLibrary {
    pub name: &'static str,
    pub operations: &'static [&'static str],
    pub handle: Arc<dyn Fn(&mut EffectHost, u64, &str, &Yaml) -> Reply + Send + Sync>,
}
impl EffectLibrary {
    pub fn new(name: &'static str, operations: &'static [&'static str],
        handle: impl Fn(&mut EffectHost, u64, &str, &Yaml) -> Reply + Send + Sync + 'static) -> Self {
        Self { name, operations, handle: Arc::new(handle) }
    }
}

/// The registered libraries. `Default` is the standard hosted set; `none` is an empty host
/// that refuses every operation until libraries are registered.
#[derive(Clone)]
pub struct Libraries(Vec<EffectLibrary>);
impl Default for Libraries {
    fn default() -> Self { Self(super::standard::all()) }
}
impl Libraries {
    pub fn none() -> Self { Self(Vec::new()) }
    /// Add a library; a later registration of the same operation shadows an earlier one.
    pub fn register(&mut self, library: EffectLibrary) { self.0.push(library); }
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ { self.0.iter().map(|library| library.name) }
    pub fn operations(&self) -> impl Iterator<Item = &'static str> + '_ { self.0.iter().flat_map(|library| library.operations.iter().copied()) }
    pub(super) fn serving(&self, operation: &str) -> Option<Arc<dyn Fn(&mut EffectHost, u64, &str, &Yaml) -> Reply + Send + Sync>> {
        self.0.iter().rev().find(|library| library.operations.contains(&operation)).map(|library| library.handle.clone())
    }
}

/// A host is deliberately separate from immutable machine values. Grants never come from source.
#[derive(Default)]
pub struct EffectHost {
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
    pub env_names: BTreeSet<String>,
    pub commands: BTreeSet<String>,
    /// Caller-owned opaque secret references; credential bytes never enter the VM.
    pub secret_files: BTreeMap<String, PathBuf>,
    pub command_policy: CommandPolicy,
    pub cancellation: Arc<AtomicBool>,
    pub cancellation_signal: Option<&'static AtomicBool>,
    pub command_progress: Option<ProgressCallback>,
    pub listen_addresses: BTreeSet<std::net::SocketAddr>,
    pub server_policy: ServerPolicy,
    pub server_progress: Option<ServerProgress>,
    pub http_origins: BTreeSet<String>,
    pub ssh_targets: BTreeMap<String, SshTarget>,
    /// Private directory for connection-reuse sockets; `None` disables reuse.
    pub ssh_control_dir: Option<PathBuf>,
    pub allow_stdin: bool,
    pub allow_stdout: bool,
    pub allow_time: bool,
    pub allow_random: bool,
    pub args: Vec<String>,
    pub fixed_time: Option<i64>,
    pub random_seed: Option<u64>,
    pub exit_code: u8,
    pub libraries: Libraries,
}

impl EffectHost {
    pub(super) fn cancelled(&self) -> bool { command::cancelled(&self.cancellation, self.cancellation_signal) }
    /// A child process under this host's command policy, cancellation and progress reporting.
    pub(super) fn control<'a>(&'a mut self, effect_id: u64, stdin: Option<&'a [u8]>) -> command::Control<'a> {
        command::Control { policy: &self.command_policy, cancellation: &self.cancellation,
            cancellation_signal: self.cancellation_signal, progress: &mut self.command_progress,
            effect_id, cwd: None, stdin }
    }
}

/// Refuses an ungranted capability, naming the caller grant that would admit it.
pub(super) fn require(granted: bool, name: &str, grant: &str) -> Result<(), Failure> {
    if granted { Ok(()) } else { Err(denied(name, grant)) }
}
pub(super) fn denied(name: &str, grant: &str) -> Failure {
    fault("capability", &format!("{name} capability not granted; the caller grants it with {grant}"))
}
/// Operating-system randomness for effects that are not seeded.
pub(super) fn urandom<const N: usize>() -> Result<[u8; N], Failure> {
    use std::io::Read;
    let mut bytes = [0; N];
    std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)).map_err(io_fault)?;
    Ok(bytes)
}
pub(super) fn object<const N: usize>(fields: [(&str, Yaml); N]) -> Yaml {
    Yaml::Hash(fields.into_iter().map(|(key, value)| (Yaml::String(key.into()), value)).collect())
}
/// Replace `path` with `bytes` through a hidden sibling that is synced and renamed into place, so a
/// reader sees the old or the new content, never a partial file, and a failure leaves the old file.
/// `permissions` carry over an existing file's mode; a new file gets `create_mode` less the umask.
/// The rename replaces a symlink at `path` instead of writing through it and detaches hard links.
pub(super) fn replace(path: &Path, bytes: &[u8], create_mode: u32, permissions: Option<std::fs::Permissions>) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing filename"))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temporary = parent.join(format!(".{}.{}.{stamp}.tmp", name.to_string_lossy(), std::process::id()));
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, create_mode);
        let mut file = options.open(&temporary)?;
        if let Some(permissions) = permissions { file.set_permissions(permissions)?; }
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)?;
        std::fs::File::open(parent)?.sync_all()
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temporary); }
    result
}
pub(super) fn authorized(path: &str, roots: &[PathBuf], write: bool) -> Result<PathBuf, Failure> {
    let path = Path::new(path);
    let resolved = if write && matches!(std::fs::symlink_metadata(path), Err(ref error) if error.kind() == std::io::ErrorKind::NotFound) {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        parent.canonicalize().map_err(io_fault)?.join(path.file_name().ok_or_else(|| fault("io", "missing filename"))?)
    } else { path.canonicalize().map_err(io_fault)? };
    let flag = if write { "--allow-write" } else { "--allow-read" };
    require(roots.iter().any(|root| root.canonicalize().is_ok_and(|root| resolved.starts_with(root))),
        &format!("file path `{}`", resolved.display()), &format!("`{flag} ROOT` for a directory containing it"))?;
    Ok(resolved)
}
