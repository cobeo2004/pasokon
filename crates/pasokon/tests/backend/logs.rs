use pasokon::backend::SpaceLogs;
use pasokon::backend::cua::logs::last_lines;

#[test]
fn empty_input_has_no_lines() {
    assert_eq!(last_lines(b"", false), SpaceLogs::default());
    assert_eq!(
        last_lines(b"", true),
        SpaceLogs {
            lines: Vec::new(),
            truncated: true,
        }
    );
}

#[test]
fn a_last_line_without_a_newline_is_kept() {
    let found = last_lines(b"alpha\nbeta", false);
    assert_eq!(
        found,
        SpaceLogs {
            lines: vec!["alpha".to_string(), "beta".to_string()],
            truncated: false,
        }
    );
}

#[test]
fn two_hundred_lines_fit_and_two_hundred_and_one_keep_the_last() {
    let exactly: Vec<String> = (0..200).map(|index| format!("line {index}")).collect();
    let text = format!("{}\n", exactly.join("\n"));
    let found = last_lines(text.as_bytes(), false);
    assert_eq!(found.lines, exactly);
    assert!(!found.truncated);

    let over: Vec<String> = (0..201).map(|index| format!("line {index}")).collect();
    let text = format!("{}\n", over.join("\n"));
    let found = last_lines(text.as_bytes(), false);
    assert_eq!(found.lines, over[1..].to_vec());
    assert!(found.truncated);
}

#[test]
fn a_cut_buffer_drops_the_half_first_line() {
    let found = last_lines(b"half-line\nfull one\nfull two\n", true);
    assert_eq!(
        found,
        SpaceLogs {
            lines: vec!["full one".to_string(), "full two".to_string()],
            truncated: true,
        }
    );
}

#[test]
fn a_cut_buffer_without_a_newline_keeps_the_bytes() {
    let found = last_lines(b"only part", true);
    assert_eq!(
        found,
        SpaceLogs {
            lines: vec!["only part".to_string()],
            truncated: true,
        }
    );
}

#[test]
fn a_multi_byte_character_split_at_the_front_is_dropped_with_its_line() {
    let mut bytes = vec![0xa9, b'\n'];
    bytes.extend_from_slice("ok é\n".as_bytes());
    let found = last_lines(&bytes, true);
    assert_eq!(found.lines, vec!["ok é".to_string()]);
    assert!(found.truncated);
}

#[test]
fn crlf_line_endings_are_clean() {
    let found = last_lines(b"one\r\ntwo\r\n", false);
    assert_eq!(found.lines, vec!["one".to_string(), "two".to_string()]);
}

#[test]
fn colour_codes_are_removed() {
    let found = last_lines(b"\x1b[31mred\x1b[0m plain \x1b[1;32mgreen\x1b[m\n", false);
    assert_eq!(found.lines, vec!["red plain green".to_string()]);
}

#[test]
fn an_unfinished_escape_at_the_end_loses_only_the_escape() {
    let found = last_lines(b"ok\x1b[31", false);
    assert_eq!(found.lines, vec!["ok[31".to_string()]);
}

#[test]
fn bidi_marks_are_removed() {
    let text = "a\u{200e}b\u{200f}c\u{202a}d\u{202e}e\u{2066}f\u{2069}g";
    let found = last_lines(text.as_bytes(), false);
    assert_eq!(found.lines, vec!["abcdefg".to_string()]);
}

#[test]
fn tab_stays_and_other_control_characters_go() {
    let found = last_lines(b"a\tb\x07c\x00d\x7fe", false);
    assert_eq!(found.lines, vec!["a\tbcde".to_string()]);
}

#[test]
fn long_lines_keep_two_thousand_characters_and_get_an_ellipsis() {
    let edge = "é".repeat(2000);
    let found = last_lines(edge.as_bytes(), false);
    assert_eq!(found.lines, vec![edge.clone()]);
    assert_eq!(found.lines[0].chars().count(), 2000);

    let over = "é".repeat(2001);
    let found = last_lines(over.as_bytes(), false);
    let expected = format!("{}…", "é".repeat(2000));
    assert_eq!(found.lines, vec![expected]);
    assert_eq!(found.lines[0].chars().count(), 2001);
    assert!(found.lines[0].ends_with('…'));
}
