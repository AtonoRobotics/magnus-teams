//! Who is here and who is typing. These are moments, not history, so they
//! live in memory only and are never written to the log.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Someone seen this recently is shown as here.
const ONLINE_WINDOW_SECS: u64 = 90;
/// A typing signal shows this long unless renewed.
const TYPING_SHOWN_SECS: u64 = 6;
/// Maximum rooms tracked in memory at once.
const MAX_PRESENCE_ROOMS: usize = 1024;
/// Maximum people tracked per room at once.
const MAX_PRESENCE_PEOPLE_PER_ROOM: usize = 1024;
const ONLINE_WINDOW: Duration = Duration::from_secs(ONLINE_WINDOW_SECS);
const TYPING_SHOWN: Duration = Duration::from_secs(TYPING_SHOWN_SECS);

#[derive(Default)]
struct Live {
    /// Workspace, then person.
    seen: HashMap<String, HashMap<String, Instant>>,
    /// Workspace and channel, then person.
    typing: HashMap<(String, String), HashMap<String, Instant>>,
}

static LIVE: LazyLock<Mutex<Live>> = LazyLock::new(Mutex::default);

fn live() -> MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn prune_and_insert<K: Eq + Hash + Clone>(rooms: &mut HashMap<K, HashMap<String, Instant>>, key: K, person: &str, ttl: Duration, max_rooms: usize, max_people: usize) {
    let now = Instant::now();
    if !rooms.contains_key(&key) && rooms.len() >= max_rooms && max_rooms > 0 {
        rooms.retain(|_, people| {
            people.retain(|_, at| now.saturating_duration_since(*at) < ttl);
            !people.is_empty()
        });
        while rooms.len() >= max_rooms {
            let Some(oldest) = rooms.iter().min_by_key(|(_, people)| people.values().copied().max()).map(|(k, _)| k.clone()) else { break };
            rooms.remove(&oldest);
        }
    }
    let room = rooms.entry(key).or_default();
    if !room.contains_key(person) && room.len() >= max_people && max_people > 0 {
        room.retain(|_, at| now.saturating_duration_since(*at) < ttl);
        while room.len() >= max_people {
            let Some(oldest) = room.iter().min_by_key(|(_, at)| **at).map(|(p, _)| p.clone()) else { break };
            room.remove(&oldest);
        }
    }
    room.insert(person.to_string(), now);
}

pub fn seen(workspace: &str, person: &str) {
    prune_and_insert(&mut live().seen, workspace.to_string(), person, ONLINE_WINDOW, MAX_PRESENCE_ROOMS, MAX_PRESENCE_PEOPLE_PER_ROOM);
}

pub fn online(workspace: &str) -> Vec<String> {
    let mut l = live();
    let Some(people) = l.seen.get_mut(workspace) else { return vec![] };
    people.retain(|_, at| at.elapsed() < ONLINE_WINDOW);
    if people.is_empty() {
        l.seen.remove(workspace);
        return vec![];
    }
    let mut out: Vec<String> = people.keys().cloned().collect();
    out.sort();
    out
}

pub fn typing(workspace: &str, channel: &str, person: &str) {
    prune_and_insert(&mut live().typing, (workspace.to_string(), channel.to_string()), person, TYPING_SHOWN, MAX_PRESENCE_ROOMS, MAX_PRESENCE_PEOPLE_PER_ROOM);
}

/// Stops showing someone as typing: they sent what they wrote.
pub fn sent(workspace: &str, channel: &str, person: &str) {
    let mut l = live();
    let key = (workspace.to_string(), channel.to_string());
    if let Some(people) = l.typing.get_mut(&key) {
        people.remove(person);
        if people.is_empty() {
            l.typing.remove(&key);
        }
    }
}

pub fn typing_in(workspace: &str, channel: &str) -> Vec<String> {
    let mut l = live();
    let key = (workspace.to_string(), channel.to_string());
    let Some(people) = l.typing.get_mut(&key) else { return vec![] };
    people.retain(|_, at| at.elapsed() < TYPING_SHOWN);
    if people.is_empty() {
        l.typing.remove(&key);
        return vec![];
    }
    let mut out: Vec<String> = people.keys().cloned().collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_shows_until_the_message_is_sent() {
        let ws = uuid::Uuid::new_v4().to_string();
        typing(&ws, "c", "bob");
        assert_eq!(typing_in(&ws, "c"), vec!["bob"]);
        assert!(typing_in(&ws, "other").is_empty());
        sent(&ws, "c", "bob");
        assert!(typing_in(&ws, "c").is_empty());
        assert!(!live().typing.contains_key(&(ws, "c".to_string())), "empty room stayed in typing map");
    }

    #[test]
    fn someone_seen_is_online_in_that_workspace_only() {
        let ws = uuid::Uuid::new_v4().to_string();
        seen(&ws, "ada");
        assert_eq!(online(&ws), vec!["ada"]);
        assert!(online("elsewhere-never-used").is_empty());
    }

    #[test]
    fn presence_evicts_rooms_and_people_when_capped() {
        let mut rooms: HashMap<String, HashMap<String, Instant>> = HashMap::new();
        prune_and_insert(&mut rooms, "ws1".into(), "a", ONLINE_WINDOW, 2, 2);
        std::thread::sleep(Duration::from_millis(2));
        prune_and_insert(&mut rooms, "ws1".into(), "b", ONLINE_WINDOW, 2, 2);
        std::thread::sleep(Duration::from_millis(2));
        prune_and_insert(&mut rooms, "ws1".into(), "c", ONLINE_WINDOW, 2, 2);
        assert_eq!(rooms["ws1"].len(), 2);
        assert!(!rooms["ws1"].contains_key("a"));

        std::thread::sleep(Duration::from_millis(2));
        prune_and_insert(&mut rooms, "ws2".into(), "d", ONLINE_WINDOW, 2, 2);
        std::thread::sleep(Duration::from_millis(2));
        prune_and_insert(&mut rooms, "ws3".into(), "e", ONLINE_WINDOW, 2, 2);
        assert_eq!(rooms.len(), 2);
        assert!(!rooms.contains_key("ws1"), "oldest room should be evicted");
    }
}
