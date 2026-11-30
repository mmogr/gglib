//! The stand-in program: follows the instruction file beside it, which
//! `gglib_test_proc::instructions_path` names, and exits 0 at its end or
//! when there is none.
//!
//! A file that cannot be read, or holds a line that is no instruction, is
//! reported on stderr and exits 2; `install` refuses such a file before it
//! is written, so only a hand-written one gets here.

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use gglib_test_proc::{ARGS, Instruction, instructions_path, parse};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match instructions() {
        Ok(list) => run(&list, &args),
        Err(why) => {
            eprintln!("gglib-test-proc: {why}");
            ExitCode::from(2)
        }
    }
}

/// The instructions beside this program; none when there is no file.
fn instructions() -> Result<Vec<Instruction>, String> {
    let program = std::env::current_exe().map_err(|e| format!("own path: {e}"))?;
    let file = instructions_path(&program);
    match std::fs::read_to_string(&file) {
        Ok(text) => {
            parse(&text).map_err(|line| format!("{}: not an instruction, {line}", file.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

fn run(list: &[Instruction], args: &[String]) -> ExitCode {
    let joined = args.join(" ");
    for instruction in list {
        match follow(instruction, args, &joined) {
            Ok(None) => {}
            Ok(Some(code)) => return code,
            Err(e) => {
                eprintln!("gglib-test-proc: {instruction:?}: {e}");
                return ExitCode::from(2);
            }
        }
    }
    ExitCode::SUCCESS
}

/// Follows one instruction; `Some` code when it ends the program.
fn follow(
    instruction: &Instruction,
    args: &[String],
    joined: &str,
) -> std::io::Result<Option<ExitCode>> {
    match instruction {
        Instruction::Argv(path) => write_argv(path, args)?,
        Instruction::Calls(path) => add_call(path, joined)?,
        Instruction::Env(path) => write_env(path)?,
        Instruction::Pid(path) => write_whole(path, &format!("{}\n", std::process::id()))?,
        Instruction::Touch(path) => write_whole(path, "")?,
        Instruction::Read => {
            std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
        }
        Instruction::Print(text) => writeln!(std::io::stdout(), "{}", text.replace(ARGS, joined))
            .and_then(|()| std::io::stdout().flush())?,
        Instruction::Eprint(text) => writeln!(std::io::stderr(), "{}", text.replace(ARGS, joined))?,
        Instruction::Sleep(seconds) => std::thread::sleep(Duration::from_secs(*seconds)),
        Instruction::Exit(code) => return Ok(Some(ExitCode::from(*code))),
        Instruction::When(argument, then) => {
            if args.contains(argument) {
                return follow(then, args, joined);
            }
        }
    }
    Ok(None)
}

/// Writes each argument and a newline to `path`, whole.
fn write_argv(path: &Path, args: &[String]) -> std::io::Result<()> {
    write_lines(path, args)
}

/// Writes the name of each environment variable and a newline to `path`,
/// sorted, whole.
fn write_env(path: &Path) -> std::io::Result<()> {
    let mut names: Vec<String> = std::env::vars_os()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.sort_unstable();
    write_lines(path, &names)
}

/// Writes each of `lines` and a newline to `path`, whole.
fn write_lines(path: &Path, lines: &[String]) -> std::io::Result<()> {
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    write_whole(path, &text)
}

/// Adds `call` and a newline to the end of `path`, in one write, so the
/// lines of two programs that end together are not mixed.
fn add_call(path: &Path, call: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(format!("{call}\n").as_bytes())
}

/// Writes `text` to `path`, whole: to a file beside it first, then renamed
/// onto it.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)
}
