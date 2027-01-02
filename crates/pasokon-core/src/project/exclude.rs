//! Project entries whose names keep them out of a sync.

/// Why a project entry is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// A hidden folder or file of tooling.
    Hidden,
    /// A secret-like name.
    Secret,
}

/// Returns why `name` is left out of a project sync, or `None` to keep it.
pub fn left_out(name: &str, is_dir: bool) -> Option<Left> {
    let lower = name.to_lowercase();
    if lower == ".git" || lower == ".pasokon" {
        return Some(Left::Hidden);
    }
    if is_dir && (lower == "node_modules" || lower == "target") {
        return Some(Left::Hidden);
    }
    if lower == ".env" || lower.starts_with(".env.") {
        return Some(Left::Secret);
    }
    if lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
    {
        return Some(Left::Secret);
    }
    if lower.starts_with("id_rsa")
        || lower.starts_with("id_dsa")
        || lower.starts_with("id_ecdsa")
        || lower.starts_with("id_ed25519")
    {
        return Some(Left::Secret);
    }
    if lower == ".netrc" || lower == ".envrc" {
        return Some(Left::Secret);
    }
    if is_dir && matches!(lower.as_str(), ".ssh" | ".gnupg" | ".aws") {
        return Some(Left::Secret);
    }
    None
}
