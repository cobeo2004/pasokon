use std::os::unix::fs::symlink;

use pasokon::client::read_mcp_mode_in;
use pasokon::mcp::Mode;
use tempfile::TempDir;

use super::daemon_file::write_mode;

fn write_mcp(dir: &TempDir, bytes: &[u8], mode: u32) {
    write_mode(&dir.path().join("mcp.json"), bytes, mode);
}

#[test]
fn a_missing_or_valid_file_reads_with_codemode_as_the_default() {
    let empty = TempDir::new().expect("temp dir");
    assert!(matches!(read_mcp_mode_in(empty.path()), Mode::CodeMode));
    let dir = TempDir::new().expect("temp dir");
    write_mcp(&dir, br#"{"mode":"codemode"}"#, 0o600);
    assert!(matches!(read_mcp_mode_in(dir.path()), Mode::CodeMode));
    let dir = TempDir::new().expect("temp dir");
    write_mcp(&dir, br#"{"mode":"direct"}"#, 0o600);
    assert!(matches!(read_mcp_mode_in(dir.path()), Mode::Direct));
}

#[test]
fn a_link_or_a_file_open_to_others_reads_as_codemode() {
    let temp = TempDir::new().expect("temp dir");
    let dir = temp.path().join("data");
    std::fs::create_dir_all(&dir).expect("data dir");
    let target = temp.path().join("elsewhere.json");
    write_mode(&target, br#"{"mode":"direct"}"#, 0o600);
    symlink(&target, dir.join("mcp.json")).expect("symlink");
    assert!(matches!(read_mcp_mode_in(&dir), Mode::CodeMode));

    for mode in [0o644, 0o640, 0o604, 0o601, 0o610, 0o660, 0o666] {
        let dir = TempDir::new().expect("temp dir");
        write_mcp(&dir, br#"{"mode":"direct"}"#, mode);
        assert!(
            matches!(read_mcp_mode_in(dir.path()), Mode::CodeMode),
            "mode {mode:o}"
        );
    }
}

#[test]
fn a_file_over_one_kib_reads_as_codemode_while_one_kib_still_reads() {
    let mut exact = br#"{"mode":"direct"}"#.to_vec();
    exact.resize(1024, b' ');
    let dir = TempDir::new().expect("temp dir");
    write_mcp(&dir, &exact, 0o600);
    assert!(matches!(read_mcp_mode_in(dir.path()), Mode::Direct));

    let mut too_long = br#"{"mode":"direct"}"#.to_vec();
    too_long.resize(1025, b' ');
    let dir = TempDir::new().expect("temp dir");
    write_mcp(&dir, &too_long, 0o600);
    assert!(matches!(read_mcp_mode_in(dir.path()), Mode::CodeMode));
}

#[test]
fn wrong_json_and_wrong_words_read_as_codemode() {
    let bytes_cases: Vec<&[u8]> = vec![
        b"not json",
        b"[]",
        b"{}",
        br#"{"mode":1}"#,
        br#"{"mode":"direct""#,
        br#"{"mode":"both"}"#,
        br#"{"mode":"Direct"}"#,
        br#"{"mode":"direct "}"#,
    ];
    for bytes in bytes_cases {
        let dir = TempDir::new().expect("temp dir");
        write_mcp(&dir, bytes, 0o600);
        assert!(
            matches!(read_mcp_mode_in(dir.path()), Mode::CodeMode),
            "bytes {:?}",
            String::from_utf8_lossy(bytes)
        );
    }
    let dir = TempDir::new().expect("temp dir");
    std::fs::create_dir(dir.path().join("mcp.json")).expect("directory named mcp.json");
    assert!(matches!(read_mcp_mode_in(dir.path()), Mode::CodeMode));
}
