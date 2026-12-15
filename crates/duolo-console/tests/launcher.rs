//! The launcher runs the program in `duolo.target` with `__cli` and the same arguments, hands it its output, and
//! exits with its exit code.
//!
//! This test program stands in for the app: run with `__cli`, it prints its arguments and exits with 3. It is a Rust
//! program like the app, so it reads its command line by the same rules (a shell script under MSYS's `sh` doesn't).

use std::io::Write;
use std::path::Path;
use std::process::Command;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("__cli") {
        let mut out = std::io::stdout();
        for arg in &args[1..] {
            write!(out, "{arg}|").unwrap();
        }
        out.flush().unwrap();
        std::process::exit(3);
    }
    passes_arguments_output_and_exit_code();
    says_what_is_missing();
    println!("launcher: 2 tests passed");
}

/// A copy of the launcher named `duolo`, set to run this test program.
fn installed(dir: &Path) -> std::path::PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let launcher = bin.join(format!("duolo{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_duolo-console"), &launcher).unwrap();
    let app = std::env::current_exe().unwrap();
    std::fs::write(bin.join("duolo.target"), format!("{}\r\n", app.display())).unwrap();
    launcher
}

fn passes_arguments_output_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = installed(dir.path());
    let args = ["ls", "a b", "\"q\"", "C:\\dir with space\\", ""];
    let out = Command::new(&launcher).args(args).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ls|a b|\"q\"|C:\\dir with space\\||",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(3));
}

fn says_what_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = installed(dir.path());
    std::fs::remove_file(launcher.with_extension("target")).unwrap();
    let out = Command::new(&launcher).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("duolo.target"));
}
