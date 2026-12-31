//! JSON text from a script: how many values it holds and its half characters.

use std::borrow::Cow;

use super::limits::MAX_JSON_VALUES;

/// True when the text holds more values than we are ready to build in our own memory.
///
/// One small object of 8 bytes of text takes several hundred bytes once parsed, and
/// the heap limit of QuickJS does not count that memory.
pub fn too_many_values(text: &str) -> bool {
    let mut values = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in text.bytes() {
        if escaped {
            escaped = false;
        } else if in_string {
            match byte {
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'[' | b'{' | b',' => values += 1,
                _ => {}
            }
        }
    }
    values > MAX_JSON_VALUES
}

/// Replaces half of a cut emoji, which JSON.stringify writes as `\ud83d`, with U+FFFD.
///
/// JSON.stringify writes whole characters as they are, so an escape from d800 to dfff
/// is always a half that serde_json would refuse.
pub fn well_formed(text: &str) -> Cow<'_, str> {
    if !text.contains("\\ud") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('\\') {
        out.push_str(&rest[..index]);
        let after = &rest[index..];
        let bytes = after.as_bytes();
        let half = bytes.len() >= 6
            && bytes[1] == b'u'
            && bytes[2] == b'd'
            && matches!(bytes[3], b'8'..=b'9' | b'a'..=b'f');
        let taken = if half { 6 } else { 2 };
        if half {
            out.push('\u{fffd}');
        } else {
            out.push_str(after.get(..taken).unwrap_or(after));
        }
        rest = after.get(taken..).unwrap_or("");
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_in_strings_do_not_count() {
        let long = format!("{{\"text\":\"{}\\\"\"}}", "[,{".repeat(MAX_JSON_VALUES));
        assert!(!too_many_values(&long));
        assert!(too_many_values(&format!(
            "[{}0]",
            "0,".repeat(MAX_JSON_VALUES)
        )));
    }

    #[test]
    fn only_half_characters_change() {
        assert_eq!(well_formed(r#""a\ud83d""#), "\"a\u{fffd}\"");
        assert_eq!(well_formed(r#""a\ude00b\n""#), "\"a\u{fffd}b\\n\"");
        for same in [r#""\\ud83d""#, r#""\u001f\\""#, r#""\\\\ud83d 😀""#, "\"\""] {
            assert_eq!(well_formed(same), same);
        }
    }
}
