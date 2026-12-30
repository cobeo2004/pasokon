//! Resolving links and letter case in workspace and caller folders.

pub(crate) async fn resolve(path: String) -> String {
    let blocking_path = path.clone();
    let canonical = tokio::task::spawn_blocking(move || std::fs::canonicalize(blocking_path).ok())
        .await
        .ok()
        .flatten()
        .and_then(|path| path.to_str().map(str::to_string));
    canonical.unwrap_or(path)
}
