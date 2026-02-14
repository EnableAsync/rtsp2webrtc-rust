mod api;
mod config;
mod convert;
mod error;
mod rtsp;
mod stream_manager;
mod webrtc_peer;

use tracing::info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("rtsp2webrtc=info".parse().unwrap()),
        )
        .init();

    let cfg = config::Config::load("config.toml")?;
    info!(listen = %cfg.server.listen, cameras = cfg.cameras.len(), "starting");

    let manager = stream_manager::StreamManager::new(&cfg.cameras, cfg.server.ice_servers);

    // Start RTSP streams
    stream_manager::StreamManager::start_all(&manager, &cfg.cameras).await;

    // Build HTTP server
    let app = api::router(manager);

    let listener = tokio::net::TcpListener::bind(&cfg.server.listen).await?;
    info!(addr = %cfg.server.listen, "HTTP server listening");

    axum::serve(listener, app).await?;

    Ok(())
}
