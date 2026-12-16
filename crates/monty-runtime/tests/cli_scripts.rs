// every test here drives the standalone CLI, which a worker-only build refuses
#![cfg(feature = "standalone")]

use std::{fs, process::Command};

use tempfile::TempDir;

/// Runs a script file with the CLI and returns success, stdout and stderr.
///
/// A sleep budget makes the CLI the host of every suspension, external calls
/// included, which is how an embedding runs analysis scripts.
fn run_script(source: &str) -> (bool, String, String) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("script.py");
    fs::write(&path, source).expect("script written");
    let output = Command::new(env!("CARGO_BIN_EXE_monty"))
        .args(["--max-total-sleep", "0"])
        .arg(&path)
        .output()
        .expect("monty CLI should run");
    (
        output.status.success(),
        String::from_utf8(output.stdout).expect("stdout should be valid UTF-8"),
        String::from_utf8(output.stderr).expect("stderr should be valid UTF-8"),
    )
}

/// A call of a name the script never defined raises `NameError` where the call
/// is, as CPython does, rather than failing as an unknown host function.
#[test]
fn calling_an_undefined_name_raises_name_error() {
    let (ok, stdout, _) =
        run_script("try:\n    solve_system()\nexcept NameError as error:\n    print('caught', error)\n");
    assert!(ok, "a caught NameError lets the script finish");
    assert_eq!(stdout, "caught name 'solve_system' is not defined\n");

    let (ok, _, stderr) = run_script("def check():\n    return helper(1)\n\ncheck()\n");
    assert!(!ok);
    assert!(stderr.contains("line 2, in check"), "{stderr}");
    assert!(
        stderr.trim_end().ends_with("NameError: name 'helper' is not defined"),
        "{stderr}"
    );
}
