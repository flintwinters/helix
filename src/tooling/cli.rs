use std::process::ExitCode;

use crate::tooling::{analysis, inspection, interactive};

pub fn dispatch(args: &[String]) -> Option<ExitCode> {
    if args.first().is_some_and(|x| x == "search") { return Some(super::search::command(&args[1..])); }
    if args
        .get(1)
        .is_some_and(|arg| matches!(arg.as_str(), "--help" | "-h"))
    {
        return None;
    }
    if args.first().is_some_and(|x| x == "exec") && args.iter().skip(1).take_while(|x| x.as_str() != "--").any(|x| matches!(x.as_str(), "--stream" | "--input" | "--file")) {
        return Some(super::stream::command(&args[1..]));
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    Some(match words.as_slice() {
        ["check", "--evaluate", _] | ["check", _, "--evaluate"] => return None,
        ["check", "--strict", "--function", name, path] | ["check", "--strict", path, "--function", name] => source(path, Source::Strict(Some(name))),
        ["check", "--strict", path] | ["check", path, "--strict"] => source(path, Source::Strict(None)),
        ["check", "--complete", path] | ["check", path, "--complete"] => source(path, Source::Check { complete: true }),
        ["check", path] => source(path, Source::Check { complete: false }),
        ["fmt", path] => source(path, Source::Format),
        ["schema"] => {
            print!("{}", analysis::schema());
            ExitCode::SUCCESS
        }
        ["lsp"] => match analysis::lsp() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("LSP transport failed: {error}");
                ExitCode::from(2)
            }
        },
        ["repl"] => interactive::repl(),
        ["target-release", path] => super::saved::snapshots::target_release(path),
        ["checkpoint", path] => super::saved::snapshots::checkpoint(path),
        ["reconcile", path, outcome] => super::saved::snapshots::reconcile(path, outcome),
        ["system-snapshot", path] => super::saved::peers::command(path, false, Some(0)),
        ["system-restore", path] => super::saved::peers::command(path, true, None),
        [mode @ ("system-snapshot" | "system-restore"), path, "--steps", count] => match count.parse() {
            Ok(count) => super::saved::peers::command(path, *mode == "system-restore", Some(count)),
            Err(_) => usage("--steps requires a nonnegative integer"),
        },
        ["snapshot", path, options @ ..] => match options {
            [] => super::saved::snapshots::command(path, false, Some(0), None),
            ["--effects", effects] => super::saved::snapshots::command(path, false, Some(0), Some(effects)),
            ["--steps", count, rest @ ..] => match (count.parse(), rest) {
                (Ok(count), []) => super::saved::snapshots::command(path, false, Some(count), None),
                (Ok(count), ["--effects", effects]) => super::saved::snapshots::command(path, false, Some(count), Some(effects)),
                (Err(_), _) => usage("--steps requires a nonnegative integer"),
                _ => usage("snapshot FILE [--steps N] [--effects OPS]"),
            },
            _ => usage("snapshot FILE [--steps N] [--effects OPS]"),
        },
        ["restore", path] => super::saved::snapshots::command(path, true, None, None),
        ["restore", path, "--steps", count] => match count.parse() {
            Ok(count) => super::saved::snapshots::command(path, true, Some(count), None),
            Err(_) => usage("--steps requires a nonnegative integer"),
        },
        ["dependencies", path] => super::saved::dependencies::command(path),
        ["inspect", path] => inspection::inspect(path),
        ["step", path] => inspection::step(path, 1),
        ["step", path, "--steps", count] => match count.parse() {
            Ok(count) => inspection::step(path, count),
            Err(_) => usage("--steps requires a nonnegative integer"),
        },
        ["profile", path, options @ ..] => super::profile::run(path, options),
        ["trace", path] => inspection::trace(path, None),
        ["trace", path, "--limit", count] => match count.parse() {
            Ok(count) => inspection::trace(path, Some(count)),
            Err(_) => usage("--limit requires a nonnegative integer"),
        },
        ["watch", path, rest @ ..] => watch(path, rest),
        _ => return None,
    })
}

fn usage(message: &str) -> ExitCode {
    eprintln!("{message}; see helix --help");
    ExitCode::from(2)
}

/// What a source command does with the file it reads.
enum Source<'a> {
    Format,
    /// Plain static check; `complete` also fails on any `unchecked` or `exhausted` obligation.
    Check { complete: bool },
    /// The strict scalar fragment, optionally for one selected function.
    Strict(Option<&'a str>),
}

fn source(path: &str, mode: Source) -> ExitCode {
    let input = if path == "-" {
        std::io::read_to_string(std::io::stdin())
    } else {
        std::fs::read_to_string(path)
    };
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            eprintln!("cannot read {path}: {error}");
            return ExitCode::from(2);
        }
    };
    if let Source::Format = mode {
        match analysis::format(&input) {
            Ok(output) => {
                print!("{output}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprint!("{error}");
                ExitCode::FAILURE
            }
        }
    } else {
        let (output, valid) = match mode {
            Source::Strict(selected) => analysis::strict(&input, selected),
            Source::Check { complete } => analysis::check(&input, (path != "-").then(|| std::path::Path::new(path)), complete),
            Source::Format => unreachable!(),
        };
        print!("{output}");
        if valid {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

fn watch(path: &str, options: &[&str]) -> ExitCode {
    let mut interval = 250;
    let mut iterations = None;
    let mut seen = std::collections::HashSet::new();
    for pair in options.chunks(2) {
        let [flag, value] = pair else {
            return usage("watch options require values");
        };
        if !seen.insert(*flag) {
            return usage("duplicate watch option");
        }
        match *flag {
            "--interval-ms" => match value.parse::<u64>() {
                Ok(value) if value > 0 => interval = value,
                _ => return usage("--interval-ms requires a positive integer"),
            },
            "--iterations" => match value.parse::<usize>() {
                Ok(value) if value > 0 => iterations = Some(value),
                _ => return usage("--iterations requires a positive integer"),
            },
            _ => return usage("unknown watch option"),
        }
    }
    interactive::watch(path, interval, iterations)
}
