//! Shared boot for GUI and headless `tools-services` binary.
//! Fail-soft: bridge bind or Labels hang must not freeze the shell forever.

use crate::crash_log;
use crate::desk_bridge::{self, BridgeHandle, BridgeState};
use crate::hang_watchdog;
use crate::labels::{self, LabelsHandle};
use crate::lock_latch;
use crate::session::{self, read_session, WidgetSession};
use crate::shop_api;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Hard ceiling for Labels + bridge boot during GUI setup (must-pass #10/#11).
pub const CORE_SERVICES_TIMEOUT: Duration = Duration::from_secs(45);

pub struct RuntimeServices {
    /// None when loopback bind failed (port busy / Electron collision) — GUI still opens.
    pub bridge: Option<BridgeHandle>,
    pub labels: LabelsHandle,
    pub app_root: PathBuf,
    pub bridge_state: Arc<BridgeState>,
}

pub async fn start_core_services() -> anyhow::Result<RuntimeServices> {
    hang_watchdog::mark("start_core_services begin");
    let app_root = labels::resolve_app_root();
    let bridge_state = bridge_state_with_follow_pref();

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

    hang_watchdog::mark("desk_bridge bind");
    desk_bridge::install_native_host(&app_root);
    let bridge = match desk_bridge::start_desk_session_bridge(bridge_state.clone()).await {
        Ok(h) => {
            hang_watchdog::mark(format!("desk_bridge ok :{}", h.port));
            Some(h)
        }
        Err(err) => {
            hang_watchdog::mark(format!("desk_bridge FAIL-SOFT: {err}"));
            crash_log::warn(format!(
                "Desk bridge bind failed ({err}) — continuing without bridge; Electron on :8788 may own the port, or use BF_DESK_BRIDGE_PORT"
            ));
            None
        }
    };

    hang_watchdog::mark("labels start");
    let labels_handle = match tokio::time::timeout(
        Duration::from_secs(35),
        labels::start_labels_server(&app_root),
    )
    .await
    {
        Ok(handle) => handle,
        Err(_) => {
            hang_watchdog::mark("labels start TIMEOUT — fail-soft");
            crash_log::error("Labels start timed out after 35s — continuing without Labels");
            LabelsHandle {
                ok: false,
                owned: false,
                adopted: false,
                port: labels::labels_port(),
                url: labels::labels_url(labels::labels_port()),
                reason: "Labels start timed out (35s) — fail-soft; Electron Labels or Restart later."
                    .into(),
                pid: None,
            }
        }
    };
    if labels_handle.ok {
        eprintln!("{}", labels_handle.reason);
    } else {
        eprintln!("Labels server failed: {}", labels_handle.reason);
    }
    hang_watchdog::mark(format!(
        "labels done ok={} url={}",
        labels_handle.ok, labels_handle.url
    ));

    Ok(RuntimeServices {
        bridge,
        labels: labels_handle,
        app_root,
        bridge_state,
    })
}

/// GUI setup wrapper — never block forever on npm/Labels/bridge.
pub async fn start_core_services_bounded() -> anyhow::Result<RuntimeServices> {
    match tokio::time::timeout(CORE_SERVICES_TIMEOUT, start_core_services()).await {
        Ok(result) => result,
        Err(_) => {
            hang_watchdog::mark("start_core_services HARD TIMEOUT");
            crash_log::error(format!(
                "start_core_services exceeded {}s — opening shell with degraded services",
                CORE_SERVICES_TIMEOUT.as_secs()
            ));
            let app_root = labels::resolve_app_root();
            let bridge_state = bridge_state_with_follow_pref();
            Ok(RuntimeServices {
                bridge: None,
                labels: LabelsHandle {
                    ok: false,
                    owned: false,
                    adopted: false,
                    port: labels::labels_port(),
                    url: labels::labels_url(labels::labels_port()),
                    reason: format!(
                        "Core services timed out after {}s (fail-soft).",
                        CORE_SERVICES_TIMEOUT.as_secs()
                    ),
                    pid: None,
                },
                app_root,
                bridge_state,
            })
        }
    }
}

pub fn set_follow_enabled(state: &BridgeState, enabled: bool) {
    *state.follow_enabled.write() = enabled;
    crate::follow_pref::write_follow_enabled(enabled);
}

pub fn follow_enabled(state: &BridgeState) -> bool {
    *state.follow_enabled.read()
}

fn bridge_state_with_follow_pref() -> Arc<BridgeState> {
    let state = Arc::new(BridgeState::default());
    *state.follow_enabled.write() = crate::follow_pref::read_follow_enabled();
    state
}
