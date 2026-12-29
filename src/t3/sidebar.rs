use super::{Favicon, ProjectIcon};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Pinned,
    Active,
    Working,
    Snoozed,
    Settled,
}

use chrono::{DateTime, Utc};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn ts(v: &Value) -> i64 {
    text(v)
        .parse::<DateTime<Utc>>()
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub root: String,
    pub model: Value,
    pub worktree: bool,
    pub scratch: bool,
    pub pinned: bool,
    pub icon: ProjectIcon,
    pub favicon: Option<Arc<Favicon>>,
    pub updated: i64,
}
impl Project {
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.title.to_lowercase().contains(query)
            || self.root.to_lowercase().contains(query)
            || self.scratch && "no project scratch".contains(query)
    }
    pub fn parse(v: &Value) -> Self {
        let title = text(&v["title"]);
        let root = text(&v["workspaceRoot"]);
        let scratch = v["isScratch"] == true
            || title == "No project"
            || root.replace('\\', "/").ends_with("/.t3/scratch");
        let explicit = ProjectIcon::explicit(&v["projectIcon"]);
        let favicon = (!scratch && explicit.is_none() && !root.is_empty()).then(|| {
            Arc::new(Favicon {
                root: root.into(),
                path: text(&v["faviconPath"]).into(),
            })
        });
        Self {
            id: text(&v["id"]).into(),
            title: title.into(),
            root: root.into(),
            model: v["defaultModelSelection"].clone(),
            worktree: v["defaultThreadEnvMode"] == "worktree",
            updated: ts(&v["updatedAt"]),
            scratch,
            pinned: !v["pinnedAt"].is_null(),
            icon: if scratch {
                ProjectIcon::NoProject
            } else {
                explicit.unwrap_or_else(|| ProjectIcon::automatic(title))
            },
            favicon,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub project: String,
    pub worktree: String,
    pub model: String,
    pub model_options: Value,
    pub provider: String,
    pub status: String,
    pub run: String,
    pub active_run: String,
    pub request: String,
    pub request_kind: String,
    pub user_only: bool,
    pub pinned: bool,
    pub settled: bool,
    pub snooze: i64,
    pub group: String,
    pub group_name: String,
    pub parent: String,
    pub child: bool,
    pub created: i64,
    pub updated: i64,
    pub sent: i64,
    pub completed: i64,
    pub error: String,
    pub detached: bool,
    pub pin_key: String,
    pub active_key: String,
    pub active_at: i64,
    pub unsettled_at: i64,
    pub settled_at: i64,
    pub requested: i64,
    pub quiet: bool,
    pub branch: String,
    pub guest: bool,
    pub plan: bool,
    pub started: i64,
    pub user_message: i64,
    pub request_at: i64,
    pub waiting_on_user: bool,
    pub side_chat: bool,
    pub native_child: bool,
    pub app_child: bool,
    pub holding: bool,
    pub monitor_wait: bool,
    pub active_child: bool,
    pub ordinal: usize,
    pub moved_from: String,
    pub continues_as: String,
}
impl Thread {
    pub fn parse(v: &Value) -> Self {
        let req = &v["pendingRuntimeRequest"];
        let child = v["lineage"]["relationshipToParent"] == "subagent"
            || v["lineage"]["sideChat"] == true
            || v["lineage"]["workflowStep"] == true;
        let snoozed = ts(&v["snoozedAt"]);
        let completed = ts(&v["latestRunCompletedAt"]);
        let bad = matches!(text(&v["status"]), "failed" | "error");
        let waits = array(&v["pendingBackgroundTasks"])
            .iter()
            .filter(|task| task["needsUserAction"] == true)
            .map(|task| ts(&task["needsUserActionAt"]))
            .max();
        let question_at = if req["kind"] == "user_input" {
            ts(&req["createdAt"])
        } else {
            0
        }
        .max(waits.unwrap_or(0));
        let wake = (!req.is_null() && req["kind"] != "user_input")
            || ((req["kind"] == "user_input" || waits.is_some())
                && (snoozed == 0 || question_at == 0 || question_at > snoozed))
            || (bad && (snoozed == 0 || completed > snoozed))
            || v["pendingGuestMessageCount"].as_u64().unwrap_or_default() > 0;
        let blocked = bad
            || (v["latestRunPermissionDenied"] == true
                && (completed == 0 || ts(&v["lastVisitedAt"]) < completed));
        let background = array(&v["pendingBackgroundTasks"]);
        let holding = !blocked
            && background.iter().any(|task| {
                task["awaited"] == true
                    || matches!(text(&task["kind"]), "subagent" | "background_task")
            });
        let monitor_wait = v["latestRunBackgroundWake"] == true
            && background.iter().any(|task| {
                task["kind"] == "monitor"
                    && !text(&task["taskId"]).starts_with("pull-request-watch:")
            });
        let status = if !v["activityRunStatus"].is_null() {
            text(&v["activityRunStatus"])
        } else {
            text(&v["status"])
        };
        let id = text(&v["id"]).to_owned();
        Self {
            id,
            title: text(&v["title"]).into(),
            project: text(&v["projectId"]).into(),
            worktree: text(&v["worktreePath"]).into(),
            model: text(&v["modelSelection"]["model"]).into(),
            model_options: v["modelSelection"]["options"].clone(),
            provider: [
                &v["providerInstanceId"],
                &v["runtime"]["providerInstanceId"],
                &v["modelSelection"]["instanceId"],
            ]
            .into_iter()
            .map(text)
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .into(),
            status: status.into(),
            run: text(&v["latestRunId"]).into(),
            active_run: text(&v["activeRunId"]).into(),
            request: if req["kind"] == "auth_refresh" {
                String::new()
            } else if req["id"].is_null() && waits.is_some() {
                format!("wait:{question_at}")
            } else {
                text(&req["id"]).into()
            },
            request_kind: if req["kind"].is_null() && waits.is_some() {
                "user_input".into()
            } else {
                text(&req["kind"]).into()
            },
            request_at: question_at,
            waiting_on_user: waits.is_some(),
            started: ts(&v["latestRunStartedAt"]),
            user_message: ts(&v["latestUserMessageAt"]),
            side_chat: v["lineage"]["sideChat"] == true,
            native_child: child && v["creationSource"] == "provider",
            app_child: v["lineage"]["workflowStep"] != true
                && (v["lineage"]["sideChat"] == true
                    || v["lineage"]["relationshipToParent"] == "subagent"
                        && v["creationSource"] != "provider"),
            holding,
            monitor_wait,
            active_child: v.get("activityRunStatus").map_or(
                matches!(status, "preparing" | "starting" | "running" | "waiting"),
                |a| !a.is_null(),
            ) || req["userOnly"] == true
                || waits.is_some()
                || (req["kind"] != "user_input"
                    && v["runningSubagentCount"].as_u64().unwrap_or_default() > 0),
            moved_from: text(&v["movedFrom"]["threadId"]).into(),
            continues_as: if v["handoff"]["state"] == "departed" {
                text(&v["handoff"]["threadId"]).into()
            } else {
                String::new()
            },
            ordinal: 0,
            user_only: req["userOnly"] == true,
            pinned: !v["pinnedAt"].is_null(),
            settled: v["settledOverride"] == "settled",
            snooze: if wake { 0 } else { ts(&v["snoozedUntil"]) },
            group: text(&v["group"]["id"]).into(),
            group_name: text(&v["group"]["name"]).into(),
            child,
            parent: if child {
                text(&v["lineage"]["parentThreadId"]).into()
            } else {
                String::new()
            },
            created: ts(&v["createdAt"]),
            updated: ts(&v["updatedAt"]),
            completed,
            sent: ts(v
                .get("latestUserAuthoredMessageAt")
                .unwrap_or(&v["latestRunRequestedAt"])),
            requested: ts(&v["latestRunRequestedAt"]),
            error: text(&v["lastError"]).chars().take(600).collect(),
            detached: !v["movedTo"].is_null()
                || matches!(text(&v["handoff"]["state"]), "departing" | "departed"),
            pin_key: text(&v["pinOrderKey"]).into(),
            active_key: text(&v["activeOrderKey"]).into(),
            active_at: ts(&v["activeOrderAt"]),
            unsettled_at: ts(&v["unsettledAt"]),
            settled_at: ts(&v["settledAt"]),
            quiet: (v["latestRunQuiet"] == true || v["latestRunStopRequested"] == true)
                && status == "completed"
                && req.is_null()
                && waits.is_none(),
            branch: text(&v["branch"]).into(),
            guest: v["pendingGuestMessageCount"].as_u64().unwrap_or_default() > 0,
            plan: v["interactionMode"] == "plan" && v["hasActionableProposedPlan"] == true,
        }
    }
    pub fn can_message(&self) -> bool {
        (!self.child && self.parent.is_empty() || self.app_child && !self.native_child)
            && !self.detached
            && !self.settled
    }
    pub fn busy(&self) -> bool {
        !self.active_run.is_empty()
            || matches!(
                self.status.as_str(),
                "preparing" | "queued" | "starting" | "running" | "waiting"
            )
    }
    pub fn queued_start(&self, now: i64) -> bool {
        matches!(self.status.as_str(), "preparing" | "queued" | "starting")
            || (self.user_message > 0
                && now.abs_diff(self.user_message) <= 120_000
                && self.requested.max(self.started).max(self.completed) < self.user_message)
    }
    fn activity_at(&self) -> i64 {
        let latest = self
            .user_message
            .max(self.requested)
            .max(self.started)
            .max(self.completed);
        if latest > 0 { latest } else { self.updated }
    }
    pub fn state(&self) -> &str {
        if !self.request.is_empty() {
            if self.request_kind == "user_input" {
                "question"
            } else {
                "approval"
            }
        } else if self.busy() || (self.holding || self.monitor_wait) && self.status == "completed" {
            "running"
        } else if self.status == "failed" || self.status == "error" {
            "failed"
        } else if self.status == "completed" || self.status == "idle" && self.completed > 0 {
            "completed"
        } else {
            &self.status
        }
    }
    pub fn stamp(&self) -> String {
        format!(
            "{}:{}",
            self.state(),
            if self.request.is_empty() {
                &self.run
            } else {
                &self.request
            }
        )
    }
    fn base(&self) -> i64 {
        self.created.max(self.unsettled_at)
    }
    fn active_order(&self, working: bool, formed: Option<i64>) -> Option<String> {
        let mut base = self.base();
        if working {
            let returned = self.requested.max(self.completed);
            if let Some(f) = formed {
                base = base.max(returned.min(f));
            }
        }
        if !self.active_key.is_empty() && (!working || self.active_at >= base && self.active_at > 0)
        {
            return Some(if working {
                self.active_key
                    .clone()
                    .max(time_key(self.active_at + 60_000))
            } else {
                self.active_key.clone()
            });
        }
        formed.map(|_| time_key(base))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sidebar {
    pub projects: Vec<Project>,
    pub threads: HashMap<String, Arc<Thread>>,
    pub order: Vec<(Section, String)>,
    pub children: HashMap<String, Vec<String>>,
    pub working: bool,
    pub by_sent: bool,
    pub event_log: String,
    pub sequence: u64,
    pub child_requests: HashSet<String>,
    pub next_ordinal: usize,
}
impl Sidebar {
    pub fn from_value(v: &Value, working: bool, by_sent: bool, now: i64) -> Self {
        let mut s = Self {
            projects: array(&v["projects"])
                .iter()
                .filter(|p| p["archivedAt"].is_null())
                .map(Project::parse)
                .collect(),
            working,
            by_sent,
            event_log: text(&v["eventLogId"]).into(),
            sequence: v["snapshotSequence"].as_u64().unwrap_or_default(),
            ..Default::default()
        };
        s.projects.sort_by_key(|p| (!p.pinned, Reverse(p.updated)));
        for row in array(&v["threads"]) {
            s.set_thread(row)
        }
        s.sort(now);
        s
    }
    fn set_thread(&mut self, t: &Value) {
        let id = text(&t["id"]);
        if id.is_empty() {
            return;
        }
        if !t["archivedAt"].is_null() || !t["deletedAt"].is_null() {
            self.threads.remove(id);
        } else {
            let mut next = Thread::parse(t);
            next.ordinal = self.threads.get(id).map(|r| r.ordinal).unwrap_or_else(|| {
                let i = self.next_ordinal;
                self.next_ordinal += 1;
                i
            });
            self.threads.insert(id.into(), Arc::new(next));
        }
    }
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }
    pub fn project_label(&self, id: &str) -> &str {
        self.project(id).map_or("Unknown project", |p| {
            if p.scratch { "No project" } else { &p.title }
        })
    }
    pub fn apply(&mut self, v: &Value) -> bool {
        let seq = v["sequence"].as_u64().unwrap_or(0);
        if seq != 0 && seq <= self.sequence {
            return false;
        }
        self.sequence = self.sequence.max(seq);
        match text(&v["kind"]) {
            "thread.updated" if v["location"] != "archive" => self.set_thread(&v["thread"]),
            "thread.updated" | "thread.removed" => {
                self.threads.remove(
                    v["threadId"]
                        .as_str()
                        .unwrap_or_else(|| text(&v["thread"]["id"])),
                );
            }
            "project.updated" => {
                let p = Project::parse(&v["project"]);
                self.projects.retain(|it| it.id != p.id);
                if v["project"]["archivedAt"].is_null() {
                    self.projects.push(p);
                    self.projects
                        .sort_by_key(|p| (!p.pinned, Reverse(p.updated)))
                }
            }
            "project.removed" => self.projects.retain(|p| p.id != text(&v["projectId"])),
            _ => return false,
        }
        true
    }
    pub fn snoozed(&self, t: &Thread, now: i64) -> bool {
        t.snooze > now && !self.child_waiting(&t.id)
    }
    pub fn child_waiting(&self, id: &str) -> bool {
        self.child_requests.contains(id)
    }
    fn roll_up_requests(&self) -> HashSet<String> {
        let mut waiting = HashSet::new();
        for t in self
            .threads
            .values()
            .filter(|r| r.child && !r.request.is_empty() && !r.native_child)
        {
            if t.side_chat {
                waiting.insert(t.parent.clone());
                continue;
            }
            if !t.active_child {
                continue;
            }
            let coordinator_can_answer =
                t.request_kind == "user_input" && !t.user_only && !t.waiting_on_user;
            let mut seen = HashSet::from([t.id.as_str()]);
            let mut parent = t.parent.as_str();
            while !parent.is_empty() && seen.insert(parent) {
                let Some(ancestor) = self.threads.get(parent) else {
                    break;
                };
                if coordinator_can_answer
                    && (ancestor.busy()
                        || (parent == t.parent
                            && t.request_at > ancestor.requested
                            && !(matches!(ancestor.status.as_str(), "interrupted" | "cancelled")
                                && ancestor.completed >= t.request_at)))
                {
                    break;
                }
                waiting.insert(parent.to_owned());
                parent = &ancestor.parent;
            }
        }
        waiting
    }
    pub fn sort(&mut self, now: i64) {
        self.children.clear();
        self.child_requests = self.roll_up_requests();
        let moved: HashSet<_> = self
            .threads
            .values()
            .filter(|r| !r.child && !r.moved_from.is_empty())
            .map(|r| r.moved_from.as_str())
            .collect();
        let mut visible = Vec::new();
        let mut pinned = HashSet::new();
        for row in self.threads.values() {
            let t = &**row;
            if t.child {
                self.children
                    .entry(t.parent.clone())
                    .or_default()
                    .push(t.id.clone());
                continue;
            }
            if moved.contains(t.id.as_str())
                || (!t.continues_as.is_empty()
                    && self
                        .threads
                        .get(&t.continues_as)
                        .is_some_and(|to| !to.child))
            {
                continue;
            }
            if t.pinned && !self.snoozed(t, now) && !t.settled && !t.group.is_empty() {
                pinned.insert(&t.group);
            }
            visible.push(t);
        }
        for ids in self.children.values_mut() {
            ids.sort_by_key(|id| self.threads[id].created)
        }
        let mut parts: [Vec<&Thread>; 5] = Default::default();
        for &t in &visible {
            let category = if self.snoozed(t, now) {
                Section::Snoozed
            } else if t.settled {
                Section::Settled
            } else if t.pinned || pinned.contains(&t.group) {
                Section::Pinned
            } else if self.working
                && !self.by_sent
                && t.group.is_empty()
                && !t.guest
                && t.request.is_empty()
                && (t.busy() || (t.holding || t.status == "idle" && !t.run.is_empty()) && !t.plan)
                && !self.child_waiting(&t.id)
            {
                Section::Working
            } else {
                Section::Active
            };
            parts[category as usize].push(t);
        }
        self.order.clear();
        for section in [
            Section::Pinned,
            Section::Active,
            Section::Working,
            Section::Snoozed,
            Section::Settled,
        ] {
            let rows = &mut parts[section as usize];
            if rows.is_empty() {
                continue;
            }
            match section {
                Section::Active if self.by_sent => {
                    rows.sort_by_key(|t| (Reverse(t.created.max(t.sent)), &t.id))
                }
                Section::Pinned | Section::Active => {
                    let pinned = section == Section::Pinned;
                    let keys = order_keys(
                        rows,
                        if pinned { rows } else { &visible },
                        pinned,
                        self.working,
                    );
                    rows.sort_by_cached_key(|t| (keys[&t.id].clone(), t.id.clone()));
                }
                Section::Working => rows.sort_by_key(|t| (Reverse(t.created.max(t.sent)), &t.id)),
                Section::Snoozed => rows.sort_by_key(|t| (t.snooze, t.ordinal)),
                Section::Settled => rows.sort_by_key(|t| {
                    (
                        Reverse(if t.settled_at > 0 {
                            t.settled_at
                        } else {
                            t.activity_at()
                        }),
                        &t.id,
                    )
                }),
            }
            if section == Section::Settled {
                // The desktop pages by settled time, then gathers only the visible members.
                self.order
                    .extend(rows.iter().map(|t| (section, t.id.clone())));
                continue;
            }
            let mut groups: HashMap<&str, Vec<&Thread>> = HashMap::new();
            for &t in rows.iter().filter(|t| !t.group.is_empty()) {
                groups.entry(&t.group).or_default().push(t)
            }
            let first = section == Section::Snoozed
                || (matches!(section, Section::Active | Section::Working) && !self.by_sent);
            if first {
                rows.sort_by_key(|t| t.group.is_empty());
            }
            for t in rows {
                if t.group.is_empty() || self.by_sent && section == Section::Active {
                    self.order.push((section, t.id.clone()));
                } else if let Some(members) = groups.remove(t.group.as_str()) {
                    self.order
                        .extend(members.into_iter().map(|m| (section, m.id.clone())));
                }
            }
        }
    }
}

// T3 places implicit times and drag-and-drop keys in one lexicographic space.
fn time_key(ms: i64) -> String {
    let max = 26_i64.pow(10) - 1;
    let n = max - ms.clamp(0, max);
    let body: String = (0..10)
        .rev()
        .map(|i| (b'a' + (n / 26_i64.pow(i) % 26) as u8) as char)
        .collect();
    format!("0{body}n")
}

fn order_keys<'a>(
    rows: &[&'a Thread],
    all: &[&'a Thread],
    pinned: bool,
    working: bool,
) -> HashMap<&'a String, String> {
    let mut keys = HashMap::new();
    let mut groups: HashMap<&str, Vec<&Thread>> = HashMap::new();
    for &t in all.iter().filter(|x| !x.group.is_empty()) {
        groups.entry(&t.group).or_default().push(t)
    }
    for &t in rows.iter().filter(|t| t.group.is_empty()) {
        let key = if pinned {
            if t.pin_key.is_empty() {
                format!("~{:020}", i64::MAX - t.created)
            } else {
                t.pin_key.clone()
            }
        } else {
            t.active_order(working, Some(i64::MAX)).unwrap_or_default()
        };
        keys.insert(&t.id, key);
    }
    for members in groups.values_mut() {
        members.sort_by_key(|t| (t.created, &t.id));
        let formation = members.get(1).map_or(i64::MAX, |t| t.created);
        let first = members[0];
        let own = members
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if pinned {
                    return (!t.pin_key.is_empty()).then(|| t.pin_key.clone());
                }
                let returned = if working && i == 0 {
                    t.requested.max(t.completed).min(formation)
                } else {
                    0
                };
                let anchor = returned.max(t.base());
                if t.active_key.is_empty() || working && (t.active_at == 0 || t.active_at < anchor)
                {
                    None
                } else if working {
                    Some(t.active_key.clone().max(time_key(t.active_at + 60_000)))
                } else {
                    Some(t.active_key.clone())
                }
            })
            .collect::<Vec<_>>();
        let first_place = own[0].clone().or_else(|| {
            (!pinned).then(|| {
                let returned = if working {
                    first.requested.max(first.completed).min(formation)
                } else {
                    0
                };
                time_key(first.base().max(returned))
            })
        });
        let mut floor = if own[0].is_some() {
            own.iter().flatten().min().cloned()
        } else {
            first_place.clone()
        };
        for (i, t) in members.iter().enumerate() {
            let place = if i == 0 { &first_place } else { &own[i] };
            let key = place.clone().unwrap_or_else(|| {
                for (n, k) in own.iter().enumerate() {
                    if let Some(k) = k
                        && (pinned || members[n].active_at == 0 || members[n].active_at < t.created)
                        && floor.as_ref().is_none_or(|f| k > f)
                    {
                        floor = Some(k.clone())
                    }
                }
                if let Some(f) = &mut floor {
                    f.push('n');
                    f.clone()
                } else {
                    format!("~{:020}:{:020}", i64::MAX - first.created, t.created)
                }
            });
            keys.insert(&t.id, key);
        }
    }
    keys
}

#[cfg(test)]
fn rows(shell: &Value, working: bool, now: i64) -> Vec<(Section, String)> {
    Sidebar::from_value(shell, working, false, now).order
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn project_identity_follows_live_edits_without_losing_scratch_or_pins() {
        let mut list = Sidebar::from_value(
            &json!({"projects":[
                {"id":"s","title":"No project","workspaceRoot":"C:/scratch"},
                {"id":"a","title":"North Star","workspaceRoot":"C:/north","faviconPath":"app.ico","updatedAt":"2026-02-01T01:00:00Z"},
                {"id":"b","title":"North Star","workspaceRoot":"C:/other","pinnedAt":"2026-01-01T01:00:00Z"},
                {"id":"d","title":"Gone","archivedAt":"2026-02-01T01:00:00Z"}
            ]}),
            true,
            false,
            0,
        );
        assert_eq!(list.projects.len(), 3);
        assert_eq!(list.projects[0].id, "b");
        assert_eq!(list.project_label("s"), "No project");
        assert_eq!(list.project_label("d"), "Unknown project");
        assert!(list.project("s").unwrap().favicon.is_none());
        let p = list.project("a").unwrap();
        assert_eq!(p.favicon.as_ref().unwrap().path, "app.ico");
        assert!(matches!(&p.icon, ProjectIcon::Monogram(t, _) if t == "NS"));
        list.apply(&json!({"kind":"project.updated","project":{"id":"a","title":"Sea","workspaceRoot":"C:/north",
            "projectIcon":{"kind":"emoji","emoji":"🌊"}}}));
        assert_eq!(list.project_label("a"), "Sea");
        assert!(list.project("a").unwrap().favicon.is_none());
        assert_eq!(
            list.project("a").unwrap().icon,
            ProjectIcon::Emoji("🌊".into())
        );
        assert_eq!(list.project("b").unwrap().title, "North Star");
        list.apply(&json!({"kind":"project.removed","projectId":"a"}));
        assert!(list.project("a").is_none());
    }
    #[test]
    fn t3_waits_roll_up_across_subagents_once_and_terminate_on_cycles() {
        let shell = json!({"threads":[
            {"id":"parent","status":"running","snoozedUntil":"2099-07-08T00:00:00Z"},
            {"id":"child","lineage":{"relationshipToParent":"subagent","parentThreadId":"parent"}},
            {"id":"grandchild","lineage":{"relationshipToParent":"subagent","parentThreadId":"child"},"pendingRuntimeRequest":{"kind":"command","id":"p"},"activityRunStatus":"running"},
            {"id":"loop","lineage":{"relationshipToParent":"subagent","parentThreadId":"loop"},"pendingRuntimeRequest":{"kind":"command","id":"p"},"activityRunStatus":"running"}
        ]});
        let mut s = Sidebar::from_value(&shell, true, false, 0);
        assert!(s.child_waiting("parent"));
        assert_eq!(s.order, vec![(Section::Active, "parent".to_string())]);
        s.apply(&json!({"kind":"thread.removed","threadId":"grandchild"}));
        s.sort(0);
        assert_eq!(s.order[0].0, Section::Snoozed)
    }
    #[test]
    fn t3_snooze_wakes_on_new_questions_and_background_waits_only() {
        let base = json!({"id":"hold","snoozedUntil":"2099-07-08T00:00:00Z","snoozedAt":"2026-03-15T00:00:00Z"});
        let mut thread = base;
        thread["pendingRuntimeRequest"] =
            json!({"id":"q","kind":"user_input","createdAt":"2026-03-14T00:00:00Z"});
        assert!(Thread::parse(&thread).snooze > 0);
        thread["pendingBackgroundTasks"] =
            json!([{"needsUserAction":true,"needsUserActionAt":"2026-03-16T00:00:00Z"}]);
        assert_eq!(Thread::parse(&thread).snooze, 0);
        thread["pendingBackgroundTasks"] = json!([]);
        thread["pendingRuntimeRequest"]["createdAt"] = json!(null);
        assert_eq!(Thread::parse(&thread).snooze, 0);
    }
    #[test]
    fn t3_background_work_holds_completion_without_allowing_a_steer() {
        let row = json!({"id":"parent","status":"completed","latestRunId":"run",
            "pendingBackgroundTasks":[{"kind":"command","awaited":true}]});
        let t = Thread::parse(&row);
        assert!(!t.busy());
        assert_eq!(t.state(), "running");
        assert_eq!(
            rows(&json!({"threads":[row]}), true, 0)[0].0,
            Section::Working
        );
        let done = Thread::parse(
            &json!({"id":"a","status":"completed","pendingBackgroundTasks":[{"kind":"monitor"}]}),
        );
        assert_eq!(done.state(), "completed");
    }
    #[test]
    fn t3_woken_group_moves_to_pinned_together() {
        let s = json!({"threads":[
            {"id":"hold","pinnedAt":"yes","snoozedUntil":"2099-07-08T00:00:00Z","group":{"id":"x"}},
            {"id":"sibling","group":{"id":"x"}},
            {"id":"ask","activityRunStatus":"running","lineage":{"parentThreadId":"hold","relationshipToParent":"subagent"},"pendingRuntimeRequest":{"kind":"command","id":"r"}}
        ]});
        assert_eq!(
            rows(&s, true, 0)
                .iter()
                .filter(|(sec, _)| *sec == Section::Pinned)
                .count(),
            2
        );
    }
    #[test]
    fn t3_settled_pages_by_activity_before_grouping() {
        let shell = json!({"threads":[
            {"id":"new","settledOverride":"settled","latestRunStartedAt":"2026-01-05T12:00:00Z","group":{"id":"g"}},
            {"id":"middle","settledOverride":"settled","settledAt":"2026-01-04T12:00:00Z"},
            {"id":"old","settledOverride":"settled","latestUserMessageAt":"2026-01-02T12:00:00Z","updatedAt":"2026-01-06T12:00:00Z","group":{"id":"g"}}
        ]});
        let s = Sidebar::from_value(&shell, true, false, 0);
        assert_eq!(
            s.order
                .iter()
                .map(|(_, id)| id.as_str())
                .collect::<Vec<_>>(),
            ["new", "middle", "old"]
        )
    }
    #[test]
    fn t3_handoff_and_workflow_rows() {
        let shell = json!({"threads":[{"id":"away","handoff":{"state":"departed"}},
            {"id":"child","lineage":{"relationshipToParent":"subagent","parentThreadId":"gone"}},
            {"id":"step","lineage":{"workflowStep":true}},
            {"id":"hold","snoozedUntil":"2099-07-08T00:00:00Z"},
            {"id":"ask","status":"running","lineage":{"parentThreadId":"hold","relationshipToParent":"subagent"},"pendingRuntimeRequest":{"kind":"user_input","id":"r"}}
        ]});
        let s = Sidebar::from_value(&shell, true, false, 0);
        assert!(s.threads["away"].detached);
        assert_eq!(s.order.len(), 2);
        assert!(s.order.contains(&(Section::Active, "hold".to_string())));
    }
    #[test]
    fn t3_pinned_groups_and_snoozes_match_the_sidebar() {
        let shell = json!({"threads":[
          {"id":"a","group":{"id":"g","name":"Box"},"createdAt":"2026-01-01T00:00:00Z","pinnedAt":"p"},
          {"id":"b","group":{"id":"g","name":"Box"},"createdAt":"2026-01-02T00:00:00Z","status":"running"},
          {"id":"c","snoozedUntil":"2099-07-08T00:00:00Z","pinnedAt":"p"},
          {"id":"d","status":"running","activeRunId":"task"},
          {"id":"e","status":"running","pendingRuntimeRequest":{"kind":"user_input","id":"question"}},
          {"id":"f","settledOverride":"settled","settledAt":"2026-01-01T00:00:00Z"},
          {"id":"h","archivedAt":"prior"},
          {"id":"hidden","lineage":{"relationshipToParent":"subagent","parentThreadId":"d"}}
        ]});
        use Section::*;
        assert_eq!(
            rows(&shell, true, 0),
            [
                (Pinned, "a"),
                (Pinned, "b"),
                (Active, "e"),
                (Working, "d"),
                (Snoozed, "c"),
                (Settled, "f")
            ]
            .into_iter()
            .map(|(k, id)| (k, id.to_string()))
            .collect::<Vec<_>>()
        );
    }
    #[test]
    fn t3_manual_sort_and_wake_order() {
        let shell = json!({"threads":[
          {"id":"b","activeOrderKey":"bb"},{"id":"a","activeOrderKey":"aa"},
          {"id":"z","snoozedUntil":"2099-07-08T00:00:00Z"},
          {"id":"y","snoozedUntil":"2098-07-08T00:00:00Z"}
        ]});
        assert_eq!(
            rows(&shell, false, 0)
                .into_iter()
                .map(|t| t.1)
                .collect::<Vec<_>>(),
            ["a", "b", "y", "z"]
        );
    }
}
