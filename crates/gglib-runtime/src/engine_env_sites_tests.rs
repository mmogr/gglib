//! Every line that starts a program is listed here with what it starts, which
//! is no engine; an engine is started through
//! [`engine_cmd`](super::engine_cmd).
//!
//! A `Command` is made by `gglib_core::utils::process::cmd` or `async_cmd`
//! (ADR 0030; clippy refuses `Command::new` elsewhere, but in gglib-test-proc,
//! which starts stand-ins), so a program is started where one of the two is
//! called. What a call runs cannot
//! always be read off its line, so a line that is not listed fails until
//! somebody has said what it runs.
//!
//! Scanned are the `src` trees of every crate and of the desktop app. A
//! `*_tests.rs` file is not, and neither is a crate's `tests/`: they start
//! stand-ins by name.
//!
//! # What this does not see
//!
//! - A path computed at run time and handed to a function that is listed. The
//!   helpers for a system tool (`llama/detect/tools.rs`) take a
//!   `&'static str`, so a computed path does not compile there. These take a
//!   path, since what they run is found at run time, and would run an engine
//!   handed to one with the shell's options: `read_version`,
//!   `read_generation`, `run_instead` and `launch` in gglib-cli,
//!   `run_setup_command`, `validate_python_interpreter` and `helper_command`
//!   in gglib-download, the MCP client, whose program a person configures,
//!   `get_specific_gcc_version`, which asks the compiler `$CC` names, and
//!   `engine_vc_runtime.rs`'s `Installer`.
//! - An engine named in the source, such as `command_stdout("llama-server", …)`,
//!   which runs whichever one `PATH` has.
//! - A helper added under `utils/process/`, where the two are made.
//! - What a listed line's variable holds, when the line stays as it is, or
//!   the line after it, where the arguments are.
//! - `cmd` handed on as a function, not called, in a file that also calls it.
//! - A program another crate starts, such as what `open` opens a page with,
//!   and one a program gglib starts goes on to start.
//! - A variable set on an engine's command after `engine_cmd` made it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// The module the two are made in, and the one that builds on them here.
const HOMES: [&str; 2] = [
    "crates/gglib-core/src/utils/process/",
    "crates/gglib-runtime/src/engine_env.rs",
];

/// The lines that start a program that is no engine: the file, the line
/// without its indentation, and what it runs.
const NO_ENGINE: [(&str, &str, &str); 46] = [
    (
        "crates/gglib-cli/src/daemon_client/mod.rs",
        "let mut command = cmd(exe);",
        "gglib itself, as the daemon",
    ),
    (
        "crates/gglib-cli/src/hand_over.rs",
        "gglib_core::utils::process::cmd(bin)",
        "another gglib, handed the command line",
    ),
    (
        "crates/gglib-cli/src/handlers/config/copy_generation.rs",
        r#"let output = run_bounded(cmd(bin).args(["config", "paths"]), wait).ok()?;"#,
        "another gglib's `config paths`",
    ),
    (
        "crates/gglib-cli/src/handlers/config/copy_version.rs",
        r#"let output = run_bounded(cmd(bin).arg("--version"), wait).ok()?;"#,
        "another gglib's `--version`",
    ),
    (
        "crates/gglib-cli/src/handlers/gui.rs",
        r#"let mut open = cmd("open");"#,
        "the desktop app",
    ),
    (
        "crates/gglib-cli/src/handlers/gui.rs",
        "Os::Linux | Os::Windows => cmd(artifact),",
        "the desktop app",
    ),
    (
        "crates/gglib-core/src/paths/test_links.rs",
        r#"let ran = crate::utils::process::cmd("cmd")"#,
        "a test's `mklink`",
    ),
    (
        "crates/gglib-core/src/paths/test_unwritable.rs",
        r#"let ran = crate::utils::process::cmd("icacls")"#,
        "a test's `icacls`",
    ),
    (
        "crates/gglib-download/src/cli_exec/exec/python_bridge.rs",
        "let mut cmd = async_cmd(python);",
        "the downloads' Python",
    ),
    (
        "crates/gglib-download/src/cli_exec/exec/python_env.rs",
        "let mut cmd = async_cmd(&program);",
        "Python, uv or pip, for the downloads' environment",
    ),
    (
        "crates/gglib-download/src/cli_exec/exec/python_env.rs",
        r#"let mut cmd = async_cmd("py");"#,
        "Python, uv or pip, for the downloads' environment",
    ),
    (
        "crates/gglib-download/src/cli_exec/exec/python_env.rs",
        "let mut cmd = async_cmd(program);",
        "Python, uv or pip, for the downloads' environment",
    ),
    (
        "crates/gglib-download/src/cli_exec/exec/python_env.rs",
        "let mut cmd = async_cmd(python);",
        "Python, uv or pip, for the downloads' environment",
    ),
    (
        "crates/gglib-mcp/src/client.rs",
        "let mut command = async_cmd(exe_path);",
        "the MCP server a person configured",
    ),
    (
        "crates/gglib-runtime/src/binary_install/checkout.rs",
        r#"let mut command = cmd("git");"#,
        "git",
    ),
    (
        "crates/gglib-runtime/src/engine_vc_runtime.rs",
        "let ran = run_bounded_silent(cmd(path).args(INSTALLER_SWITCHES), wait);",
        "Microsoft's runtime installer",
    ),
    (
        "crates/gglib-runtime/src/engine_vc_signature.rs",
        r#"cmd(home.join("powershell.exe"))"#,
        "PowerShell",
    ),
    (
        "crates/gglib-runtime/src/engine_vc_state.rs",
        r#"cmd(system.join("reg.exe")).args(["query", RUNTIME_KEY, view]),"#,
        "reg.exe",
    ),
    (
        "crates/gglib-runtime/src/llama/build/mod.rs",
        r#"let mut command = cmd("cmake");"#,
        "a build tool",
    ),
    (
        "crates/gglib-runtime/src/llama/build/mod.rs",
        r#"if run_bounded(cmd("clang").arg("--version"), PROBE_WAIT).is_ok() {"#,
        "a build tool",
    ),
    (
        "crates/gglib-runtime/src/llama/build/mod.rs",
        r#"} else if run_bounded(cmd("gcc-14").arg("--version"), PROBE_WAIT).is_ok() {"#,
        "a build tool",
    ),
    (
        "crates/gglib-runtime/src/llama/build/mod.rs",
        r#"let mut command = cmd("cmake");"#,
        "a build tool",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/cuda.rs",
        r#"let stdout = run_bounded(cmd(gcc_cmd).arg("--version"), PROBE_WAIT)"#,
        "gcc, by its name or as `$CC` names it",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/metal.rs",
        r#"if let Ok(output) = run_bounded(cmd("sw_vers").arg("-productVersion"), PROBE_WAIT)"#,
        "sw_vers",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/tools.rs",
        "run_bounded(cmd(program).args(args), PROBE_WAIT).is_ok_and(|o| o.status.success())",
        "a tool named in the source, by its type",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/tools.rs",
        "stdout_of(run_bounded(cmd(program).args(args), PROBE_WAIT).ok()?)",
        "a tool named in the source, by its type",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/tools.rs",
        r#"first_line(&run_bounded(cmd(program).arg("--version"), PROBE_WAIT).ok()?)"#,
        "a tool named in the source, by its type",
    ),
    (
        "crates/gglib-runtime/src/llama/detect/tools.rs",
        r#"cmd(&tool).output().expect("the stand-in runs")"#,
        "a test's stand-in",
    ),
    (
        "crates/gglib-runtime/src/process/shutdown/child.rs",
        "let child = async_cmd(&program)",
        "a test's stand-in",
    ),
    (
        "crates/gglib-runtime/src/process/shutdown/child.rs",
        r#"let child = async_cmd(&program).spawn().expect("the stand-in starts");"#,
        "a test's stand-in",
    ),
    (
        "crates/gglib-runtime/src/process/shutdown/child.rs",
        r#"let child = async_cmd("python3")"#,
        "a test's stand-in",
    ),
    (
        "crates/gglib-runtime/src/process/shutdown/pid.rs",
        "let mut child = async_cmd(&program)",
        "a test's stand-in",
    ),
    (
        "crates/gglib-runtime/src/sd/install/pipeline.rs",
        r#"let mut configure = cmd("cmake");"#,
        "cmake",
    ),
    (
        "crates/gglib-runtime/src/sd/install/pipeline.rs",
        r#"let mut compile = cmd("cmake");"#,
        "cmake",
    ),
    (
        "crates/gglib-runtime/src/system/deps.rs",
        r#"if let Ok(output) = run_bounded(cmd("llvm-config").arg("--libdir"), PROBE_WAIT)"#,
        "llvm-config or pkg-config",
    ),
    (
        "crates/gglib-runtime/src/system/deps.rs",
        r#"if let Ok(ver_output) = run_bounded(cmd("llvm-config").arg("--version"), PROBE_WAIT)"#,
        "llvm-config or pkg-config",
    ),
    (
        "crates/gglib-runtime/src/system/deps.rs",
        r#"cmd("pkg-config").args(["--modversion", lib_name]),"#,
        "llvm-config or pkg-config",
    ),
    (
        "crates/gglib-runtime/src/system/device_memory.rs",
        r#"let output = run_bounded(&mut cmd("vulkaninfo"), PROBE_WAIT).ok()?;"#,
        "vulkaninfo",
    ),
    (
        "crates/gglib-runtime/src/system/glibc.rs",
        r#"let said = run_bounded(cmd("getconf").arg("GNU_LIBC_VERSION"), PROBE_WAIT).ok()?;"#,
        "getconf",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"if run_bounded(cmd("nvidia-smi").arg("--list-gpus"), PROBE_WAIT)"#,
        "a GPU tool, by its name",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"if run_bounded(&mut cmd("lspci"), PROBE_WAIT).is_ok_and(|output| {"#,
        "a GPU tool, by its name",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"cmd("wmic").args(["path", "win32_VideoController", "get", "name"]),"#,
        "a GPU tool, by its name",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"cmd("nvidia-smi").args(["--query-gpu=driver_version", "--format=csv,noheader"]),"#,
        "a GPU tool, by its name",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"if let Ok(output) = run_bounded(cmd("nvcc").arg("--version"), PROBE_WAIT)"#,
        "a GPU tool, by its name",
    ),
    (
        "crates/gglib-runtime/src/system/gpu.rs",
        r#"cmd("nvidia-smi").args(["#,
        "a GPU tool, by its name",
    ),
    (
        "src-tauri/src/daemon/launch.rs",
        "let mut command = cmd(program);",
        "gglib itself, as the daemon",
    ),
];

/// Files that run an engine, each with the number of its calls to
/// `engine_cmd`: what the scan must find, so that one that found nothing
/// cannot pass by reading nothing.
const ENGINES: [(&str, usize); 6] = [
    ("crates/gglib-app-services/src/benchmark/perf.rs", 1),
    ("crates/gglib-runtime/src/command.rs", 1),
    ("crates/gglib-runtime/src/engine_check.rs", 1),
    ("crates/gglib-runtime/src/engine_contract_launch.rs", 1),
    ("crates/gglib-runtime/src/llama/runtime_probe.rs", 1),
    ("crates/gglib-runtime/src/sd/server/spawn.rs", 1),
];

/// A line of a source file, by its number and without its indentation.
type Line = (usize, String);

fn workspace_root() -> PathBuf {
    gglib_core::paths::canonical(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("the workspace root above crates/gglib-runtime")
}

/// The `.rs` files below `dir`, test files left out.
fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read a source folder") {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs")
            && !path.to_string_lossy().ends_with("_tests.rs")
        {
            out.push(path);
        }
    }
}

/// `text`'s lines, its comment lines left out.
fn code(text: &str) -> Vec<Line> {
    text.lines()
        .enumerate()
        .map(|(at, line)| (at + 1, line.trim().to_owned()))
        .filter(|(_, line)| !line.starts_with("//"))
        .collect()
}

/// Whether `c` can be part of a name.
fn in_a_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many times `line` calls a function named `name`, whole: not one whose
/// name ends with it, and not where it is declared.
fn calls(line: &str, name: &str) -> usize {
    line.match_indices(&format!("{name}("))
        .filter(|(at, _)| {
            let before = &line[..*at];
            !before.ends_with(in_a_name) && !before.ends_with("fn ")
        })
        .count()
}

/// The lines of `code` that start a program with `cmd` or `async_cmd`, one
/// for each start. A line that imports one under another name counts, and in
/// code that calls neither, so does one that imports one or names one by its
/// path: it is handed on.
fn plain_starts(code: &[Line]) -> Vec<Line> {
    let mut called = Vec::new();
    let mut renamed = Vec::new();
    let mut named = Vec::new();
    // The `use` being read, from its first line to its `;`.
    let mut import: Option<(Line, String)> = None;
    for line in code {
        let (_, text) = line;
        for _ in 0..calls(text, "cmd") + calls(text, "async_cmd") {
            called.push(line.clone());
        }
        if text.contains("process::cmd") || text.contains("process::async_cmd") {
            named.push(line.clone());
        }
        if text.starts_with("use ") || text.contains(" use ") {
            import = Some((line.clone(), String::new()));
        }
        if let Some((first, mut so_far)) = import.take() {
            so_far.push(' ');
            so_far.push_str(text);
            if !text.contains(';') {
                import = Some((first, so_far));
                continue;
            }
            let words: Vec<&str> = so_far
                .split(|c| !in_a_name(c))
                .filter(|word| !word.is_empty())
                .collect();
            let takes = |word: &str| matches!(word, "cmd" | "async_cmd");
            if !words.contains(&"process") {
                continue;
            }
            let aliases = words
                .windows(2)
                .filter(|pair| takes(pair[0]) && pair[1] == "as")
                .count();
            for _ in 0..aliases {
                renamed.push(first.clone());
            }
            if aliases == 0 && (words.iter().any(|w| takes(w)) || so_far.contains("process::*")) {
                named.push(first);
            }
        }
    }
    if called.is_empty() && renamed.is_empty() {
        named.truncate(1);
        return named;
    }
    called.extend(renamed);
    called.sort();
    called
}

/// A scanned file: the lines that start a program, and how many times it
/// makes an engine's command.
type Scanned = (Vec<Line>, usize);

/// The scanned files that start a program, by their path from the workspace
/// root.
fn scan() -> BTreeMap<String, Scanned> {
    let root = workspace_root();
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("crates")).expect("read crates/") {
        let src = entry.expect("a crate").path().join("src");
        if src.is_dir() {
            rust_sources(&src, &mut files);
        }
    }
    rust_sources(&root.join("src-tauri/src"), &mut files);
    let mut found = BTreeMap::new();
    for file in files {
        let shown = file
            .strip_prefix(&root)
            .expect("a file of the workspace")
            .to_string_lossy()
            .replace('\\', "/");
        if HOMES.iter().any(|home| shown.starts_with(home)) {
            continue;
        }
        let code = code(&fs::read_to_string(&file).expect("read a source file"));
        let plain = plain_starts(&code);
        let engines = code.iter().map(|(_, l)| calls(l, "engine_cmd")).sum();
        if !plain.is_empty() || engines > 0 {
            found.insert(shown, (plain, engines));
        }
    }
    found
}

/// What is wrong with `file`, whose listed lines are `listed` and whose lines
/// that start a program are `found`; `None` when they are the same lines.
fn complaint(file: &str, listed: &[&str], found: &[Line]) -> Option<String> {
    let mut left: Vec<&str> = listed.to_vec();
    let mut unlisted = Vec::new();
    for (number, line) in found {
        match left.iter().position(|l| l == line) {
            Some(at) => drop(left.remove(at)),
            None => unlisted.push((number, line)),
        }
    }
    if unlisted.is_empty() && left.is_empty() {
        return None;
    }
    let mut said = format!(
        "{file}: {} listed, {} found. The lines that start a program:",
        listed.len(),
        found.len()
    );
    for (number, line) in found {
        let _ = write!(said, "\n  {number}: {line}");
    }
    for (number, line) in unlisted {
        let _ = write!(
            said,
            "\n  not listed: line {number}, `{line}`. Look at what it runs. An engine's program is \
             started with gglib_runtime::engine_env::engine_cmd, which keeps the shell's options \
             out; if this is no engine, list the line in NO_ENGINE with what it runs."
        );
    }
    for line in left {
        let _ = write!(
            said,
            "\n  listed and not there: `{line}`. If it changed, look at what its place runs now, \
             as above; if it is gone, take its row out."
        );
    }
    Some(said)
}

/// What is wrong with the scanned files `found` by the rows `rows`: each file
/// either names, and a file with no row at all among them.
fn complaints(rows: &[(&str, &str, &str)], found: &BTreeMap<String, Scanned>) -> Vec<String> {
    let mut listed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (file, line, _) in rows {
        listed.entry(file).or_default().push(line);
    }
    for file in found.keys() {
        listed.entry(file).or_default();
    }
    listed
        .iter()
        .filter_map(|(file, lines)| {
            let starts = found.get(*file).map_or(&[][..], |(starts, _)| starts);
            complaint(file, lines, starts)
        })
        .collect()
}

#[test]
fn every_line_that_starts_a_program_is_listed_or_starts_an_engine() {
    let found = scan();
    for (file, line, what) in NO_ENGINE {
        assert!(!what.is_empty(), "{file}: what `{line}` runs is not said");
    }
    let wrong = complaints(&NO_ENGINE, &found);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));

    let engines: Vec<(&str, usize)> = found
        .iter()
        .filter(|(_, (_, engine))| *engine > 0)
        .map(|(file, (_, engine))| (file.as_str(), *engine))
        .collect();
    assert_eq!(engines, ENGINES, "the files that run an engine");
}

/// A new file has no row, and a row outlives its file.
#[test]
fn a_file_with_no_row_and_a_row_with_no_file_are_complained_of() {
    let start = |text: &str| (vec![(1, text.to_owned())], 0);
    let found = BTreeMap::from([
        ("listed.rs".to_owned(), start("cmd(a)")),
        ("new.rs".to_owned(), start("cmd(b)")),
    ]);
    let rows = [("gone.rs", "cmd(c)", "c"), ("listed.rs", "cmd(a)", "a")];
    let wrong = complaints(&rows, &found);
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert!(
        wrong[0].starts_with("gone.rs: 1 listed, 0 found"),
        "{wrong:?}"
    );
    assert!(
        wrong[1].starts_with("new.rs: 0 listed, 1 found"),
        "{wrong:?}"
    );
}

#[test]
fn a_complaint_gives_both_counts_the_lines_and_what_to_do() {
    let found = [(7, "cmd(\"a\")".to_owned()), (9, "cmd(path)".to_owned())];
    assert_eq!(
        complaint("f.rs", &["cmd(path)", "cmd(\"a\")"], &found),
        None
    );

    let more = complaint("f.rs", &["cmd(\"a\")"], &found).expect("one more");
    for said in [
        "f.rs: 1 listed, 2 found",
        "\n  7: cmd(\"a\")",
        "\n  9: cmd(path)",
        "not listed: line 9, `cmd(path)`",
        "engine_cmd",
    ] {
        assert!(more.contains(said), "{said} in:\n{more}");
    }
    assert!(!more.contains("listed and not there"), "{more}");

    let fewer = complaint("f.rs", &["cmd(\"a\")", "cmd(path)"], &found[..1]).expect("one fewer");
    assert!(fewer.contains("f.rs: 2 listed, 1 found"), "{fewer}");
    assert!(
        fewer.contains("listed and not there: `cmd(path)`"),
        "{fewer}"
    );
    assert!(!fewer.contains("not listed: "), "{fewer}");
}

#[test]
fn the_reader_sees_every_spelling_of_a_start_and_nothing_else() {
    for (text, at) in [
        ("let c = cmd(path);", &[1][..]),
        ("run_bounded(&mut cmd(\"lspci\"), w)", &[1]),
        ("gglib_core::utils::process::async_cmd(program)", &[1]),
        ("let a = cmd(x);\n\nlet b = async_cmd(y);", &[1, 3]),
        ("cmd(cmd(x))", &[1, 1]),
        (
            "use gglib_core::utils::process::cmd as start;\nstart(path)",
            &[1],
        ),
        (
            "use gglib_core::utils::process::{\n    bounded, cmd as start,\n};\nstart(a)",
            &[1],
        ),
        (
            "use gglib_core::utils::process::cmd;\nuse gglib_core::utils::process::cmd as go;\ncmd(a)",
            &[2, 3],
        ),
        (
            "fn f() { use gglib_core::utils::process::{bounded, cmd as go}; go(a) }",
            &[1],
        ),
        (
            "use gglib_core::utils::{process::cmd};\nnames.map(cmd)",
            &[1],
        ),
        ("names.map(gglib_core::utils::process::cmd)", &[1]),
        ("use gglib_core::utils::process::*;", &[1]),
        ("let c = engine_cmd(path);", &[]),
        ("fn cmd(program: &str) {}", &[]),
        ("cmd.arg(x); self.cmd", &[]),
        ("    // cmd(path)\n/// cmd(x)\nlet a = 1;", &[]),
        ("use gglib_core::utils::process::bounded::run_bounded;", &[]),
    ] {
        let lines: Vec<usize> = plain_starts(&code(text)).iter().map(|(n, _)| *n).collect();
        assert_eq!(lines, at, "{text}");
    }
    assert_eq!(calls("engine_cmd(a); engine_cmd(b)", "engine_cmd"), 2);
}
