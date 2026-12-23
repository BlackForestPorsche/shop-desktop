//! Poll shared `widget-session.json` — Electron `watchSharedSessionFile` parity.
//! Reacts to other programs only; never logs the Bearer token.

use crate::lock_latch;
use crate::session::{self, read_session, WidgetSession};
use chrono::{DateTime, Utc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static STARTED: AtomicBool = AtomicBool::new(false);
const POLL_EVERY: Duration = Duration::from_millis(750);
/// Electron `SESSION_VANISH_SETTLE_MS`: another program may be rewriting the file.
const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq, Eq)]
enum News {
    None,
    /// Another program signed in, or renewed the session.
    Shared(WidgetSession),
    /// The session ran out. That is no lock: the page's sign-in makes a new one.
    Expired,
    /// Another program deleted a session that was still good: that is its Lock.
    Locked(WidgetSession),
}

/// `live` is the usable session on disk, `last` the one this program last wrote or saw.
fn judge(
    live: Option<WidgetSession>,
    last: Option<WidgetSession>,
    gone_since: &mut Option<Instant>,
    now: Instant,
    clock: DateTime<Utc>,
) -> News {
    if live == last {
        *gone_since = None;
        return News::None;
    }
    if let Some(session) = live {
        *gone_since = None;
        return News::Shared(session);
    }
    match last {
        Some(last) if last.is_expired(clock) => {
            *gone_since = None;
            News::Expired
        }
        Some(last) => {
            let since = *gone_since.get_or_insert(now);
            if now.duration_since(since) < SETTLE {
                return News::None;
            }
            *gone_since = None;
            News::Locked(last)
        }
        None => News::None,
    }
}

pub fn start<FPublish, FVanish>(on_publish: FPublish, on_vanish: FVanish)
where
    FPublish: Fn(WidgetSession) + Send + Sync + 'static,
    FVanish: Fn() + Send + Sync + 'static,
{
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    session::track(read_session());
    std::thread::Builder::new()
        .name("bf-session-watch".into())
        .spawn(move || {
            let mut gone_since = None;
            loop {
                std::thread::sleep(POLL_EVERY);
                let news = {
                    // Not between this program's own write and its note about it.
                    let _step = lock_latch::exclusive();
                    let (live, last) = (read_session(), session::tracked());
                    let news = judge(live, last, &mut gone_since, Instant::now(), Utc::now());
                    match &news {
                        News::Shared(session) => session::track(Some(session.clone())),
                        News::Expired => session::track(None),
                        _ => {}
                    }
                    news
                };
                match news {
                    News::None | News::Expired => {}
                    News::Shared(session) => {
                        if lock_latch::accept_shared_session(&session) {
                            on_publish(session);
                        } else {
                            // A stale copy of a session that Lock revoked. The lock stays.
                            let _ = session::clear_session();
                        }
                    }
                    News::Locked(last) => {
                        if crate::shop_api::lock_after_vanish(&last) {
                            on_vanish();
                        }
                    }
                }
            }
        })
        .ok();
}

/// A session that was still good is gone from disk: probably a Lock in a widget. Until
/// `start` has dealt with it, the page's sign-in must not create a new session.
pub fn lock_may_be_pending() -> bool {
    session::tracked().is_some_and(|last| !last.is_expired(Utc::now())) && read_session().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{clear_session, session_file_path, test_env_lock, write_session};

    fn session(token: &str, expires_at: &str) -> WidgetSession {
        WidgetSession {
            token: token.into(),
            expires_at: expires_at.into(),
            person: "logan".into(),
            role: "desk".into(),
            login_at: String::new(),
        }
    }

    const LATER: &str = "2099-01-01T00:00:00.000Z";

    #[test]
    fn only_sessions_from_other_programs_are_news() {
        let _guard = test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let mut gone = None;
        let mut look = || {
            judge(read_session(), session::tracked(), &mut gone, Instant::now(), Utc::now())
        };
        write_session(&session("own", LATER)).unwrap();
        assert_eq!(look(), News::None);
        let other = session("other", LATER);
        std::fs::write(session_file_path(), serde_json::to_vec(&other).unwrap()).unwrap();
        assert_eq!(look(), News::Shared(other));
        clear_session().unwrap();
        assert_eq!(look(), News::None);
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn a_missing_file_is_a_lock_only_after_a_moment() {
        let now = Instant::now();
        let good = session("a", LATER);
        let mut gone = None;
        let mut look = |live: Option<&WidgetSession>, ms| {
            judge(
                live.cloned(),
                Some(good.clone()),
                &mut gone,
                now + Duration::from_millis(ms),
                Utc::now(),
            )
        };
        assert_eq!(look(None, 0), News::None);
        assert_eq!(look(Some(&good), 750), News::None);
        assert_eq!(look(None, 1500), News::None);
        assert_eq!(look(None, 2250), News::None);
        assert_eq!(look(None, 3000), News::Locked(good.clone()));
    }

    #[test]
    fn a_session_that_ran_out_is_no_lock() {
        let old = session("a", "2020-01-01T00:00:00.000Z");
        let mut gone = None;
        assert_eq!(
            judge(None, Some(old), &mut gone, Instant::now(), Utc::now()),
            News::Expired
        );
    }
}
