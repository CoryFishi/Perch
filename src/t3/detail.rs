use super::{array, text};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub id: String,
    pub requests: Vec<Request>,
    pub messages: Vec<Chat>,
    pub last_turn: u64,
    pub activity: String,
    pub files: Vec<String>,
    pub has_more: bool,
    pub queued: usize,
    pub cwd: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chat {
    pub who: String,
    pub text: String,
    pub streaming: bool,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub connection: String,
    pub origin: Value,
    pub app_name: String,
    pub supports_feedback: bool,
    pub id: String,
    pub thread: String,
    pub kind: String,
    pub session: String,
    pub prompt: String,
    pub reason: String,
    pub options: Vec<Decision>,
    pub questions: Vec<Question>,
    pub active: bool,
    pub warning: String,
    pub cwd: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decision {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub warning: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Question {
    pub initial: String,
    pub id: String,
    pub title: String,
    pub header: String,
    pub options: Vec<Choice>,
    pub multi: bool,
    pub minimum: usize,
    pub required: bool,
    pub custom: bool,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub preview: String,
    pub label: String,
    pub value: String,
    pub description: String,
}
pub type Answers = BTreeMap<String, Vec<String>>;
#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    Decide(String),
    Answers(Answers),
}

impl Detail {
    pub fn parse(v: &Value) -> Self {
        let raw = if v["projection"].is_object() {
            &v["projection"]
        } else {
            v
        };
        let row = &raw["thread"];
        let mut d = Self {
            id: text(&row["id"]).into(),
            cwd: text(&row["worktreePath"]).into(),
            has_more: v["hasMoreHistory"] == true,
            last_turn: v["latestLocalTurnOrdinal"].as_u64().unwrap_or_default(),
            ..Default::default()
        };
        let messages = array(&raw["messages"]);
        let skip = messages.len().saturating_sub(70);
        d.has_more |= skip > 0;
        d.messages = messages
            .iter()
            .skip(skip)
            .filter(|m| !text(&m["text"]).trim().is_empty())
            .map(|m| {
                let original = text(&m["text"]);
                let mut content = original.chars().take(24_000).collect::<String>();
                if content.len() != original.len() {
                    content.push_str("\n… Open T3 for the rest of this message.")
                }
                Chat {
                    who: text(&m["role"]).into(),
                    text: content,
                    streaming: m["streaming"] == true,
                }
            })
            .collect();
        d.queued = array(&raw["runs"])
            .iter()
            .filter(|run| run["status"] == "queued")
            .count();
        let items = array(&raw["turnItems"]);
        if let Some(last) = items
            .iter()
            .rev()
            .find(|i| i["status"] == "running" || i["status"] == "in_progress")
        {
            let title = last["title"]
                .as_str()
                .or_else(|| last["description"].as_str())
                .unwrap_or_else(|| text(&last["type"]));
            d.activity = title.replace('_', " ").chars().take(130).collect();
        }
        for c in array(&raw["checkpoints"]) {
            d.last_turn = d.last_turn.max(c["appRunOrdinal"].as_u64().unwrap_or(0));
            for file in array(&c["files"]) {
                let name = file["path"]
                    .as_str()
                    .or(file["fileName"].as_str())
                    .or(file.as_str())
                    .unwrap_or("");
                if !name.is_empty() {
                    d.files.push(name.to_string())
                }
            }
        }
        d.files.extend(
            items
                .iter()
                .filter(|i| i["type"] == "file_change")
                .filter_map(|i| i["fileName"].as_str().map(str::to_string)),
        );
        d.files.sort();
        d.files.dedup();
        for raw_request in array(&raw["runtimeRequests"])
            .iter()
            .filter(|r| r["status"] == "pending")
        {
            let id = text(&raw_request["id"]);
            let kind = text(&raw_request["kind"]);
            if id.is_empty() || matches!(kind, "dynamic_tool_call" | "auth_refresh") {
                continue;
            }
            let cap = &raw_request["responseCapability"];
            let question = kind == "user_input";
            let want = if question {
                "user_input_request"
            } else {
                "approval_request"
            };
            let item = items
                .iter()
                .rev()
                .find(|i| i["requestId"] == id && i["type"] == want)
                .unwrap_or(&Value::Null);
            let mut r = Request {
                origin: json!([
                    v["eventLogId"],
                    row["projectId"],
                    row["providerInstanceId"],
                    row["handoff"],
                    item["options"],
                    raw_request["createdAt"]
                ]),
                app_name: text(&item["appName"]).into(),
                supports_feedback: cap["supportsFeedback"] == true,
                thread: d.id.clone(),
                id: id.to_string(),
                kind: kind.into(),
                session: text(&cap["providerSessionId"]).into(),
                prompt: text(&item["prompt"]).into(),
                reason: text(&item["reason"]).into(),
                cwd: d.cwd.clone(),
                ..Default::default()
            };
            if question {
                for q in array(&item["questions"]) {
                    let choices = array(&q["options"])
                        .iter()
                        .map(|o| Choice {
                            label: text(&o["label"]).into(),
                            preview: text(&o["preview"]).into(),
                            value: o["value"]
                                .as_str()
                                .unwrap_or_else(|| text(&o["label"]))
                                .into(),
                            description: text(&o["description"]).into(),
                        })
                        .collect();
                    r.questions.push(Question {
                        initial: text(&q["initialAnswer"]).into(),
                        id: text(&q["id"]).into(),
                        header: text(&q["header"]).into(),
                        title: text(&q["question"]).into(),
                        options: choices,
                        multi: q["multiSelect"] == true,
                        minimum: q["minSelections"].as_u64().unwrap_or(1) as usize,
                        required: q["required"] != false,
                        custom: q["allowCustomAnswer"] != false,
                    });
                }
                r.active = !r.questions.is_empty()
                    && (cap["type"] == "live" || cap["type"] == "message")
                    && r.questions.iter().all(|q| {
                        !q.id.is_empty()
                            && !q.title.trim().is_empty()
                            && !q.id.starts_with("secret:")
                    });
            } else {
                r.options = if item["options"].is_null() {
                    [
                        ("decline", "Decline", ""),
                        ("accept", "Approve once", ""),
                        ("acceptForSession", "Always allow this session", "session"),
                        ("cancel", "Cancel", ""),
                    ]
                    .into_iter()
                    .map(|(id, label, scope)| Decision {
                        id: id.into(),
                        label: label.into(),
                        scope: scope.into(),
                        warning: String::new(),
                    })
                    .collect()
                } else {
                    array(&item["options"])
                        .iter()
                        .filter(|o| !text(&o["decision"]).is_empty())
                        .map(|o| {
                            let scope = text(&o["scope"]);
                            Decision {
                                id: text(&o["decision"]).into(),
                                label: if scope == "project" {
                                    "Always allow in this project".into()
                                } else {
                                    o["label"]
                                        .as_str()
                                        .unwrap_or_else(|| text(&o["decision"]))
                                        .into()
                                },
                                scope: scope.into(),
                                warning: text(&o["warning"]).into(),
                            }
                        })
                        .collect()
                };
                let special = !item["pushHooks"].is_null() || !item["fullAccessOverride"].is_null();
                let incomplete = r.prompt.is_empty()
                    || r.prompt.ends_with("[truncated]")
                    || r.prompt.len() > 160_000
                    || r.prompt.chars().any(|c| {
                        matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            || (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                    });
                if special {
                    r.warning =
                        "This request has additional permission details. Review it in T3.".into()
                }
                r.active =
                    !special && !incomplete && cap["type"] == "live" && !r.options.is_empty();
            }
            if cap["type"] == "live" && r.session.is_empty()
                || matches!(text(&row["handoff"]["state"]), "departing" | "departed")
            {
                r.active = false;
            }
            if !r.active && r.warning.is_empty() {
                r.warning="Open T3 to review this request. Its full details or live response are unavailable.".into()
            }
            d.requests.push(r);
        }
        d
    }
    // Re-read the request just before answering. Equality includes the session, prompt, and exact choices.
    pub fn reply(&self, r: &Request, response: &Response) -> anyhow::Result<Value> {
        anyhow::ensure!(
            self.id == r.thread && r.active && self.requests.contains(r),
            "The request changed. Review the latest version in T3."
        );
        let mut out = json!({"type":"runtime-request.respond","threadId":self.id,"requestId":r.id});
        match response {
            Response::Decide(decision) => {
                anyhow::ensure!(
                    r.kind != "user_input" && r.options.iter().any(|d| d.id == *decision),
                    "This permission option is unavailable."
                );
                out["decision"] = json!(decision);
            }
            Response::Answers(answers) => {
                anyhow::ensure!(
                    r.kind == "user_input",
                    "The thread needs a permission decision."
                );
                let mut result = json!({});
                for q in &r.questions {
                    let picks = answers
                        .get(&q.id)
                        .map(|v| {
                            v.iter()
                                .filter(|p| !p.trim().is_empty())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if picks.is_empty() && !q.required {
                        continue;
                    }
                    anyhow::ensure!(
                        !picks.is_empty() && (!q.multi || picks.len() >= q.minimum),
                        "Complete all required answers first."
                    );
                    anyhow::ensure!(q.multi || picks.len() == 1, "Choose one answer.");
                    anyhow::ensure!(
                        q.custom
                            || picks
                                .iter()
                                .all(|s| q.options.iter().any(|o| o.value.as_str() == s.as_str())),
                        "Choose from the listed answers."
                    );
                    result[&q.id] = if q.multi {
                        json!(picks)
                    } else {
                        json!(picks[0])
                    };
                }
                out["answers"] = result;
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        json!({"projection":{
           "thread":{"id":"one","worktreePath":"C:/sample"},
           "runtimeRequests":[{"id":"x","kind":"command","status":"pending","responseCapability":{"type":"live","providerSessionId":"s"}}],
           "turnItems":[{"type":"approval_request","requestId":"x","prompt":"cargo test","options":[{"decision":"accept","label":"Allow once"},{"decision":"acceptForSession","label":"Allow session","scope":"session"}]}],
           "messages":[{"role":"user","text":"Test my changes"}]
        }})
    }
    #[test]
    fn t3_decision_cannot_cross_environments_or_sessions() {
        let mut v = fixture();
        v["eventLogId"] = json!("alpha");
        let before = Detail::parse(&v);
        v["eventLogId"] = json!("beta");
        let d = Detail::parse(&v);
        assert!(
            d.reply(&before.requests[0], &Response::Decide("accept".into()))
                .is_err()
        );
        v["projection"]["runtimeRequests"][0]["responseCapability"]["providerSessionId"] =
            json!("");
        assert!(!Detail::parse(&v).requests[0].active);
    }
    #[test]
    fn t3_approval_bound_to_live_request_and_server_options() {
        let v = fixture();
        let d = Detail::parse(&v);
        assert_eq!(d.requests.len(), 1);
        let r = &d.requests[0];
        assert_eq!(r.prompt, "cargo test");
        assert!(r.active);
        assert_eq!(
            d.reply(r, &Response::Decide("acceptForSession".into()))
                .unwrap()["requestId"],
            "x"
        );
        assert!(
            d.reply(r, &Response::Decide("acceptForProject".into()))
                .is_err()
        );
        let mut stale = v.clone();
        stale["projection"]["turnItems"][0]["prompt"] = json!("something else");
        assert!(
            Detail::parse(&stale)
                .reply(r, &Response::Decide("accept".into()))
                .is_err()
        );
        stale["projection"]["runtimeRequests"][0]["status"] = json!("resolved");
        assert!(Detail::parse(&stale).requests.is_empty());
    }
    #[test]
    fn t3_missing_content_and_dead_requests_are_blocked() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["responseCapability"]["type"] =
            json!("not_resumable");
        assert!(
            Detail::parse(&v)
                .requests
                .first()
                .is_some_and(|r| !r.active)
        );
        v["projection"]["runtimeRequests"][0]["responseCapability"]["type"] = json!("live");
        v["projection"]["turnItems"] = json!([]);
        assert!(!Detail::parse(&v).requests[0].active);
    }
    #[test]
    fn t3_answers_preserve_multi_selection_and_custom_text() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["kind"] = json!("user_input");
        v["projection"]["turnItems"] = json!([{"type":"user_input_request","requestId":"x","questions":[
          {"id":"a","question":"Pick colors","multiSelect":true,"minSelections":2,"options":[{"value":"g","label":"Green"},{"value":"b","label":"Blue"}]},
          {"id":"b","question":"Name?"}
        ]}]);
        let d = Detail::parse(&v);
        assert_eq!(d.requests.len(), 1);
        let r = &d.requests[0];
        assert!(d.reply(r, &Response::Answers(Answers::new())).is_err());
        let a = Answers::from([
            ("a".into(), vec!["g".into(), "b".into()]),
            ("b".into(), vec!["Snow".into()]),
        ]);
        let obj = d.reply(r, &Response::Answers(a)).unwrap();
        assert_eq!(obj["answers"], json!({"a":["g","b"],"b":"Snow"}));
    }
}
