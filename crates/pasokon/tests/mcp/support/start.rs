use super::{Env, Wire};

pub async fn with_args(env: &Env, args: &[&str], envs: &[(&str, &str)]) -> Wire {
    let mut wire = Wire::start(env, args, envs).await;
    wire.handshake().await;
    wire
}

pub async fn code(env: &Env, space: Option<&str>) -> Wire {
    match space {
        Some(space) => with_args(env, &["--space", space, "mcp"], &[]).await,
        None => with_args(env, &["mcp"], &[]).await,
    }
}

pub async fn direct(env: &Env, space: Option<&str>) -> Wire {
    match space {
        Some(space) => with_args(env, &["--space", space, "mcp", "--mode", "direct"], &[]).await,
        None => with_args(env, &["mcp", "--mode", "direct"], &[]).await,
    }
}
