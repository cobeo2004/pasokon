use std::process::Command;

fn pasokon(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pasokon"))
        .args(args)
        .output()
        .expect("run pasokon")
}

#[test]
fn version_prints_name_and_version() {
    let out = pasokon(&["--version"]);
    assert!(out.status.success(), "status: {:?}", out.status);
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "pasokon 0.1.0\n");
    assert!(out.stderr.is_empty());
}

#[test]
fn anything_else_prints_one_usage_line_to_stderr_and_exits_two() {
    for args in [
        Vec::<&str>::new(),
        vec!["--help"],
        vec!["--version", "extra"],
    ] {
        let out = pasokon(&args);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        assert!(out.stdout.is_empty(), "args: {args:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "args: {args:?}: {stderr:?}");
        assert!(stderr.starts_with("usage: "), "args: {args:?}: {stderr:?}");
    }
}
