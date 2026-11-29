//! A shared project's monthly spend limit: what the work the project itself
//! pays for (its computers' calls, `spend::allowance::Owner::Workspace`) may
//! spend in a calendar month. A server admin sets it in Admin › Spend. A
//! member's own work in the project is on their own budget. What older
//! releases' team-agent runs spent in the project this month still counts.
use super::Workspace;
use crate::state::State;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

/// The largest monthly limit an admin can set, in dollars: past it, a typo.
pub const MAX_LIMIT_USD: f64 = 1_000_000.0;

/// What the workspace spent in the month `now` is in, from the money ledger
/// (`spend::book`): trashing or erasing never takes it back.
pub fn spent_this_month(s: &State, ws: &str, now: DateTime<Utc>) -> f64 {
    s.spend.book.month(&crate::spend::month::key(now)).filter(|(l, _)| l.workspace == ws).map(|(_, usd)| usd).sum()
}

/// How much more the workspace may spend this month, if it has a limit.
pub fn left_usd(w: &Workspace, spent: f64) -> Option<f64> {
    w.chat.limit_usd.map(|l| (l - spent).max(0.0))
}

/// The workspace's limit and this month's spend, as the client shows them.
pub fn summary(w: &Workspace, spent: f64) -> Value {
    json!({ "spent_usd": spent, "limit_usd": w.chat.limit_usd })
}

/// Why the workspace's own work cannot start, when its limit is spent.
pub fn refusal(w: &Workspace, spent: f64) -> Option<String> {
    (left_usd(w, spent)? <= 0.0).then(|| "This shared project has reached its spend limit for the month. An admin can raise it.".to_string())
}

#[cfg(test)]
mod tests {
    use super::super::chat::{apply, Chat};
    use super::*;

    fn limited(usd: Option<f64>) -> Workspace {
        let mut w = Workspace::default();
        w.chat.limit_usd = usd;
        w
    }

    #[test]
    fn no_limit_leaves_work_unlimited() {
        assert_eq!(left_usd(&limited(None), 500.0), None);
        assert_eq!(refusal(&limited(None), 500.0), None);
    }

    #[test]
    fn a_spent_limit_refuses() {
        assert_eq!(left_usd(&limited(Some(100.0)), 40.0), Some(60.0));
        assert_eq!(refusal(&limited(Some(100.0)), 40.0), None);
        assert!(refusal(&limited(Some(100.0)), 100.5).is_some_and(|why| why.contains("spend limit")));
        assert_eq!(left_usd(&limited(Some(100.0)), 120.0), Some(0.0), "an overrun reads as nothing left");
    }

    /// A channel's limit an older release recorded bounded only team-agent
    /// runs, which never run now: it reads as nothing.
    #[test]
    fn a_limit_is_set_and_lifted_and_a_channels_reads_as_nothing() {
        let mut w = Workspace::default();
        apply(&mut w, &Chat::SpendLimit { channel: None, usd: Some(50.0) });
        apply(&mut w, &Chat::SpendLimit { channel: Some("c".into()), usd: Some(10.0) });
        assert_eq!(w.chat.limit_usd, Some(50.0));
        apply(&mut w, &Chat::SpendLimit { channel: None, usd: None });
        assert_eq!(w.chat.limit_usd, None);
    }
}
