//! The lockout rule, without a clock or a store: wrong passwords per
//! counter, and until when a counter stays locked. The caller passes the
//! time and the sign-in rules, so the rule is tested at fixed instants.
//! The counters live in memory while the server runs, and every change is
//! written to the store next to the sign-in rules (`lockout_store`), so a
//! restart or a deploy forgives no lockout. Counters arrive canonical (the
//! caller lowercases them).

use super::Policy;
use chrono::{DateTime, Duration, Utc};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How long a permanent lockout is recorded for: nobody's lock outlives
/// the century, and an admin's enable clears it anyway.
pub(super) const PERMANENT_YEARS: i64 = 100;
/// Maximum number of per-IP `signup:` failure counters tracked at once.
pub(super) const MAX_SIGNUP_COUNTERS: usize = 4096;

/// Wrong passwords on one counter: how many, since when, and until when
/// the counter stays locked, if it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Failures {
    pub(super) n: u32,
    pub(super) first: DateTime<Utc>,
    pub(super) until: Option<DateTime<Utc>>,
}

/// The counters behind their lock. A panic while it was held cannot leave
/// a counter half-written (each change is one map operation), so a
/// poisoned lock is taken as it stands rather than failing every sign-in.
pub(super) fn counters(m: &Mutex<Lockout>) -> MutexGuard<'_, Lockout> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every counter's failures, and which changed since they were last
/// written to the store.
#[derive(Default, Debug)]
pub(super) struct Lockout {
    failures: BTreeMap<String, Failures>,
    changed: BTreeSet<String>,
}

impl Lockout {
    /// A counter as the store kept it, read back at start.
    pub(super) fn restore(&mut self, counter: String, f: Failures) {
        self.failures.insert(counter, f);
    }

    /// Each counter changed since the last call, with its failures now, or
    /// None when it was forgotten.
    pub(super) fn take_changed(&mut self) -> Vec<(String, Option<Failures>)> {
        std::mem::take(&mut self.changed).into_iter().map(|c| (c.clone(), self.failures.get(&c).copied())).collect()
    }

    /// Mark counters changed again: their write to the store failed.
    pub(super) fn mark(&mut self, counters: impl IntoIterator<Item = String>) {
        self.changed.extend(counters);
    }

    fn remove(&mut self, counter: &str) {
        if self.failures.remove(counter).is_some() {
            self.changed.insert(counter.to_string());
        }
    }

    /// Until when `counter` may not try another password at `now`. A
    /// lapsed lock, or failures gone quiet past the longest wait, forgives
    /// the counter. With the lockout off, nothing is locked.
    pub(super) fn locked(&mut self, counter: &str, now: DateTime<Utc>, p: &Policy) -> Option<DateTime<Utc>> {
        if !p.lockout_enabled {
            return None;
        }
        let horizon = Duration::minutes(p.lockout_max_wait_minutes.max(1));
        let r = self.failures.get(counter).copied()?;
        if r.until.is_some_and(|u| now < u) {
            return r.until;
        }
        if r.until.is_some() || now - r.first > horizon {
            self.remove(counter);
        }
        None
    }

    /// Count a wrong password at `now`. Past the threshold each failure
    /// holds the counter until now plus the first wait (or the live lock
    /// plus it), capped at the first failure plus the longest wait — or
    /// out the century, when a lockout is permanent. With the lockout
    /// off, nothing is counted.
    pub(super) fn failed(&mut self, counter: &str, now: DateTime<Utc>, p: &Policy) {
        if !p.lockout_enabled {
            return;
        }
        let wait = Duration::minutes(p.lockout_wait_minutes.max(1));
        let max_wait = Duration::minutes(p.lockout_max_wait_minutes.max(1)).max(wait);
        if let Some(r) = self.failures.get(counter).copied() {
            if r.until.is_some_and(|u| now >= u) || (r.until.is_none() && now - r.first > max_wait) {
                self.remove(counter);
            }
        }
        if counter.starts_with("signup:") && !self.failures.contains_key(counter) {
            let expired: Vec<String> = self
                .failures
                .iter()
                .filter(|(k, r)| k.starts_with("signup:") && (r.until.is_some_and(|u| now >= u) || (r.until.is_none() && now - r.first > max_wait)))
                .map(|(k, _)| k.clone())
                .collect();
            for k in expired {
                self.remove(&k);
            }
            while self.failures.keys().filter(|k| k.starts_with("signup:")).count() >= MAX_SIGNUP_COUNTERS {
                let Some(oldest) = self.failures.iter().filter(|(k, _)| k.starts_with("signup:")).min_by_key(|(_, r)| (r.until.is_some(), r.first)).map(|(k, _)| k.clone()) else {
                    break;
                };
                self.remove(&oldest);
            }
        }
        self.changed.insert(counter.to_string());
        let e = self.failures.entry(counter.to_string()).or_insert(Failures { n: 0, first: now, until: None });
        e.n += 1;
        if e.n >= p.lockout_failures.max(1) as u32 {
            if p.lockout_permanent {
                e.until = Some(e.first + Duration::days(365 * PERMANENT_YEARS));
            } else if let Some(u) = e.until.filter(|u| *u > now) {
                e.until = Some((u + wait).min((e.first + max_wait).max(u)));
            } else {
                let until = now + wait;
                if e.first + max_wait < until {
                    e.first = now;
                }
                e.until = Some(until);
            }
        }
    }

    /// Reserve an in-flight attempt before async verification so concurrent guesses
    /// cannot race past `lockout_failures`. Returns `Ok(previous_until)` when allowed,
    /// or `Err(locked_until)` if already locked.
    pub(super) fn begin_attempt(&mut self, counter: &str, now: DateTime<Utc>, p: &Policy) -> std::result::Result<Option<DateTime<Utc>>, DateTime<Utc>> {
        if !p.lockout_enabled {
            return Ok(None);
        }
        if let Some(until) = self.locked(counter, now, p) {
            self.failed(counter, now, p);
            return Err(self.locked(counter, now, p).unwrap_or(until));
        }
        let prev_until = self.failures.get(counter).and_then(|f| f.until);
        self.failed(counter, now, p);
        Ok(prev_until)
    }

    /// A right password: the counter starts over.
    pub(super) fn succeeded(&mut self, counter: &str) {
        self.remove(counter);
    }

    /// Take back one counted attempt, whose answer said nothing about the
    /// password, clearing any lockout that came solely from this attempt.
    pub(super) fn forgive(&mut self, counter: &str, prev_until: Option<DateTime<Utc>>, p: &Policy) {
        if let Some(e) = self.failures.get_mut(counter) {
            e.n = e.n.saturating_sub(1);
            if e.n == 0 {
                self.remove(counter);
            } else {
                if e.n < p.lockout_failures.max(1) as u32 {
                    e.until = None;
                } else if let Some(pu) = prev_until {
                    if e.until.is_some_and(|eu| eu > pu) {
                        e.until = Some(pu);
                    }
                }
                self.changed.insert(counter.to_string());
            }
        }
    }

    /// Forget `counter` whole, locked or not.
    pub(super) fn clear(&mut self, counter: &str) {
        self.remove(counter);
    }

    /// How many failures `counter` holds.
    #[cfg(test)]
    pub(super) fn count(&self, counter: &str) -> u32 {
        self.failures.get(counter).map_or(0, |f| f.n)
    }

    /// Forget every counter.
    #[cfg(test)]
    pub(super) fn clear_all(&mut self) {
        let all: Vec<String> = self.failures.keys().cloned().collect();
        all.iter().for_each(|c| self.remove(c));
    }

    /// Move a counter's lock to end at `until`, to test its lapse.
    #[cfg(test)]
    pub(super) fn set_until(&mut self, counter: &str, until: DateTime<Utc>) {
        if let Some(e) = self.failures.get_mut(counter) {
            e.until = Some(until);
            self.changed.insert(counter.to_string());
        }
    }

    #[cfg(test)]
    fn get(&self, counter: &str) -> Option<Failures> {
        self.failures.get(counter).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "net:ada";

    fn rules(failures: i64, wait: i64, max_wait: i64) -> Policy {
        Policy {
            code_required: false,
            idle_minutes: 30,
            max_hours: 24,
            lockout_enabled: true,
            lockout_failures: failures,
            lockout_wait_minutes: wait,
            lockout_max_wait_minutes: max_wait,
            lockout_permanent: false,
        }
    }

    fn t0() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn mins(m: i64) -> Duration {
        Duration::minutes(m)
    }

    #[test]
    fn the_threshold_locks_for_the_first_wait() {
        let p = rules(3, 5, 15);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        l.failed(C, t0() + mins(1), &p);
        assert_eq!(l.locked(C, t0() + mins(1), &p), None, "two of three locked");
        l.failed(C, t0() + mins(2), &p);
        assert_eq!(l.locked(C, t0() + mins(2), &p), Some(t0() + mins(7)), "the third did not lock for the first wait");
        assert_eq!(l.locked(C, t0() + mins(6), &p), Some(t0() + mins(7)), "the lock ended early");
    }

    #[test]
    fn failing_while_locked_extends_up_to_the_longest_wait_from_the_first() {
        let p = rules(2, 5, 12);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        l.failed(C, t0(), &p);
        assert_eq!(l.locked(C, t0(), &p), Some(t0() + mins(5)));
        // A locked attempt counts: the lock grows from its own end.
        l.failed(C, t0() + mins(1), &p);
        assert_eq!(l.locked(C, t0() + mins(1), &p), Some(t0() + mins(10)), "a locked attempt did not extend from the lock's end");
        l.failed(C, t0() + mins(2), &p);
        assert_eq!(l.locked(C, t0() + mins(2), &p), Some(t0() + mins(12)), "the lock passed the first failure plus the longest wait");
    }

    #[test]
    fn a_lapsed_lock_forgives_the_counter_and_waiting_never_extends() {
        let p = rules(2, 5, 15);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        l.failed(C, t0(), &p);
        assert_eq!(l.locked(C, t0() + mins(5), &p), None, "the lock held at its end");
        assert_eq!(l.count(C), 0, "the lapsed lock kept its count");
        l.failed(C, t0() + mins(6), &p);
        assert_eq!(l.locked(C, t0() + mins(6), &p), None, "one failure after a lapse locked again");
    }

    #[test]
    fn quiet_failures_are_forgiven_past_the_longest_wait_only() {
        let p = rules(3, 5, 15);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        assert_eq!(l.locked(C, t0() + mins(15), &p), None);
        assert_eq!(l.count(C), 1, "failures inside the longest wait were forgiven");
        assert_eq!(l.locked(C, t0() + mins(15) + Duration::seconds(1), &p), None);
        assert_eq!(l.count(C), 0, "failures quiet past the longest wait were kept");
    }

    #[test]
    fn a_permanent_lock_holds_out_the_century_from_the_first_failure() {
        let mut p = rules(1, 5, 15);
        p.lockout_permanent = true;
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        let until = t0() + Duration::days(365 * PERMANENT_YEARS);
        assert_eq!(l.locked(C, t0() + Duration::days(365 * 50), &p), Some(until), "the permanent lock ended");
        l.clear(C);
        assert_eq!(l.locked(C, t0(), &p), None, "clearing left the permanent lock");
    }

    #[test]
    fn with_the_lockout_off_nothing_counts_or_locks() {
        let on = rules(1, 5, 15);
        let mut off = on;
        off.lockout_enabled = false;
        let mut l = Lockout::default();
        l.failed(C, t0(), &off);
        assert_eq!(l.count(C), 0, "a failure counted with the lockout off");
        l.failed(C, t0(), &on);
        assert_eq!(l.locked(C, t0(), &off), None, "a lock held with the lockout off");
        assert!(l.get(C).is_some(), "turning the lockout off erased the counter");
    }

    #[test]
    fn forgive_takes_back_one_and_success_starts_over() {
        let p = rules(3, 5, 15);
        let mut l = Lockout::default();
        l.forgive(C, None, &p);
        assert_eq!(l.count(C), 0, "forgiving nothing made a counter");
        l.failed(C, t0(), &p);
        l.failed(C, t0(), &p);
        l.forgive(C, None, &p);
        assert_eq!(l.count(C), 1);
        l.forgive(C, None, &p);
        l.forgive(C, None, &p);
        assert_eq!(l.count(C), 0, "forgiving went below zero");
        l.failed(C, t0(), &p);
        l.succeeded(C);
        assert!(l.get(C).is_none(), "success kept the counter");
    }

    #[test]
    fn counters_are_apart_and_zero_rules_mean_one() {
        let p = rules(0, 0, 0);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        assert_eq!(l.locked(C, t0(), &p), Some(t0() + mins(1)), "zero failures or minutes did not read as one");
        assert_eq!(l.locked("local:ada", t0(), &p), None, "one counter's lock held another");
    }

    #[test]
    fn a_poisoned_lock_still_counts() {
        let m = Mutex::new(Lockout::default());
        let _ = std::panic::catch_unwind(|| {
            let _held = m.lock().unwrap();
            panic!("a panic while the counters are held");
        });
        assert!(m.is_poisoned());
        let p = rules(1, 5, 15);
        counters(&m).failed(C, t0(), &p);
        assert_eq!(counters(&m).locked(C, t0(), &p), Some(t0() + mins(5)), "a poisoned lock stopped counting");
    }

    #[test]
    fn forgive_clears_or_restores_until_including_permanent_lock() {
        let p = rules(1, 5, 15);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        let prev = l.locked(C, t0(), &p);
        assert_eq!(prev, Some(t0() + mins(5)));
        l.failed(C, t0(), &p);
        assert_eq!(l.locked(C, t0(), &p), Some(t0() + mins(10)));
        l.forgive(C, prev, &p);
        assert_eq!(l.locked(C, t0(), &p), prev, "forgive must restore previous lock until");
        l.forgive(C, None, &p);
        assert_eq!(l.locked(C, t0(), &p), None, "forgive back to unlocked must clear until");

        let mut perm = rules(1, 5, 15);
        perm.lockout_permanent = true;
        let mut lp = Lockout::default();
        lp.failed(C, t0(), &perm);
        assert!(lp.locked(C, t0(), &perm).is_some());
        lp.forgive(C, None, &perm);
        assert_eq!(lp.locked(C, t0(), &perm), None, "forgive must clear permanent lock until");
        assert_eq!(lp.count(C), 0);
    }

    #[test]
    fn slow_pre_threshold_failures_keep_full_initial_lock_wait() {
        let p = rules(2, 5, 15);
        let mut l = Lockout::default();
        l.failed(C, t0(), &p);
        let t1 = t0() + mins(4);
        l.failed(C, t1, &p);
        assert_eq!(l.locked(C, t1, &p), Some(t1 + mins(5)));
    }

    #[test]
    fn signup_counters_are_bounded_to_max_signup_counters() {
        let p = rules(3, 5, 15);
        let mut l = Lockout::default();
        for i in 0..=MAX_SIGNUP_COUNTERS + 25 {
            l.failed(&format!("signup:{i}"), t0(), &p);
        }
        let kept = (0..=MAX_SIGNUP_COUNTERS + 25).filter(|i| l.get(&format!("signup:{i}")).is_some()).count();
        assert!(kept <= MAX_SIGNUP_COUNTERS, "kept {kept} > {MAX_SIGNUP_COUNTERS}");
        assert!(l.get(&format!("signup:{}", MAX_SIGNUP_COUNTERS + 25)).is_some());
    }

    #[test]
    fn forgive_prev_until_none_keeps_lock_when_still_over_threshold() {
        let p = rules(2, 5, 15);
        let mut l = Lockout::default();
        // Two concurrent failures pushed failures to 3 (now >= threshold 2).
        l.failed(C, t0(), &p);
        l.failed(C, t0(), &p);
        let first_lock = l.locked(C, t0(), &p);
        assert_eq!(first_lock, Some(t0() + mins(5)));
        l.failed(C, t0(), &p);
        // Forgiving an attempt whose own prev_until was None must keep the lock.
        l.forgive(C, None, &p);
        assert_eq!(l.count(C), 2);
        assert!(l.locked(C, t0(), &p).is_some(), "forgive with prev_until=None cleared active lock");
    }
}
