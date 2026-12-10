//! Headless Desk bridge + Labels — cloud VM / no-display demo.

use blackforest_tools_tauri_lib::services::start_core_services;
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    eprintln!("Black Forest Tools — services-only (Tauri demo)");
    eprintln!("Desk bridge + Labels; no shop window.");
    let services = start_core_services().await?;
    match &services.bridge {
        Some(bridge) => eprintln!(
            "Ready. Bridge http://{}:{}/health — Labels {} ({})",
            bridge.host,
            bridge.port,
            if services.labels.ok { "up" } else { "down" },
            services.labels.url
        ),
        None => eprintln!(
            "Ready (bridge DOWN — fail-soft). Labels {} ({})",
            if services.labels.ok { "up" } else { "down" },
            services.labels.url
        ),
    }
    eprintln!("Ctrl+C to stop the bridge (Labels may keep running if spawned).");

    tokio::signal::ctrl_c().await?;
    eprintln!("Shutting down desk bridge…");
    if let Some(bridge) = services.bridge {
        bridge.stop().await;
    }
    // Give sockets a moment to close.
    tokio::time::sleep(Duration::from_millis(100)).await;
    Ok(())
}
