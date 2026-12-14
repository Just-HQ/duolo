//! The launcher runs the program in `duolo.target` with `__cli` and the same arguments, hands it its output, and
//! exits with its exit code.

use std::path::Path;
use std::process::Command;

/// A copy of the launcher named `duolo`, set to run `sh`. `sh __cli ...` runs the script `__cli` in the working
/// directory, which stands in for the app: it prints its arguments and exits with 3.
fn installed(dir: &Path) -> std::path::PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let launcher = bin.join(format!("duolo{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_duolo-console"), &launcher).unwrap();
    let sh = which_sh();
    std::fs::write(bin.join("duolo.target"), format!("{}\r\n", sh.display())).unwrap();
    std::fs::write(dir.join("__cli"), "printf '%s|' \"$@\"\nexit 3\n").unwrap();
    launcher
}

fn which_sh() -> std::path::PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(format!("sh{}", std::env::consts::EXE_SUFFIX)))
        .find(|sh| sh.is_file())
        .expect("sh on PATH (Git's on Windows)")
}

#[test]
fn passes_arguments_output_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = installed(dir.path());
    let out = Command::new(&launcher).current_dir(dir.path()).args(["ls", "a b", "\"q\""]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "ls|a b|\"q\"|", "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn says_what_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = installed(dir.path());
    std::fs::remove_file(launcher.with_extension("target")).unwrap();
    let out = Command::new(&launcher).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("duolo.target"));
}
