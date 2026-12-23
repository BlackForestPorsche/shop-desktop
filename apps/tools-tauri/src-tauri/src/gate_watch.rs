//! Watch the shop sign-in cookie. The shop page signs in by itself (PIN or fingerprint);
//! the cookie is the only thing this program can rely on to notice it. Decisions are
//! kept apart from the window so they can be tested. Never logs a cookie.
//!
//! The value alone says little: the shop signs `<end of day>.<person>.<kind>`, so the
//! same person gets the same cookie again after a Lock. What counts is that the cookie
//! was seen to be gone after the Lock and then came back.

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::time::{Duration, Instant};

pub const POLL_EVERY: Duration = Duration::from_millis(1000);
/// Electron `UNLOCK_EXCHANGE_GAP_MS`; doubled while the page does not leave /unlock.
const UNLOCK_GAP: Duration = Duration::from_secs(4);
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MOST: Duration = Duration::from_secs(900);

/// The one watcher of this program.
pub static GATE: Lazy<Mutex<GateWatch>> = Lazy::new(Mutex::default);

/// What the window and this desk look like at one moment.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// `GateWatch::epoch` from before the cookie was read.
    pub epoch: u64,
    pub cookie: Option<String>,
    /// Unix seconds at which the engine drops `cookie`, if it has an end.
    pub cookie_ends: Option<i64>,
    /// No sign-in cookie of any kind, not even one that does not open the shop.
    pub jar_empty: bool,
    /// Unix milliseconds.
    pub now_ms: i64,
    pub on_shop: bool,
    pub on_unlock: bool,
    pub locked: bool,
    /// Locks set by this program so far.
    pub locks: u64,
    /// A session file that was still good is gone; `session_watch` is deciding.
    pub lock_pending: bool,
    pub has_session: bool,
    pub session_person: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    None,
    /// Locked, and the old cookie is not known to be gone yet.
    ClearCookie,
    /// Somebody signed in on the shop page. `unlock` when that ends a lock.
    SignedIn { cookie: String, unlock: bool },
    /// The desk is signed in and the page still asks for a PIN.
    LeaveUnlock,
    /// The page took its own cookie away: somebody locked it there.
    PageLocked,
    /// The cookie only ran out while the desk is still signed in: give the page a new one.
    Renew,
}

/// The cookie the page had when it was last seen signed in.
struct Had {
    cookie: String,
    ends: Option<i64>,
    /// Looks without any cookie since.
    missing: u32,
}

/// The cookie store since the last lock.
#[derive(Default)]
enum Jar {
    #[default]
    Unknown,
    /// Seen empty for the lock with this number.
    Empty(u64),
    /// These could not be deleted. They prove nothing.
    Left(u64, Vec<String>),
}

#[derive(Default)]
struct Wait {
    tries: u32,
    until: Option<Instant>,
}

impl Wait {
    fn over(&self, now: Instant) -> bool {
        self.until.map_or(true, |until| now >= until)
    }

    fn again(&mut self, first: Duration, now: Instant) {
        let wait = first.saturating_mul(1 << self.tries.min(10)).min(RETRY_MOST);
        self.tries += 1;
        self.until = Some(now + wait);
    }
}

#[derive(Default)]
pub struct GateWatch {
    jar: Jar,
    epoch: u64,
    /// Exchanges that may be storing a cookie right now.
    storing: u32,
    asked: Option<(String, Wait)>,
    unlock_page: Wait,
    had: Option<Had>,
}

impl GateWatch {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Lock number `locks` took the cookies out. `left` could not be deleted.
    pub fn cleared(&mut self, locks: u64, left: Vec<String>) {
        self.epoch += 1;
        self.had = None;
        self.jar = if left.is_empty() { Jar::Empty(locks) } else { Jar::Left(locks, left) };
    }

    pub fn begin_store(&mut self) {
        self.storing += 1;
    }

    /// `locked`: a lock came in meanwhile, so this program's own cookie may be in the store.
    pub fn end_store(&mut self, locked: bool) {
        self.epoch += 1;
        self.storing = self.storing.saturating_sub(1);
        if locked {
            self.jar = Jar::Unknown;
        }
    }

    /// The shop gave no session for this cookie. `refused` when asking again soon is
    /// useless (station logins never get one).
    pub fn failed(&mut self, cookie: &str, refused: bool, now: Instant) {
        if self.asked.as_ref().map(|(last, _)| last != cookie).unwrap_or(true) {
            self.asked = Some((cookie.to_string(), Wait::default()));
        }
        if let Some((_, wait)) = &mut self.asked {
            wait.again(if refused { RETRY_MOST } else { RETRY_FIRST }, now);
        }
    }

    fn may_ask(&self, cookie: &str, now: Instant) -> bool {
        match &self.asked {
            Some((last, wait)) if last == cookie => wait.over(now),
            _ => true,
        }
    }

    /// Electron `classifyGateRemoval`. A cookie is replaced by removing it first, so one
    /// look without it means nothing.
    fn cookie_gone(&mut self, seen: &Seen) -> Option<Step> {
        if let Some(cookie) = &seen.cookie {
            self.had = Some(Had { cookie: cookie.clone(), ends: seen.cookie_ends, missing: 0 });
            return None;
        }
        if !seen.jar_empty || self.storing > 0 || seen.epoch != self.epoch {
            return None;
        }
        let had = self.had.as_mut()?;
        had.missing += 1;
        if had.missing < 2 {
            return None;
        }
        let had = self.had.take()?;
        if !seen.has_session {
            return None;
        }
        let ran_out = had.ends.is_some_and(|ends| ends * 1000 <= seen.now_ms + 5000);
        // The end of the shop's day is a lock, whoever takes the cookie away.
        let day_over = end_of_day(&had.cookie).is_some_and(|end| end <= seen.now_ms + 5000);
        Some(if ran_out && !day_over { Step::Renew } else { Step::PageLocked })
    }

    pub fn next(&mut self, seen: &Seen, now: Instant) -> Step {
        if seen.locked {
            self.had = None;
            if self.storing > 0 || seen.epoch != self.epoch {
                return Step::None; // `seen` may be out of date; look again.
            }
            let left: &[String] = match &self.jar {
                Jar::Empty(locks) if *locks == seen.locks => &[],
                Jar::Left(locks, left) if *locks == seen.locks && !seen.on_unlock => left,
                _ => return Step::ClearCookie,
            };
            return match &seen.cookie {
                Some(cookie) if seen.on_shop && !seen.on_unlock && !left.contains(cookie) => {
                    Step::SignedIn { cookie: cookie.clone(), unlock: true }
                }
                _ => Step::None,
            };
        }
        self.jar = Jar::Unknown;
        if seen.lock_pending {
            return Step::None;
        }
        if let Some(step) = self.cookie_gone(seen) {
            return step;
        }
        if !seen.on_shop {
            return Step::None;
        }
        if seen.on_unlock {
            if seen.has_session && self.unlock_page.over(now) {
                self.unlock_page.again(UNLOCK_GAP, now);
                return Step::LeaveUnlock;
            }
            return Step::None;
        }
        if self.unlock_page.until.is_some_and(|until| now > until + Duration::from_secs(60)) {
            self.unlock_page = Wait::default();
        }
        let Some(cookie) = &seen.cookie else {
            return Step::None;
        };
        let other_person = person_of(cookie)
            .is_some_and(|p| !seen.session_person.is_empty() && p != seen.session_person);
        if (!seen.has_session || other_person) && self.may_ask(cookie, now) {
            return Step::SignedIn { cookie: cookie.clone(), unlock: false };
        }
        Step::None
    }
}

/// `v2.<end>.<person>.<kind>.<signature>`. Only used to notice that somebody else signed
/// in; the shop checks the signature.
fn person_of(cookie: &str) -> Option<&str> {
    cookie.strip_prefix("v2.")?.split('.').nth(1).filter(|p| !p.is_empty())
}

fn end_of_day(cookie: &str) -> Option<i64> {
    cookie.strip_prefix("v2.")?.split('.').next()?.parse().ok()
}

/// False for a cookie that does not open the shop: somebody who must set a new PIN
/// first (`v2p.`), or one that ran out (the site keeps such a cookie when Lock could
/// not reach the database).
pub fn opens_the_shop(cookie: &str, now_ms: i64) -> bool {
    let mut parts = cookie.split('.');
    match (parts.next(), parts.next().map(str::parse::<i64>)) {
        (Some("v2p"), _) => false,
        (Some("v2"), Some(Ok(until))) => until > now_ms,
        _ => !cookie.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGAN: &str = "v2.1.logan.desk.aa";
    const CODY: &str = "v2.1.cody.desk.bb";

    fn seen(watch: &GateWatch, cookie: &str) -> Seen {
        Seen {
            epoch: watch.epoch(),
            cookie: Some(cookie.to_string()).filter(|c| !c.is_empty()),
            on_shop: true,
            session_person: "logan".into(),
            ..Default::default()
        }
    }

    fn locked(watch: &GateWatch, cookie: &str) -> Seen {
        Seen { locked: true, locks: 1, ..seen(watch, cookie) }
    }

    fn signed_in(cookie: &str, unlock: bool) -> Step {
        Step::SignedIn { cookie: cookie.into(), unlock }
    }

    /// Signed in, then `looks` looks at an empty cookie store.
    fn gone(ends: Option<i64>, now_ms: i64, looks: u32) -> Step {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let cookie = "v2.9000000.logan.desk.aa";
        let there = Seen { has_session: true, cookie_ends: ends, ..seen(&w, cookie) };
        assert_eq!(w.next(&there, now), Step::None);
        let empty = Seen { has_session: true, jar_empty: true, now_ms, ..seen(&w, "") };
        let mut last = Step::None;
        for _ in 0..looks {
            last = w.next(&empty, now);
        }
        last
    }

    #[test]
    fn a_page_that_drops_its_cookie_locks_the_desk() {
        assert_eq!(gone(None, 1_000_000, 1), Step::None);
        assert_eq!(gone(None, 1_000_000, 2), Step::PageLocked);
        assert_eq!(gone(Some(9000), 1_000_000, 2), Step::PageLocked);
        // Only once.
        assert_eq!(gone(None, 1_000_000, 3), Step::None);
    }

    #[test]
    fn a_cookie_that_ran_out_is_a_lock_only_at_the_end_of_the_day() {
        assert_eq!(gone(Some(2000), 2_000_000, 2), Step::Renew);
        assert_eq!(gone(Some(9000), 9_000_000, 2), Step::PageLocked);
    }

    #[test]
    fn our_own_changes_are_not_a_lock() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let there = Seen { has_session: true, ..seen(&w, LOGAN) };
        w.next(&there, now);
        w.begin_store();
        let empty = Seen { has_session: true, jar_empty: true, ..seen(&w, "") };
        for _ in 0..3 {
            assert_eq!(w.next(&empty, now), Step::None);
        }
        w.end_store(false);
        w.cleared(1, Vec::new());
        let empty = Seen { has_session: true, jar_empty: true, ..seen(&w, "") };
        for _ in 0..3 {
            assert_eq!(w.next(&empty, now), Step::None);
        }
    }

    #[test]
    fn a_pin_sign_in_gives_the_desk_a_session_once() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let s = seen(&w, "");
        assert_eq!(w.next(&s, now), Step::None);
        let s = Seen { on_unlock: true, ..seen(&w, LOGAN) };
        assert_eq!(w.next(&s, now), Step::None);
        let s = seen(&w, LOGAN);
        assert_eq!(w.next(&s, now), signed_in(LOGAN, false));
        let s = Seen { has_session: true, ..seen(&w, LOGAN) };
        assert_eq!(w.next(&s, now), Step::None);
    }

    #[test]
    fn the_same_person_can_unlock_with_the_same_cookie() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), Step::ClearCookie);
        w.cleared(1, vec![]);
        let s = locked(&w, "");
        assert_eq!(w.next(&s, now), Step::None);
        // Still on /unlock: not done yet.
        let s = Seen { on_unlock: true, ..locked(&w, LOGAN) };
        assert_eq!(w.next(&s, now), Step::None);
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), signed_in(LOGAN, true));
    }

    #[test]
    fn a_cookie_that_could_not_be_deleted_does_not_end_the_lock() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        w.cleared(1, vec![LOGAN.into()]);
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), Step::None);
        let s = Seen { on_unlock: true, ..locked(&w, LOGAN) };
        assert_eq!(w.next(&s, now), Step::ClearCookie);
        let s = locked(&w, CODY);
        assert_eq!(w.next(&s, now), signed_in(CODY, true));
    }

    #[test]
    fn a_second_lock_needs_a_second_sign_in() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        w.cleared(1, vec![]);
        let s = Seen { locks: 2, ..locked(&w, LOGAN) };
        assert_eq!(w.next(&s, now), Step::ClearCookie);
        // Opened in between.
        let s = Seen { has_session: true, ..seen(&w, LOGAN) };
        w.next(&s, now);
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), Step::ClearCookie);
    }

    #[test]
    fn a_cookie_stored_by_this_program_does_not_end_a_lock() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        w.cleared(1, vec![]);
        w.begin_store();
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), Step::None);
        w.end_store(true);
        assert_eq!(w.next(&s, now), Step::None);
        let s = locked(&w, LOGAN);
        assert_eq!(w.next(&s, now), Step::ClearCookie);
        // Read before the clear, judged after it.
        w.cleared(1, vec![]);
        assert_eq!(w.next(&s, now), Step::None);
    }

    #[test]
    fn a_refused_cookie_is_not_asked_about_all_the_time() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let at = |n| now + Duration::from_secs(n);
        let s = seen(&w, LOGAN);
        w.failed(LOGAN, false, now);
        assert_eq!(w.next(&s, at(1)), Step::None);
        assert_eq!(w.next(&s, at(5)), signed_in(LOGAN, false));
        w.failed(LOGAN, false, at(5));
        assert_eq!(w.next(&s, at(14)), Step::None);
        assert_eq!(w.next(&s, at(15)), signed_in(LOGAN, false));
        w.failed(LOGAN, true, at(15));
        assert_eq!(w.next(&s, at(900)), Step::None);
        // Another sign-in is asked about at once.
        let s = seen(&w, CODY);
        assert_eq!(w.next(&s, at(16)), signed_in(CODY, false));
    }

    #[test]
    fn another_person_gets_their_own_session() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        for (cookie, step) in [
            (LOGAN, Step::None),
            (CODY, signed_in(CODY, false)),
            ("something-else", Step::None),
        ] {
            let s = Seen { has_session: true, ..seen(&w, cookie) };
            assert_eq!(w.next(&s, now), step);
        }
    }

    #[test]
    fn a_possible_lock_in_a_widget_is_waited_for() {
        let mut w = GateWatch::default();
        let s = Seen { lock_pending: true, ..seen(&w, LOGAN) };
        assert_eq!(w.next(&s, Instant::now()), Step::None);
    }

    #[test]
    fn the_unlock_page_is_left_but_not_in_a_loop() {
        let mut w = GateWatch::default();
        let now = Instant::now();
        let at = |n| now + Duration::from_secs(n);
        let s = Seen { on_unlock: true, has_session: true, ..seen(&w, "") };
        assert_eq!(w.next(&s, now), Step::LeaveUnlock);
        assert_eq!(w.next(&s, at(1)), Step::None);
        assert_eq!(w.next(&s, at(4)), Step::LeaveUnlock);
        assert_eq!(w.next(&s, at(9)), Step::None);
        assert_eq!(w.next(&s, at(12)), Step::LeaveUnlock);
    }

    #[test]
    fn unfinished_and_old_sign_ins_do_not_count() {
        assert!(opens_the_shop("v2.2000.logan.desk.aa", 1000));
        assert!(!opens_the_shop("v2.500.logan.desk.aa", 1000));
        assert!(!opens_the_shop("v2p.2000.logan.desk.aa", 1000));
        assert!(!opens_the_shop("", 1000));
        assert!(opens_the_shop("v3-something", 1000));
    }
}
