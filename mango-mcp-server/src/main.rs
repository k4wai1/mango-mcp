mod atspi_reader;
mod input;
mod jev_client;
mod mangowc_ipc;
mod state;
mod tools;

use axum::{Router, response::sse::{Event, Sse}, routing::get};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig,
    session::local::LocalSessionManager,
    tower::StreamableHttpService,
};
use std::{convert::Infallible, time::Duration};
use tools::MangoMcp;
use tracing_subscriber::EnvFilter;

fn pick_port() -> u16 {
    if let Ok(p) = std::env::var("PORT").and_then(|s| s.parse::<u16>().map_err(|_| std::env::VarError::NotPresent)) {
        return p;
    }
    let ms = state::now_ms();
    (ms % 10000 + 50000) as u16
}

async fn health() -> &'static str {
    "mango-mcp-server ok"
}

async fn sse_info() -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    use tokio_stream::wrappers::ReceiverStream;
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tokio::spawn(async move {
        let info = serde_json::json!({"server": "mango-mcp-server", "mcp_path": "/mcp", "ts_ms": state::now_ms()});
        let _ = tx.send(Ok(Event::default().event("info").data(info.to_string()))).await;
    });
    Sse::new(ReceiverStream::new(rx)).keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap())).init();
    // .env con OPENROUTER_API_KEY
    let _ = dotenvy::dotenv_override();
    // quita dependencia dotenvy si no existe: lo hacemos opcional
    let st = state::shared_state();
    // watcher de foco en background (no bloquea si no hay compositor)
    tokio::spawn(mangowc_ipc::spawn_focus_watcher(st.clone()));

    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let mk = {
        let st = st.clone();
        move || Ok(MangoMcp::new(st.clone()))
    };
    let mcp_service = StreamableHttpService::new(mk, LocalSessionManager::default().into(), config);

    let app = Router::new()
        .route("/health", get(health))
        .route("/sse", get(sse_info))
        .nest_service("/mcp", mcp_service);

    let port = pick_port();
    let addr = format!("0.0.0.0:{port}");
    tracing::info!("mango-mcp-server en {addr} (/mcp streamable, /sse debug, /health)");
    println!("PORT={port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
