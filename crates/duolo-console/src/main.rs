//! `duolo.exe` on Windows, copied into `~/.duolo/bin` by the desktop app (see `platform::install_cli` in duolo-app).
//!
//! The release `Duolo.exe` is a window program, and cmd.exe starts a window program without handing it its standard
//! input and output: run from `duolo.cmd`, the command line could only attach to cmd's console, so whatever read its
//! output through a pipe or a file (`duolo ls > out.txt`, an agent's PowerShell) got nothing. This console program
//! gets them like any other and passes them on: it runs the app named in `duolo.target` next to it with `__cli` and
//! the same arguments, and exits with its exit code. No dependencies, so it stays small.

use std::path::PathBuf;
use std::process::Command;

/// The argument that makes the app act as the command line (`duolo_cli::CLI_ARG`).
const CLI_ARG: &str = "__cli";

fn main() {
    let target = match std::env::current_exe() {
        Ok(exe) => exe.with_extension("target"),
        Err(err) => fail("duolo", &err),
    };
    let app = match std::fs::read_to_string(&target) {
        Ok(text) => PathBuf::from(text.trim()),
        Err(err) => fail(&target.display().to_string(), &err),
    };
    keep_running_on_ctrl_c();
    // Not duolo_core::process::command: that one keeps a program away from the console, and this one is for it.
    match Command::new(&app).arg(CLI_ARG).args(std::env::args_os().skip(1)).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(err) => fail(&app.display().to_string(), &err),
    }
}

/// The system's own (translated) error message, after the file it is about.
fn fail(what: &str, err: &std::io::Error) -> ! {
    eprintln!("{what}: {err}");
    std::process::exit(1)
}

/// Ctrl+C reaches the app too, which decides what to do with it: this program waits for it to finish and passes on
/// its exit code instead of returning to the prompt while it still runs. A handler rather than ignoring the signal,
/// which the app would inherit.
#[allow(unsafe_code)]
fn keep_running_on_ctrl_c() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
        }
        unsafe extern "system" fn handled(_event: u32) -> i32 {
            1
        }
        // SAFETY: registers a handler that only returns TRUE; it touches no state.
        unsafe {
            SetConsoleCtrlHandler(Some(handled), 1);
        }
    }
}
