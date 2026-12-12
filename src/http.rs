use axum::Router;
use std::net::SocketAddr;
use tokio::signal::unix::{SignalKind, signal};

/// Resolves at SIGINT or SIGTERM. A process is PID 1 of its container, where a signal without a
/// handler is discarded, so `docker stop` would otherwise wait for its timeout and kill.
pub async fn shutdown_signal() {
    let mut terminate = signal(SignalKind::terminate()).expect("install the SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

/// Serves until `shutdown_signal`, then lets the requests in flight finish. A handler can take
/// the address of its peer as `ConnectInfo<SocketAddr>`.
pub async fn serve(addr: SocketAddr, app: Router) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}
