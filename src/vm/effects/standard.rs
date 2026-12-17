//! Standard hosted libraries. Each claims its operation names (`EffectLibrary::operations`);
//! `Libraries::default` registers them, and callers may `register` more or start from `none`.

#[path = "standard/fetch.rs"]
mod fetch;
#[path = "standard/directory.rs"]
mod directory;
#[cfg(feature = "sqlite")]
#[path = "standard/sqlite.rs"]
mod sqlite;

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use yaml_rust2::Yaml;
use super::failure::{fault, io_fault, read_text, text, Reply, LIMIT, oversized};
#[cfg(not(feature = "sqlite"))]
use super::failure::unavailable;
use super::command::{self, command_input, CommandPolicy};
use super::{host, ssh};
use fetch::origin;
use super::host::{authorized, denied, object, require, EffectHost, EffectLibrary, Libraries};

impl Default for Libraries {
    fn default() -> Self { Self::from(all()) }
}

fn all() -> Vec<EffectLibrary> {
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

pub(super) fn next_random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 1
}
