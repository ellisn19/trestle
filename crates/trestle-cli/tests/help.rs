use std::process::Command;

#[test]
fn help_exits_zero() {
    let status = Command::new(env!("CARGO_BIN_EXE_trestle"))
        .arg("--help")
        .status()
        .expect("failed to run the trestle binary");
    assert!(status.success(), "trestle --help exited with {status}");
}
