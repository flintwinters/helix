//! Caller-owned host capabilities. Source and saved state cannot grant authority.
use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};
#[path = "effects/failure.rs"]
mod failure;
#[cfg(feature = "http")]
#[path = "effects/http.rs"]
pub(crate) mod http;
use failure::{Failure, Reply, fault, io_fault};
#[path = "effects/host.rs"]
mod host;
use host::{require, denied, object, authorized};
#[cfg(feature = "sqlite")]
#[path = "effects/sqlite.rs"]
mod sqlite;
#[path = "effects/fetch.rs"]
mod fetch;
#[path = "effects/directory.rs"]
mod directory;
#[path = "effects/command.rs"]
mod command;
#[path = "effects/ssh.rs"]
mod ssh;
#[path = "effects/locks.rs"]
pub mod locks;
#[path = "effects/secrets.rs"]
mod secrets;
#[path = "effects/durable.rs"]
pub mod durable;
pub use host::{EffectHost, EffectLibrary, Libraries, ServerPolicy, ServerProgress};
pub use ssh::SshTarget;
pub use command::{CommandPolicy, CommandProgress, ProgressCallback};
use yaml_rust2::Yaml;
use crate::model::{Status, Vm};

/// Byte ceiling on effect text in either direction: file, stdin/stdout and command stdin/output text,
/// HTTP request and response bodies, SQLite results and secret sources. Every such text reaches the
/// program inside one effect record, which must fit one runtime value, so larger text could only be
/// fetched and then discarded; the record's own overhead can still exceed the budget (`limit`).
const LIMIT: usize = crate::model::MAX_VALUE_SIZE;
fn oversized(what: &str) -> Failure {
    fault("resource", &format!("{what} exceeds the {LIMIT}-byte effect limit (the runtime value budget)"))
}

impl EffectHost {
    /// Stop persistent SSH connections this host may have started; call once when the session ends.
    pub fn close_ssh_connections(&self) {
        if let Some(dir) = &self.ssh_control_dir { ssh::close_all(&self.ssh_targets, dir); }
    }
    pub fn run(&mut self, vm: &mut Vm) {
        loop {
            vm.run();
            if !self.resolve_pending(vm) { break; }
        }
    }
    /// Shared dispatch boundary for ephemeral and journaled controllers.
    fn resolve_pending(&mut self, vm: &mut Vm) -> bool {
        if vm.status() != Status::Signaled || vm.is_interrupted() { return false; }
        // Promise enforcement must happen before dispatch: an external action
        // cannot be rolled back when its reply exceeds a serialization budget.
        if vm.pending_effect().is_some_and(|request| !vm.can_dispatch_effect(&request.operation)) {
            *vm = vm.resolve_effect(Err(("promise".into(),
                "host dispatch is unavailable for promised machines".into())));
            return false;
        }
        let Some(request) = vm.pending_effect() else { return false; };
        if self.cancelled() {
            *vm = vm.signal(object([("kind", Yaml::String("cancelled".into()))]));
            return false;
        }
        let reply = if request.operation == "http_serve" {
            #[cfg(feature = "http")]
            { http::serve(self, vm) }
            #[cfg(not(feature = "http"))]
            { Err(unavailable("http", "http_serve")) }
        } else {
            self.handle_secret(request.id, &request.operation, &request.payload)
        };
        *vm = vm.resolve_effect(reply);
        true
    }

    /// Serve one operation through the registered host libraries; an unclaimed operation is a fault.
    fn handle_plain(&mut self, effect_id: u64, operation: &str, payload: &Yaml) -> Reply {
        let Some(handle) = self.libraries.serving(operation) else {
            return Err(fault("effect", &format!("unknown effect operation `{operation}`")));
        };
        handle(self, effect_id, operation, payload)
    }
}

/// Standard hosted libraries. Each claims its operation names (`EffectLibrary::operations`);
/// `Libraries::standard` registers them, and callers may `register` more or start from `none`.
mod standard {
    use super::*;
    pub(super) fn all() -> Vec<EffectLibrary> {
        let mut libraries = vec![
            EffectLibrary::new("fs", &["file_read", "file_write", "dir_list"], fs),
            EffectLibrary::new("env", &["args", "exit", "env"], env),
            EffectLibrary::new("io", &["stdin", "stdout"], io),
            EffectLibrary::new("process", &["command"], process),
            EffectLibrary::new("ssh", &["ssh_command", "ssh_file_read", "ssh_file_write"], ssh_library),
            EffectLibrary::new("http_client", &["http"], http_client),
            EffectLibrary::new("time", &["time"], time),
            EffectLibrary::new("random", &["random"], random),
        ];
        libraries.push(EffectLibrary::new("sqlite", &["sqlite"], sqlite_library));
        libraries
    }

    fn fs(host: &mut EffectHost, _: u64, operation: &str, payload: &Yaml) -> Reply {
        match operation {
            "file_read" => {
                let path = authorized(text(payload)?, &host.read_roots, false)?;
                read_text(std::fs::File::open(path).map_err(io_fault)?).map(Yaml::String)
            }
            "dir_list" => {
                let (path, recursive) = directory::parse(payload)?;
                directory::list(&authorized(path, &host.read_roots, false)?, recursive)
            }
            _ => {
                let path = authorized(text(&payload["path"])?, &host.write_roots, true)?;
                let content = text(&payload["text"])?;
                if content.len() > LIMIT { return Err(oversized("file_write text")); }
                let permissions = std::fs::metadata(&path).ok().map(|metadata| metadata.permissions());
                host::replace(&path, content.as_bytes(), 0o666, permissions).map_err(io_fault)?;
                Ok(Yaml::Null)
            }
        }
    }

    fn env(host: &mut EffectHost, _: u64, operation: &str, payload: &Yaml) -> Reply {
        match operation {
            "args" => Ok(Yaml::Array(host.args.iter().cloned().map(Yaml::String).collect())),
            "exit" => {
                let code = payload.as_i64().filter(|n| (0..=255).contains(n))
                    .ok_or_else(|| fault("type", "exit requires an integer from 0 to 255"))?;
                host.exit_code = code as u8;
                Ok(Yaml::Null)
            }
            _ => {
                let name = text(payload)?;
                require(host.env_names.contains(name), &format!("environment variable `{name}`"), &format!("`--allow-env {name}`"))?;
                match std::env::var(name) {
                    Ok(value) => Ok(Yaml::String(value)),
                    Err(std::env::VarError::NotPresent) => Ok(Yaml::Null),
                    Err(error) => Err(io_fault(error)),
                }
            }
        }
    }

    fn io(host: &mut EffectHost, _: u64, operation: &str, payload: &Yaml) -> Reply {
        if operation == "stdin" {
            require(host.allow_stdin, "stdin", "`--allow-stdin`")?;
            return read_text(std::io::stdin()).map(Yaml::String);
        }
        require(host.allow_stdout, "stdout", "`--allow-stdout`")?;
        let value = text(payload)?;
        if value.len() > LIMIT { return Err(oversized("stdout text")); }
        let mut output = std::io::stdout().lock();
        output.write_all(value.as_bytes()).map_err(io_fault)?;
        output.flush().map_err(io_fault)?;
        Ok(Yaml::Null)
    }

    fn process(host: &mut EffectHost, effect_id: u64, _: &str, payload: &Yaml) -> Reply {
        let program = text(&payload["program"])?;
        require(host.commands.contains(program), &format!("command executable `{program}`"), &format!("`--allow-command {program}`"))?;
        let args = payload["args"].as_vec().ok_or_else(|| fault("type", "command args must be a list of strings"))?;
        let args = args.iter().map(text).collect::<Result<Vec<_>, _>>()?;
        let (code, stdout, stderr) = command::capture(program, &args, host.control(effect_id, command_input(&payload["stdin"])?))?;
        Ok(object([("code", Yaml::Integer(code)), ("stdout", Yaml::String(stdout)), ("stderr", Yaml::String(stderr))]))
    }

    fn ssh_library(host: &mut EffectHost, effect_id: u64, operation: &str, payload: &Yaml) -> Reply {
        let alias = text(&payload["host"])?;
        let target = host.ssh_targets.get(alias).ok_or_else(|| denied(&format!("SSH target `{alias}`"), &format!("`--allow-ssh {alias},host=H,known_hosts=FILE`")))?;
        ssh::run(operation, target, ssh::Mux { dir: host.ssh_control_dir.as_deref() }, payload, command::Control {
            // Spelled out: `target` and the mux directory still borrow other fields of `host`.
            policy: &host.command_policy, cancellation: &host.cancellation,
            cancellation_signal: host.cancellation_signal, progress: &mut host.command_progress, effect_id,
            cwd: None, stdin: None,
        })
    }

    fn http_client(host: &mut EffectHost, effect_id: u64, _: &str, payload: &Yaml) -> Reply {
        let request = fetch::parse(payload)?;
        let origin = origin(request.url)?;
        require(host.http_origins.contains(origin), &format!("HTTP origin `{origin}`"), &format!("`--allow-http {origin}`"))?;
        // No redirects, proxies, curl config files, cookies or URL globbing. Grant is exact origin.
        // Method, headers and body travel as a config on stdin, never argv.
        // The body plus the appended status line ("\n" and three digits) fits the LIMIT output ceiling.
        const STATUS_SUFFIX: &str = "\n%{http_code}";
        let max_filesize = (LIMIT - "\n000".len()).to_string();
        let mut args = vec!["-q", "--silent", "--show-error", "--globoff", "--noproxy", "*", "--proto", "=http,https", "--max-time", "8", "--max-filesize", &max_filesize, "--write-out", STATUS_SUFFIX];
        if !request.config.is_empty() { args.extend(["--config", "-"]); }
        args.extend(["--url", request.url]);
        // Outbound HTTP has its own fixed ceilings and reports no command progress.
        let policy = CommandPolicy::default();
        let (code, mut output, error) = command::capture("curl", &args, command::Control { policy: &policy, progress: &mut None,
            ..host.control(effect_id, (!request.config.is_empty()).then_some(request.config.as_bytes())) })?;
        // curl exit 63: the response exceeded --max-filesize.
        if code == 63 { return Err(oversized("http response body")); }
        if code != 0 { return Err(fault("http", &error)); }
        let (body, status) = output.rsplit_once('\n').ok_or_else(|| fault("http", "missing HTTP status"))?;
        let status = status.parse::<i64>().map_err(io_fault)?;
        output.truncate(body.len());
        Ok(object([("status", Yaml::Integer(status)), ("body", Yaml::String(output))]))
    }

    fn time(host: &mut EffectHost, _: u64, _: &str, _: &Yaml) -> Reply {
        require(host.allow_time, "time", "`--allow-time`")?;
        let now = match host.fixed_time { Some(now) => now, None => SystemTime::now().duration_since(UNIX_EPOCH).map_err(io_fault)?.as_millis().try_into().map_err(io_fault)? };
        Ok(Yaml::Integer(now))
    }

    fn random(host: &mut EffectHost, _: u64, _: &str, _: &Yaml) -> Reply {
        require(host.allow_random, "random", "`--allow-random`")?;
        let value = if let Some(seed) = host.random_seed.as_mut() {
            next_random(seed)
        } else {
            u64::from_le_bytes(host::urandom()?) >> 1
        };
        Ok(Yaml::Integer(value as i64))
    }

    #[cfg(feature = "sqlite")]
    fn sqlite_library(host: &mut EffectHost, _: u64, _: &str, payload: &Yaml) -> Reply {
        let write = match &payload["write"] {
            Yaml::BadValue | Yaml::Null => false,
            Yaml::Boolean(flag) => *flag,
            _ => return Err(fault("type", "sqlite write must be a boolean")),
        };
        let request = sqlite::Request::parse(payload)?;
        // Database files follow the file grants: reading needs a read root, any write needs a write root.
        let path = text(&payload["path"])?;
        let path = if write { authorized(path, &host.write_roots, true)? } else { authorized(path, &host.read_roots, false)? };
        sqlite::run(&path, write, &request)
    }
    #[cfg(not(feature = "sqlite"))]
    fn sqlite_library(_: &mut EffectHost, _: u64, _: &str, _: &Yaml) -> Reply { Err(unavailable("sqlite", "sqlite")) }
}

/// An operation whose optional host library was not compiled in; the fix is a build choice, never source.
#[cfg(any(not(feature = "http"), not(feature = "sqlite")))]
fn unavailable(feature: &str, operation: &str) -> Failure {
    fault("effect", &format!("effect `{operation}` needs the `{feature}` library, which this build omits; rebuild with `--features {feature}`"))
}
fn text(value: &Yaml) -> Result<&str, Failure> { value.as_str().ok_or_else(|| fault("type", "effect payload must be a string")) }
fn read_text(reader: impl Read) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    reader.take((LIMIT + 1) as u64).read_to_end(&mut bytes).map_err(io_fault)?;
    if bytes.len() > LIMIT { return Err(oversized("effect input")); }
    String::from_utf8(bytes).map_err(io_fault)
}
fn origin(url: &str) -> Result<&str, Failure> {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")).ok_or_else(|| fault("type", "HTTP URL must use http or https"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['@', '\\']) || url.chars().any(char::is_whitespace) { return Err(fault("type", "invalid HTTP authority")); }
    Ok(&url[..url.len() - rest.len() + authority.len()])
}

fn next_random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 1
}

/// Local and SSH commands share the same bounded optional UTF-8 stdin contract.
fn command_input(value: &Yaml) -> Result<Option<&[u8]>, Failure> {
    match value {
        Yaml::BadValue | Yaml::Null => Ok(None),
        Yaml::String(text) if text.len() <= LIMIT => Ok(Some(text.as_bytes())),
        Yaml::String(_) => Err(oversized("command stdin")),
        _ => Err(fault("type", "command stdin must be a string or granted secret handle")),
    }
}
