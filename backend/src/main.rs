use std::{env, path::PathBuf};

use agenda_backend::{
    app::build_router,
    db::{init_pool, AppState},
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let database_url =
        env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:./agenda.db".to_string());
    let materials_dir =
        PathBuf::from(env::var("MATERIALS_DIR").unwrap_or_else(|_| "./materials".to_string()));
    let ntfy_url = env::var("NTFY_URL").ok().filter(|v| !v.trim().is_empty());
    let static_dir = env::var("STATIC_DIR").ok().map(PathBuf::from);
    let bind_addr = env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());

    let pool = init_pool(&database_url).await?;
    let state = AppState {
        pool,
        materials_dir,
        ntfy_url,
        static_dir,
    };

    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("Agenda Estudiantil listening on http://{bind_addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
