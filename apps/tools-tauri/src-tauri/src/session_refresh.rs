//! Shared session refresh timer — Electron `SESSION_REFRESH_EVERY_MS` / `renewSharedSessionIfDue`.

use crate::lock_latch;
use crate::session::{read_session, write_session, WidgetSession};
use crate::shop_api;
use chrono::{DateTime, Utc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Electron `SESSION_REFRESH_EVERY_MS`.
pub const REFRESH_EVERY: Duration = Duration::from_secs(5 * 60);
/// Refresh when under 30 minutes remain (widget-helpers `shouldRefreshToken`).
const REFRESH_WITHIN: Duration = Duration::from_secs(30 * 60);
/// Do not refresh past ~12h from loginAt (API max).
const LOGIN_CEILING: Duration = Duration::from_secs((11.5 * 60.0 * 60.0) as u64);

static RENEWING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimerAction {
    None,
    Renew,
}

pub fn session_timer_action(session: Option<&WidgetSession>, now: DateTime<Utc>) -> TimerAction {
    if lock_latch::read_latch().is_some() {
        return TimerAction::None;
    }
    let Some(session) = session else {
        return TimerAction::None;
    };
    if session.token.is_empty() {
        return TimerAction::None;
    }
    if should_refresh_token(session, now) {
        TimerAction::Renew
    } else {
        TimerAction::None
    }
}

pub fn should_refresh_token(session: &WidgetSession, now: DateTime<Utc>) -> bool {
    let Ok(exp) = DateTime::parse_from_rfc3339(&session.expires_at) else {
        return false;
    };
    let exp = exp.with_timezone(&Utc);
    if exp - now > chrono::Duration::from_std(REFRESH_WITHIN).unwrap_or_default() {
        return false;
    }
    if let Ok(login) = DateTime::parse_from_rfc3339(&session.login_at) {
        let login = login.with_timezone(&Utc);
        if now - login > chrono::Duration::from_std(LOGIN_CEILING).unwrap_or_default() {
            return false;
        }
    }
    true
}

/// Renew Bearer when due; caller exchanges into WebView. Returns Ok(Some(next)) on rotate.
pub async fn renew_shared_session_if_due() -> Result<Option<WidgetSession>, String> {
    if RENEWING.swap(true, Ordering::SeqCst) {
        return Ok(None);
    }
    let result = async {
        let live = match read_session() {
            Some(s) => s,
            None => return Ok(None),
        };
        if session_timer_action(Some(&live), Utc::now()) != TimerAction::Renew {
            return Ok(None);
        }
        let next = match shop_api::refresh_widget_session(&live).await {
            Ok(n) => n,
            Err(shop_api::ShopApiError::Http(401, _)) => {
                // Electron: the page's sign-in may still be good. `gate_watch` sees a
                // desk without a session and makes a new one from it.
                crate::crash_log::warn("the shop ended this session; making a new one from the page");
                shop_api::drop_dead_session(&live.token);
                return Ok(None);
            }
            Err(err) => {
                crate::crash_log::warn(format!("session refresh failed: {err}"));
                return Err(err.to_string());
            }
        };
        // A lock or different unlock that raced the refresh wins.
        let raced = {
            let _step = lock_latch::exclusive();
            let raced = lock_latch::read_latch().is_some()
                || read_session().map(|s| s.token) != Some(live.token);
            if !raced {
                write_session(&next).map_err(|e| e.to_string())?;
            }
            raced
        };
        if raced {
            shop_api::revoke_in_background(next.token);
            return Ok(None);
        }
        Ok(Some(next))
    }
    .await;
    RENEWING.store(false, Ordering::SeqCst);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration as ChronoDuration;

    fn session_expiring_in(mins: i64) -> WidgetSession {
        let now = Utc::now();
        WidgetSession {
            token: "tok".into(),
            expires_at: (now + ChronoDuration::minutes(mins))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            person: "logan".into(),
            role: "desk".into(),
            login_at: now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        }
    }

    #[test]
    fn renews_when_under_30m() {
        let s = session_expiring_in(10);
        assert_eq!(session_timer_action(Some(&s), Utc::now()), TimerAction::Renew);
    }

    #[test]
    fn skips_when_fresh() {
        let s = session_expiring_in(120);
        assert_eq!(session_timer_action(Some(&s), Utc::now()), TimerAction::None);
    }

    #[test]
    fn skips_without_session() {
        assert_eq!(session_timer_action(None, Utc::now()), TimerAction::None);
    }
}
