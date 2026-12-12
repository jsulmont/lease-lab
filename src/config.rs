use anyhow::Context;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

pub fn addr(key: &str, default: &str) -> anyhow::Result<SocketAddr> {
    let value = env_or(key, default);
    value
        .parse()
        .with_context(|| format!("{key}={value} is not a socket address"))
}

pub fn log_dir() -> PathBuf {
    PathBuf::from(env_or("LAB_LOG_DIR", "var/log"))
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is before 1970")
        .as_millis() as u64
}
