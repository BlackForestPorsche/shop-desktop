//! Poll shared `widget-session.json` — Electron `watchSharedSessionFile` parity.
//! Debounced; never logs the Bearer token.

use crate::lock_latch;
use crate::session::{self, read_session, session_dir, WidgetSession};
use parking_lot::Mutex;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

static STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct WatchState {
    last_raw: String,
    last_had: bool,
}

pub fn start<FPublish, FVanish>(on_publish: FPublish, on_vanish: FVanish)
where
    FPublish: Fn(WidgetSession) + Send + Sync + 'static,
    FVanish: Fn() + Send + Sync + 'static,
{
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = Arc::new(Mutex::new(WatchState {
        last_raw: fs::read_to_string(session_file()).unwrap_or_default(),
        last_had: read_session().is_some(),
    }));
    let on_publish = Arc::new(on_publish);
    let on_vanish = Arc::new(on_vanish);
    std::thread::Builder::new()
        .name("bf-session-watch".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(750));
            let path = session_file();
            let raw = fs::read_to_string(&path).unwrap_or_default();
            let mut st = state.lock();
            if raw == st.last_raw {
                continue;
            }
            st.last_raw = raw.clone();
            if raw.trim().is_empty() {
                if st.last_had {
                    st.last_had = false;
                    drop(st);
                    on_vanish();
                }
                continue;
            }
            match serde_json::from_str::<WidgetSession>(&raw) {
                Ok(session) => {
                    st.last_had = true;
                    drop(st);
                    lock_latch::clear_latch();
                    on_publish(session);
                }
                Err(_) => {
                    // Partial write — wait for next poll.
                }
            }
        })
        .ok();
}

fn session_file() -> PathBuf {
    session_dir().join(session::FILE_NAME)
}
