//! Shared boot for GUI and headless `tools-services` binary.
//! Fail-soft: bridge bind or Labels hang must not freeze the shell forever.

use crate::crash_log;
use crate::desk_bridge::{self, BridgeHandle, BridgeState};
use crate::hang_watchdog;
use crate::labels::{self, LabelsHandle};

use crate::session::WidgetSession;
use crate::shop_api;

use std::sync::Arc;
use std::time::Duration;

pub struct RuntimeServices {
    /// None when loopback bind failed (port busy / Electron collision) — GUI still opens.
    pub bridge: Option<BridgeHandle>,
    pub labels: LabelsHandle,
}

/// Bridge state for the services-only program, which has no window to sign in.
pub fn headless_bridge_state() -> Arc<BridgeState> {
    let bridge_state = bridge_state_with_follow_pref();
    let on_published = Arc::new(|session: WidgetSession| {
        let token = session.token.clone();
        tokio::spawn(async move {
            match shop_api::exchange_widget_session(&token).await {
                Ok(ex) => eprintln!("exchange ok for person={}", ex.person),
                Err(err) => eprintln!("exchange after publish failed: {err}"),
            }
        });
    }) as Arc<dyn Fn(WidgetSession) + Send + Sync>;
    *bridge_state.on_published.write() = Some(on_published);
    bridge_state
}

/// Start the Desk bridge and Labels. Can take a while when a port is slow to answer, so
/// the window must not wait for it.
pub async fn start_core_services(bridge_state: Arc<BridgeState>) -> RuntimeServices {
    hang_watchdog::mark("start_core_services begin");
    desk_bridge::decide_ports_once();
    let app_root = labels::resolve_app_root();

    hang_watchdog::mark("desk_bridge bind");
    tokio::task::spawn_blocking(desk_bridge::register_desk);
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
            labels_down("Labels start timed out (35s) — fail-soft; Electron Labels or Restart later.")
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

    RuntimeServices { bridge, labels: labels_handle }
}

/// Labels that do not run (yet), and why.
pub fn labels_down(reason: &str) -> LabelsHandle {
    let port = labels::labels_port();
    LabelsHandle {
        ok: false,
        owned: false,
        adopted: false,
        port,
        url: labels::labels_url(port),
        reason: reason.into(),
        pid: None,
    }
}

pub fn set_follow_enabled(state: &BridgeState, enabled: bool) {
    *state.follow_enabled.write() = enabled;
    crate::follow_pref::write_follow_enabled(enabled);
}

pub fn follow_enabled(state: &BridgeState) -> bool {
    *state.follow_enabled.read()
}

pub fn bridge_state_with_follow_pref() -> Arc<BridgeState> {
    let state = Arc::new(BridgeState::default());
    *state.follow_enabled.write() = crate::follow_pref::read_follow_enabled();
    state
}
