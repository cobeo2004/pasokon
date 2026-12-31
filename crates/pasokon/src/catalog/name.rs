//! Tool name spellings shared by search, signatures and scripts.

/// Turns a daemon tool name such as `browser_open` into `browserOpen`.
pub fn camel_case(name: &str) -> String {
    let mut result = String::new();
    for (index, part) in name.split('_').enumerate() {
        if index == 0 {
            result.push_str(part);
        } else {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                result.extend(first.to_uppercase());
                result.push_str(chars.as_str());
            }
        }
    }
    result
}
