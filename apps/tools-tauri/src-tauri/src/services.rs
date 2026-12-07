//! Shared boot for GUI and headless `tools-services` binary.

use crate::desk_bridge::{self, BridgeHandle, BridgeState};
use crate::labels::{self, LabelsHandle};
use crate::lock_latch;
use crate::session::{self, read_session, WidgetSession};
use crate::shop_api;
use std::path::PathBuf;
use std::sync::Arc;

pub struct RuntimeServices {
    pub bridge: BridgeHandle,
    pub labels: LabelsHandle,
    pub app_root: PathBuf,
    pub bridge_state: Arc<BridgeState>,
}

pub async fn start_core_services() -> anyhow::Result<RuntimeServices> {
    let app_root = labels::resolve_app_root();
    let bridge_state = Arc::new(BridgeState::default());

    {
        let on_lock = Arc::new(|| {
            // Clear the shared file synchronously so Desk GET 404s immediately.
            // Remote revoke can finish in the background.
            if let Some(session) = read_session() {
                lock_latch::set_latch("bridge", &session::session_id(&session));
                let token = session.token.clone();
                let _ = session::clear_session();
                tokio::spawn(async move {
                    shop_api::revoke_widget_session(&token).await;
                });
            } else {
                lock_latch::set_latch("bridge", "");
                let _ = session::clear_session();
            }
        }) as Arc<dyn Fn() + Send + Sync>;
        *bridge_state.on_lock.write() = Some(on_lock);
    }

    {
        let on_published = Arc::new(|session: WidgetSession| {
            lock_latch::clear_latch();
            let token = session.token.clone();
            tokio::spawn(async move {
                match shop_api::exchange_widget_session(&token).await {
                    Ok(ex) => {
                        if !ex.gate_token.is_empty() {
                            eprintln!(
                                "exchange ok for person={} (gate cookie ready for WebView inject)",
                                ex.person
                            );
                        }
                    }
                    Err(err) => eprintln!("exchange after publish failed: {err}"),
                }
            });
        }) as Arc<dyn Fn(WidgetSession) + Send + Sync>;
        *bridge_state.on_published.write() = Some(on_published);
    }

    let bridge = desk_bridge::start_desk_session_bridge(bridge_state.clone()).await?;
    let labels_handle = labels::start_labels_server(&app_root).await;
    if labels_handle.ok {
        eprintln!("{}", labels_handle.reason);
    } else {
        eprintln!("Labels server failed: {}", labels_handle.reason);
    }

    Ok(RuntimeServices {
        bridge,
        labels: labels_handle,
        app_root,
        bridge_state,
    })
}

pub fn set_follow_enabled(state: &BridgeState, enabled: bool) {
    *state.follow_enabled.write() = enabled;
}

pub fn follow_enabled(state: &BridgeState) -> bool {
    *state.follow_enabled.read()
}
