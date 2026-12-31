#![allow(dead_code)]
pub async fn wait_until<T, Fut>(mut check: impl FnMut() -> Fut, timeout: std::time::Duration) -> T
where
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "condition was not met in time"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}
