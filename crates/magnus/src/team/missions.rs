//! The reader of the retired mission events (`team_mission`), kept because
//! event kinds are never deleted (2026-11-27-retire-missions-from-projects).
//! Nothing starts a mission now. What the old events still matter for:
//! whose words each one holds, so erasing a person reaches them
//! (`content_owner`, `copies`); the workspace they go with; and two profile
//! choices recorded under this kind, a person's avatar (still written, by
//! `profiles`) and the apps they hid (no longer written).

use crate::events::{ProfileAvatar, TeamMissionEvent};
use std::collections::{BTreeMap, BTreeSet};

/// Who an open-web lane's release was credited to before 2026-11-22: no
/// one, so erasing the person who asked for it missed what it posted.
pub(crate) const OPEN_WEB_CREDIT: &str = "open_web";

/// Content rows an older release gave to `open_web` are the requester's of
/// the mission they answered: the release itself, and the room message it
/// posted (the same text, in the same workspace, after it). Run after
/// `log::CONTENT_OWNERS`, which gives such rows to `open_web` again.
pub const OPEN_WEB_OWNERS: &str = "UPDATE public.content c SET person = s.body->>'requester'
    FROM public.events e, public.events s
    WHERE c.seq = e.seq AND c.person = 'open_web' AND e.kind = 'team_mission' AND e.body->>'change' = 'lane_released'
      AND s.kind = 'team_mission' AND s.body->>'change' = 'started' AND s.body->>'mission' = e.body->>'mission';
UPDATE public.content c SET person = o.person FROM (
    SELECT m.seq, (SELECT s.body->>'requester' FROM public.events r JOIN public.content rc ON rc.seq = r.seq
            JOIN public.events s ON s.kind = 'team_mission' AND s.body->>'change' = 'started' AND s.body->>'mission' = r.body->>'mission'
        WHERE r.kind = 'team_mission' AND r.body->>'change' = 'lane_released' AND r.body->>'released_by' = 'open_web'
            AND r.body->>'workspace' = m.body->>'workspace' AND r.seq < m.seq AND rc.body->>'contribution' = mc.body->'message'->>'text'
        ORDER BY r.seq DESC LIMIT 1) AS person
    FROM public.events m JOIN public.content mc ON mc.seq = m.seq
    WHERE m.kind = 'team' AND m.body->>'change' = 'message' AND mc.person = 'open_web' AND mc.body->'message'->>'sender' = 'agent:open_web'
) o WHERE c.seq = o.seq AND o.person IS NOT NULL;";

/// An old lane, as far as its words are anyone's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lane {
    pub id: String,
    pub owner: Option<String>,
    pub objective: String,
    pub child_task: Option<String>,
    pub released_by: Option<String>,
}

/// An old mission: who asked for it, where, and its lanes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mission {
    pub id: String,
    pub workspace: String,
    pub requester: String,
    pub lanes: BTreeMap<String, Lane>,
}

#[derive(Clone, Debug, Default)]
pub struct MissionLedger {
    pub(super) missions: BTreeMap<String, Mission>,
    /// The events that hold a mission's words, and which (`copies`).
    pub(super) rows: BTreeMap<i64, (String, super::copies::Words)>,
    /// Per-person display avatar (`Default | Preset | Photo`).
    avatars: BTreeMap<String, ProfileAvatar>,
    /// Personal apps a person hid from what their project sees.
    hidden_apps: BTreeMap<String, BTreeSet<String>>,
}

impl crate::forget::Forget for MissionLedger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        let p = who.person.as_str();
        self.avatars.retain(|person, _| person != p);
        self.hidden_apps.retain(|person, _| person != p);
        // A release credited to `open_web` (before 2026-11-22) is its requester's.
        let credited = |by: &str, requester: &str| by == p || (by == OPEN_WEB_CREDIT && requester == p);
        for m in self.missions.values_mut() {
            // A mission's objectives are its requester's words
            // (`content_owner`), wherever the log kept them.
            let asked = m.requester == p;
            for lane in m.lanes.values_mut() {
                if asked {
                    lane.objective.clear();
                }
                if lane.released_by.as_deref().is_some_and(|by| credited(by, &m.requester)) {
                    lane.released_by = None;
                }
            }
        }
    }
}

impl MissionLedger {
    pub fn apply(&mut self, ev: &TeamMissionEvent) {
        match ev {
            TeamMissionEvent::Started { workspace, mission, requester, .. } => {
                let m = Mission { id: mission.clone(), workspace: workspace.clone(), requester: requester.clone(), lanes: BTreeMap::new() };
                self.missions.insert(mission.clone(), m);
            }
            TeamMissionEvent::LaneDispatched { mission, lane, target_member, objective, child_task, .. } => {
                if let Some(m) = self.missions.get_mut(mission) {
                    let l = Lane { id: lane.clone(), owner: target_member.clone(), objective: objective.clone(), child_task: child_task.clone(), released_by: None };
                    m.lanes.insert(lane.clone(), l);
                }
            }
            TeamMissionEvent::LaneReleased { mission, lane, released_by, .. } => {
                // A lane was released once: a second release (two at once) changed nothing.
                if let Some(l) = self.missions.get_mut(mission).and_then(|m| m.lanes.get_mut(lane)).filter(|l| l.released_by.is_none()) {
                    l.released_by = Some(released_by.clone());
                }
            }
            TeamMissionEvent::AvatarSet { person, avatar } => {
                self.avatars.insert(person.clone(), avatar.clone());
            }
            TeamMissionEvent::AppVisibilitySet { person, app, hidden } => {
                let set = self.hidden_apps.entry(person.clone()).or_default();
                if *hidden {
                    set.insert(app.clone());
                } else {
                    set.remove(app);
                }
            }
            TeamMissionEvent::LaneDraftReady { .. }
            | TeamMissionEvent::LaneFailed { .. }
            | TeamMissionEvent::DeliverableUpdated { .. }
            | TeamMissionEvent::StandingReleaseSet { .. } => {}
        }
    }

    pub fn mission(&self, id: &str) -> Option<&Mission> {
        self.missions.get(id)
    }

    /// Whose a mission event's words are: the goal, the objectives and the
    /// deliverable the requester's; a draft its lane's owner's; a
    /// contribution its releaser's. Erasing that person deletes them.
    pub fn content_owner(&self, ev: &TeamMissionEvent) -> Option<String> {
        let requester = |m: &str| self.missions.get(m).map(|m| m.requester.clone());
        match ev {
            TeamMissionEvent::Started { requester, .. } => Some(requester.clone()),
            TeamMissionEvent::LaneDispatched { mission, .. } | TeamMissionEvent::DeliverableUpdated { mission, .. } => requester(mission),
            TeamMissionEvent::LaneDraftReady { owner, .. } => Some(owner.clone()),
            // Before 2026-11-22 an open-web lane's release was credited to
            // `open_web`, no one: it is its requester's.
            TeamMissionEvent::LaneReleased { mission, released_by, .. } if released_by == OPEN_WEB_CREDIT => requester(mission),
            TeamMissionEvent::LaneReleased { released_by, .. } => Some(released_by.clone()),
            _ => None,
        }
    }

    /// A deleted workspace's missions go with it.
    pub fn drop_workspace(&mut self, workspace: &str) {
        self.missions.retain(|_, m| m.workspace != workspace);
        let missions = &self.missions;
        self.rows.retain(|_, (m, _)| missions.contains_key(m));
    }

    pub fn avatar_of(&self, person: &str) -> ProfileAvatar {
        self.avatars.get(person).cloned().unwrap_or_default()
    }

    pub fn is_app_hidden(&self, person: &str, app: &str) -> bool {
        self.hidden_apps.get(person).is_some_and(|s| s.contains(app))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::LaneKind;

    fn started() -> TeamMissionEvent {
        TeamMissionEvent::Started { workspace: "ws1".into(), room: "q3".into(), mission: "m1".into(), goal: "g".into(), requester: "alice".into(), leader_run: None }
    }

    fn dispatched(owner: Option<&str>) -> TeamMissionEvent {
        TeamMissionEvent::LaneDispatched {
            workspace: "ws1".into(),
            mission: "m1".into(),
            lane: "l".into(),
            kind: if owner.is_some() { LaneKind::MemberAgent } else { LaneKind::OpenWeb },
            target_member: owner.map(String::from),
            objective: "o".into(),
            scope: String::new(),
            auto_release: false,
            child_task: Some("t_bob".into()),
            child_run: None,
            thread: None,
            routine: None,
        }
    }

    fn released(by: &str) -> TeamMissionEvent {
        TeamMissionEvent::LaneReleased { workspace: "ws1".into(), mission: "m1".into(), lane: "l".into(), contribution: "c".into(), released_by: by.into() }
    }

    /// Each old mission event's words are someone's, so erasing them reaches
    /// them; a deleted workspace takes its missions.
    #[test]
    fn mission_words_have_owners_and_go_with_their_workspace() {
        let mut ledger = MissionLedger::default();
        assert_eq!(ledger.content_owner(&started()).as_deref(), Some("alice"));
        ledger.apply(&started());
        assert_eq!(ledger.content_owner(&dispatched(Some("bob"))).as_deref(), Some("alice"), "the objective is the requester's words");
        ledger.apply(&dispatched(Some("bob")));
        let draft = TeamMissionEvent::LaneDraftReady {
            workspace: "ws1".into(),
            mission: "m1".into(),
            lane: "l".into(),
            owner: "bob".into(),
            draft: "d".into(),
            scrub_flagged: false,
            held_because: None,
        };
        assert_eq!(ledger.content_owner(&draft).as_deref(), Some("bob"));
        ledger.apply(&released("bob"));
        ledger.apply(&released("carol"));
        assert_eq!(ledger.mission("m1").and_then(|m| m.lanes["l"].released_by.as_deref()), Some("bob"), "a lane released twice");
        ledger.drop_workspace("ws1");
        assert!(ledger.mission("m1").is_none());
    }

    /// An open-web lane's release, credited to `open_web` before, is its
    /// requester's: whose its words are, and erased with them.
    #[test]
    fn an_open_web_release_is_its_requesters() {
        let mut ledger = MissionLedger::default();
        ledger.apply(&started());
        ledger.apply(&dispatched(None));
        let old = released(OPEN_WEB_CREDIT);
        assert_eq!(ledger.content_owner(&old).as_deref(), Some("alice"), "an old open-web release is no one's");
        ledger.apply(&old);
        crate::forget::Forget::forget(&mut ledger, &crate::forget::Erased { person: "alice".into(), ..Default::default() });
        let l = &ledger.mission("m1").unwrap().lanes["l"];
        assert_eq!((l.released_by.as_deref(), l.objective.as_str()), (None, ""), "erasing the requester left the open-web release");
    }

    #[test]
    fn profile_choices_roundtrip() {
        let mut ledger = MissionLedger::default();
        ledger.apply(&TeamMissionEvent::AvatarSet { person: "bob".into(), avatar: ProfileAvatar::Preset { id: "emerald".into() } });
        assert_eq!(ledger.avatar_of("bob"), ProfileAvatar::Preset { id: "emerald".into() });
        assert_eq!(ledger.avatar_of("alice"), ProfileAvatar::Default);
        ledger.apply(&TeamMissionEvent::AppVisibilitySet { person: "bob".into(), app: "google-gmail".into(), hidden: true });
        assert!(ledger.is_app_hidden("bob", "google-gmail"));
        assert!(!ledger.is_app_hidden("bob", "github"));
    }
}
