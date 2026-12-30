use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

pub fn home() -> PathBuf {
    std::env::var_os("T3CODE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".t3")
        })
}

const LOCAL_ONLY: &str = "T3 Code is offline.";
const CLI_ERROR: &str =
    "T3 could not authorize Perch. Check the installed T3 command and your session.";
const RPC_ERROR: &str = "The T3 connection changed. Check T3 before retrying.";
const READ_WAIT: Duration = Duration::from_millis(110);
pub fn desktop() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs/t3code");
    [
        "T3 Code (Nightly).exe",
        "T3 Code.exe",
        "T3 Code (Alpha).exe",
    ]
    .into_iter()
    .map(|f| dir.join(f))
    .find(|p| p.is_file())
}
pub(super) fn thread_link(environment: &str, id: &str) -> Result<String> {
    ensure!(
        valid_id(environment) && valid_thread_id(id),
        "Open this thread from T3 Code."
    );
    Ok(format!(
        "t3code://threads/{environment}/{}",
        thread_segment(id)
    ))
}

pub(super) fn desktop_destination(
    catalog: &super::Catalog,
    environment: &str,
    thread: Option<&str>,
) -> Result<Option<String>> {
    let machine = catalog
        .linked
        .iter()
        .find(|e| e.id == environment && e.id != catalog.environment.id)
        .context("This machine is no longer available. Refresh Environments.")?;
    let Some(id) = thread else { return Ok(None) };
    ensure!(
        machine
            .projects
            .iter()
            .any(|p| p.threads.iter().any(|t| t.id == id)),
        "This thread changed. Refresh Environments."
    );
    thread_link(&machine.id, id).map(Some)
}

pub(super) fn local_thread_link(base: &Path, id: &str) -> Result<String> {
    let environment = std::fs::read_to_string(base.join("userdata/environment-id"))
        .context("T3's local environment ID is unavailable.")?;
    thread_link(environment.trim(), id)
}

pub(super) fn start_desktop(link: Option<&str>) -> Result<()> {
    let exe =
        desktop().context("Open T3 Code to continue. Its Windows app could not be located.")?;
    let mut cmd = Command::new(exe);
    if let Some(url) = link {
        cmd.arg(url);
    }
    cmd.spawn().context("Unable to open T3 Code.")?;
    Ok(())
}

fn command(base: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = if let Some(exe) = desktop()
        && let Some(bin) = exe
            .parent()
            .map(|p| p.join("resources/server.asar/apps/server/dist/bin.mjs"))
        && exe
            .parent()
            .is_some_and(|p| p.join("resources/server.asar").is_file())
    {
        let mut cmd = Command::new(exe);
        cmd.arg(bin)
            .env("ELECTRON_RUN_AS_NODE", "1")
            .env("T3CODE_DESKTOP_CLI_LAUNCHER", "1");
        cmd
    } else {
        Command::new(base.join("bin/t3.cmd"))
    };
    c.env("T3CODE_HOME", base).creation_flags(0x08000000);
    c
}
fn session(base: &Path, read_only: bool) -> Result<String> {
    let mut cmd = command(base);
    cmd.args(["auth", "session", "issue", "--scope", "orchestration:read"]);
    if !read_only {
        cmd.args([
            "--scope",
            "orchestration:operate",
            "--scope",
            "settings:write",
        ]);
    }
    cmd.args([
        "--ttl",
        if read_only { "3m" } else { "4h" },
        "--label",
        if read_only {
            "Perch read check"
        } else {
            "Perch desktop"
        },
        "--token-only",
    ]);
    issue(cmd)
}

/// MCP and the desktop websocket have separate session audiences. Keep the
/// remote client short-lived and limited to reading and operating threads.
pub(super) fn remote_session(base: &Path) -> Result<String> {
    let mut cmd = command(base);
    cmd.args([
        "auth",
        "session",
        "issue",
        "--subject",
        "mcp-client",
        "--scope",
        "orchestration:read",
        "--scope",
        "orchestration:operate",
        "--ttl",
        "10m",
        "--label",
        "Perch remote threads",
        "--token-only",
    ]);
    issue(cmd)
}

fn issue(mut cmd: Command) -> Result<String> {
    let out = cmd.output().map_err(|_| anyhow::anyhow!(CLI_ERROR))?;
    ensure!(out.status.success(), CLI_ERROR);
    let key = String::from_utf8(out.stdout).map_err(|_| anyhow::anyhow!(CLI_ERROR))?;
    let key = key.trim();
    ensure!(
        !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic()),
        CLI_ERROR
    );
    Ok(format!("Bearer {key}"))
}

pub fn local_port(base: &Path) -> Result<u16> {
    let data = std::fs::read(base.join("userdata/server-runtime.json")).context(LOCAL_ONLY)?;
    let json: Value = serde_json::from_slice(&data).context(LOCAL_ONLY)?;
    let port = json["port"]
        .as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0)
        .context(LOCAL_ONLY)?;
    Ok(port)
}

pub fn can_connect(base: &Path) -> bool {
    let Ok(port) = local_port(base) else {
        return false;
    };
    TcpStream::connect_timeout(
        &SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_millis(240),
    )
    .is_ok()
}

// Nightly also sends a metadata-only snapshot when it resolves repository
// identities. Its rows and sequence are not authoritative. Perch does not
// use that metadata, so it must leave both the cursor and the alert baseline alone.
fn is_shell_event(event: &Value) -> bool {
    event["kind"] != "snapshot" || event.get("resolvedRepositoryIdentityRoots").is_none()
}

/// T3's HTTP address, for requests that must not hold up the worker.
#[derive(Clone)]
pub(super) struct Local {
    origin: String,
    bearer: String,
    http: ureq::Agent,
}
impl Local {
    pub fn get(&self, path: &str, patience: Duration) -> Result<(u16, Value)> {
        let request = self
            .http
            .get(format!("{}{path}", self.origin))
            .header("Authorization", &self.bearer)
            .config()
            .timeout_global(Some(patience))
            .http_status_as_error(false)
            .build();
        Self::answer(request.call())
    }
    pub fn post(&self, path: &str, body: &[u8], patience: Duration) -> Result<(u16, Value)> {
        self.post_as(path, "application/octet-stream", body, patience)
    }
    pub fn post_json(&self, path: &str, body: &Value, patience: Duration) -> Result<(u16, Value)> {
        self.post_as(
            path,
            "application/json",
            &serde_json::to_vec(body)?,
            patience,
        )
    }
    fn post_as(
        &self,
        path: &str,
        content_type: &str,
        body: &[u8],
        patience: Duration,
    ) -> Result<(u16, Value)> {
        let request = self
            .http
            .post(format!("{}{path}", self.origin))
            .header("Authorization", &self.bearer)
            .header("Content-Type", content_type)
            .config()
            .timeout_global(Some(patience))
            .http_status_as_error(false)
            .build();
        Self::answer(request.send(body))
    }
    fn answer(
        reply: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<(u16, Value)> {
        let mut reply = reply.map_err(|e| match e {
            ureq::Error::Timeout(_) => anyhow::anyhow!("T3 took too long to answer."),
            _ => anyhow::anyhow!("T3 could not be reached."),
        })?;
        let value = reply.body_mut().read_json().unwrap_or_default();
        Ok((reply.status().as_u16(), value))
    }
}

pub struct Link {
    local: Local,
    socket: WebSocket<TcpStream>,
    serial: u64,
    subscription: String,
    pub events: Vec<Value>,
    pub started: Instant,
    last_packet: Instant,
    last_ping: Instant,
    pub port: u16,
    pub broken: bool,
    generation: String,
    pub(super) artwork: Option<super::artwork::Artwork>,
}
impl Link {
    pub fn connect(base: &Path, read_only: bool) -> Result<Self> {
        let port = local_port(base)?;
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream =
            TcpStream::connect_timeout(&addr.into(), Duration::from_secs(1)).context(LOCAL_ONLY)?;
        let bearer = session(base, read_only)?;
        stream.set_read_timeout(Some(Duration::from_secs(7)))?;
        stream.set_write_timeout(Some(Duration::from_secs(4)))?;
        stream.set_nodelay(true)?;
        let mut req = format!("ws://{addr}/ws?orchestrationProtocol=2").into_client_request()?;
        let mut auth = tungstenite::http::HeaderValue::from_str(&bearer).context(CLI_ERROR)?;
        auth.set_sensitive(true);
        req.headers_mut().insert("Authorization", auth);
        let (socket, _) = tungstenite::client(req, stream).map_err(|_| {
            anyhow::anyhow!("T3 refused the local connection. Reopen T3 or check its version.")
        })?;
        socket.get_ref().set_read_timeout(Some(READ_WAIT))?;
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(9)))
            .build();
        let now = Instant::now();
        Ok(Self {
            local: Local {
                origin: format!("http://{addr}"),
                bearer,
                http: config.into(),
            },
            socket,
            serial: 0,
            subscription: String::new(),
            events: Vec::new(),
            started: now,
            last_packet: now,
            last_ping: now,
            port,
            broken: false,
            generation: super::actions::uid(),
            artwork: None,
        })
    }
    pub(super) fn local(&self) -> Local {
        self.local.clone()
    }
    /// Hands T3 the bytes and returns the reference a message carries.
    pub(super) fn upload(&mut self, file: &super::Attachment) -> Result<Value> {
        let bytes = file.read().map_err(anyhow::Error::msg)?;
        let mut item = file.describe(&bytes);
        let grant = self.call("attachments.createUploadUrl", item.clone())?;
        let path = super::text(&grant["relativeUrl"]);
        ensure!(
            path.starts_with("/api/attachments/upload/") && grant["attachmentId"].is_string(),
            "This version of T3 takes attachments in a different way."
        );
        let (code, _) = self.local.post(path, &bytes, Duration::from_secs(60))?;
        // The socket was not read during the upload.
        self.last_packet = Instant::now();
        ensure!(code == 204, "T3 did not accept {}.", file.name);
        item["id"] = grant["attachmentId"].clone();
        Ok(item)
    }
    pub(super) fn get(&self, path: &str) -> Result<Value> {
        let mut r = self
            .local
            .http
            .get(format!("{}{}", self.local.origin, path))
            .header("Authorization", &self.local.bearer)
            .header("x-t3-orchestration-protocol", "2")
            .call()
            .map_err(|e| match e {
                ureq::Error::StatusCode(401 | 403) => {
                    anyhow::anyhow!("Access expired. Reconnect to T3.")
                }
                ureq::Error::StatusCode(404) => anyhow::anyhow!("Thread no longer available."),
                _ => anyhow::anyhow!("T3 could not load the requested data."),
            })?;
        ensure!(r.status().is_success(), "Unexpected response from T3.");
        r.body_mut()
            .with_config()
            .limit(96 * 1024 * 1024)
            .read_json()
            .context("T3 returned an unsupported snapshot.")
    }
    pub fn shell(&self) -> Result<Value> {
        let s = self.get("/api/orchestration/shell")?;
        ensure!(
            s["schemaVersion"] == 2
                && s["threads"].is_array()
                && s["projects"].is_array()
                && s["eventLogId"].is_string(),
            "This version of T3 has a different sidebar format."
        );
        Ok(s)
    }
    pub fn detail(&mut self, id: &str) -> Result<super::Detail> {
        ensure!(valid_thread_id(id), "Invalid T3 thread reference.");
        let raw = self.get(&format!(
            "/api/orchestration/threads/{}/bounded?deferWork=1",
            thread_segment(id)
        ))?;
        let mut detail = super::Detail::parse(&raw);
        ensure!(detail.id == id, "T3 returned a different thread.");
        for r in &mut detail.requests {
            r.connection.clone_from(&self.generation);
            if let Some(edit) = &mut r.edit
                && edit.diff.is_empty()
            {
                let item = self.call(
                    "orchestration.getTurnItem",
                    json!({"threadId":id,"itemId":edit.id}),
                );
                if !item.is_ok_and(|reply| edit.fill(&reply["item"])) {
                    r.active = false;
                    r.warning =
                        "The proposed edit changed or could not be loaded. Review it in T3.".into();
                }
                super::Detail::check_edit(r);
            }
        }
        Ok(detail)
    }
    fn write(&mut self, v: Value) -> Result<()> {
        if self
            .socket
            .send(Message::Text(v.to_string().into()))
            .is_err()
        {
            self.broken = true;
            bail!(RPC_ERROR);
        }
        Ok(())
    }
    fn request(&mut self, name: &str, input: Value) -> Result<String> {
        self.serial += 1;
        let id = self.serial.to_string();
        self.write(json!({"_tag":"Request","id":id,"tag":name,"payload":input,"headers":[]}))?;
        Ok(id)
    }
    pub fn subscribe(&mut self, s: &super::Sidebar) -> Result<()> {
        if !self.subscription.is_empty() {
            self.write(json!({"_tag":"Interrupt","requestId":self.subscription,"interruptors":[]}))?
        }
        self.subscription=self.request("orchestration.subscribeShell",json!({
        "afterSequence":s.sequence,"eventLogId":s.event_log,"httpSnapshotFallback":true,"requestCompletionMarker":true
    }))?;
        Ok(())
    }
    fn read(&mut self) -> Result<Option<Value>> {
        if self.last_packet.elapsed() > Duration::from_secs(30) {
            self.broken = true;
            bail!("T3 stopped responding. Reconnecting…")
        }
        if self.last_ping.elapsed() > Duration::from_secs(10) {
            self.write(json!({"_tag":"Ping"}))?;
            self.last_ping = Instant::now();
        }
        let frame = match self.socket.read() {
            Ok(s) => s,
            Err(tungstenite::Error::Io(ref e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(None);
            }
            Err(_) => {
                self.broken = true;
                bail!(RPC_ERROR)
            }
        };
        self.last_packet = Instant::now();
        if frame.is_close() {
            self.broken = true;
            bail!(RPC_ERROR)
        }
        if !frame.is_text() && !frame.is_binary() {
            return Ok(None);
        }
        let msg: Value =
            serde_json::from_slice(&frame.into_data()).context("T3 sent an unreadable event.")?;
        match msg["_tag"].as_str() {
            Some("Ping") => self.write(json!({"_tag":"Pong"}))?,
            Some("Chunk") => {
                if msg["requestId"] == self.subscription {
                    self.events.extend(
                        super::array(&msg["values"])
                            .iter()
                            .filter(|v| is_shell_event(v))
                            .cloned(),
                    );
                }
                self.write(json!({"_tag":"Ack","requestId":msg["requestId"]}))?;
            }
            Some("Exit") if msg["requestId"] == self.subscription => {
                self.broken = true;
                bail!("T3 ended the sidebar subscription. Reconnecting…")
            }
            Some("Exit")
                if self
                    .artwork
                    .as_mut()
                    .is_some_and(|icons| icons.receive(&msg)) => {}
            Some("Exit") => return Ok(Some(msg)),
            Some("Defect" | "ClientProtocolError") => {
                self.broken = true;
                bail!("T3 reported a protocol error.")
            }
            _ => {}
        }
        Ok(None)
    }
    pub fn poll(&mut self) -> Result<()> {
        // Icon lookups piggyback on the shell connection. They must never wait
        // synchronously for a response or consume another command's result.
        if let Some(key) = self.artwork.as_mut().and_then(|icons| icons.next()) {
            let id = self.request("assets.createUrl", key.request())?;
            if let Some(icons) = self.artwork.as_mut() {
                icons.sent(id, key);
            }
        }
        self.read().map(|_| ())
    }
    pub fn call(&mut self, name: &str, input: Value) -> Result<Value> {
        let id = self.request(name, input)?;
        let timeout = if name == "orchestration.launchThread" {
            Duration::from_secs(90)
        } else {
            Duration::from_secs(18)
        };
        let start = Instant::now();
        while start.elapsed() < timeout {
            let Some(mut packet) = self.read()? else {
                continue;
            };
            if packet["requestId"] != id {
                continue;
            }
            let exit = &mut packet["exit"];
            if exit["_tag"] == "Success" {
                return Ok(exit["value"].take());
            }
            let error = &exit["cause"][0]["error"];
            let message = error["message"]
                .as_str()
                .unwrap_or("T3 declined this action. Check the thread in T3.");
            bail!("{}", message.chars().take(240).collect::<String>());
        }
        self.broken = true;
        bail!("No confirmation from T3. Check the thread before trying again.")
    }
}
/// Agent-created threads have composite IDs such as `thread:project:<id>:<id>`.
/// T3 percent-encodes IDs nested inside them, so `%3A` and `%25` are literal text.
pub(super) fn valid_thread_id(id: &str) -> bool {
    id.len() <= 1024
        && id.split(':').all(|part| {
            let plain = part.replace("%3A", "").replace("%25", "");
            !part.is_empty()
                && plain
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

/// A valid thread ID as one URL path segment. The receiver decodes it once.
fn thread_segment(id: &str) -> String {
    id.replace('%', "%25")
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_link_is_bound_to_a_local_environment_and_contains_no_prompt() {
        assert_eq!(
            thread_link("env-10", "thread_2").unwrap(),
            "t3code://threads/env-10/thread_2"
        );
        for input in ["", "../x", "x?prompt=launch", "a#b", "a b", "%2f", "x/new"] {
            assert!(thread_link("env", input).is_err());
            assert!(thread_link(input, "thread").is_err());
        }
    }
    #[test]
    fn composite_thread_ids_are_accepted_and_escaped_once() {
        for id in [
            "7c811d08-1d0c-476a-9670-e88a7bf687fe",
            "mcp:000501d2-ff90-4c26-bac6-75e51fa6d91f",
            "thread:project:3c401717-693a-4053-b4b2-1531758d943c:7c811d08-1d0c-476a-9670-e88a7bf687fe",
            "thread:mcp:74e8edf3:round1:0",
        ] {
            assert_eq!(
                thread_link("env", id).unwrap(),
                format!("t3code://threads/env/{id}")
            );
        }
        assert_eq!(
            thread_link("env", "thread:delegated-task:command%3Amcp%253Atask").unwrap(),
            "t3code://threads/env/thread:delegated-task:command%253Amcp%25253Atask"
        );
        for bad in [
            "thread:", ":a", "a::b", "a:../b", "a:b?c", "a%2Fb", "a%", "a%3",
        ] {
            assert!(!valid_thread_id(bad), "{bad}");
        }
        assert!(!valid_thread_id(&"a".repeat(1025)));
        assert!(!valid_id("thread:project"));
    }
    #[test]
    fn desktop_shortcut_is_bound_to_the_saved_machine_and_thread() {
        use crate::t3::{Catalog, DesktopProject, DesktopThread, Environment};
        let mut catalog = Catalog::default();
        catalog.environment.id = "local".into();
        catalog.linked.push(Environment {
            id: "remote".into(),
            projects: vec![DesktopProject {
                threads: vec![DesktopThread {
                    id: "thread-54".into(),
                    title: "Draft".into(),
                }],
                ..Default::default()
            }],
            ..Default::default()
        });
        let destination = |env, id| desktop_destination(&catalog, env, id);
        assert_eq!(
            destination("remote", Some("thread-54")).unwrap().as_deref(),
            Some("t3code://threads/remote/thread-54")
        );
        assert!(destination("remote", None).unwrap().is_none());
        assert!(destination("remote", Some("new")).is_err());
        assert!(destination("local", Some("thread-54")).is_err());
        assert!(destination("missing", None).is_err());
        assert!(destination("remote", Some("thread-54?prompt=data")).is_err());
    }

    #[test]
    fn repository_enrichment_never_supersedes_thread_updates() {
        let refresh = json!({"kind":"snapshot","resolvedRepositoryIdentityRoots":[],
            "snapshot":{"snapshotSequence":9,"threads":[],"projects":[]}});
        assert!(!is_shell_event(&refresh));
        assert!(is_shell_event(
            &json!({"kind":"snapshot","snapshot":refresh["snapshot"]})
        ));
        assert!(is_shell_event(
            &json!({"kind":"thread.updated","sequence":9})
        ));
    }
    #[test]
    #[ignore = "creates an isolated T3 profile with the installed Nightly server"]
    fn t3_isolated_contract() {
        let run = crate::t3::integration::Isolated::start().unwrap();
        let profile = run.base.clone();
        assert_ne!(
            profile.canonicalize().unwrap(),
            home().canonicalize().unwrap_or_default()
        );
        assert!(profile.join("perch-test-only").is_file());
        let mut link = Link::connect(&profile, false).unwrap();
        let shell = link.shell().unwrap();
        assert_eq!(shell["schemaVersion"], 2);
        let cfg = link.call("server.getConfig", json!({})).unwrap();
        assert!(cfg["providers"].is_array());
        let scratch = link.call("projects.ensureScratch", json!({})).unwrap();
        assert!(scratch["projectId"].is_string());
        assert!(shell["threads"].is_array());
    }
    #[test]
    #[ignore = "read-only environment and icon check on a running T3 instance"]
    fn t3_read_only_project_artwork() -> Result<()> {
        use crate::t3::{Catalog, Event, Sidebar, artwork::Artwork};
        let mut link = Link::connect(&home(), true)?;
        let cfg = link.call("server.getConfig", json!({}))?;
        let mut catalog = Catalog::parse(&cfg);
        assert!(!catalog.environment.id.is_empty() && !catalog.environment.label.is_empty());
        if cfg["environment"]["capabilities"]["peerLinks"] == true {
            catalog.add_links(&link.call("peerLinks.names", json!({}))?);
        }
        let list = Sidebar::from_value(
            &link.shell()?,
            true,
            false,
            chrono::Utc::now().timestamp_millis(),
        );
        let keys: std::collections::HashSet<_> = list
            .projects
            .iter()
            .filter_map(|p| p.favicon.clone())
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        link.artwork = Artwork::start(link.port, tx);
        link.artwork.as_mut().unwrap().sync(&list.projects);
        link.subscribe(&list)?;
        let start = Instant::now();
        let mut interleaved = false;
        let mut finished = 0;
        let mut images = 0;
        while finished < keys.len() {
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "Icon responses timed out"
            );
            link.poll()?;
            if !interleaved {
                interleaved = true;
                let other = link.call("server.getConfig", json!({}))?;
                ensure!(
                    other["environment"] == cfg["environment"],
                    "Concurrent RPC failed"
                );
            }
            while let Ok(Event::Artwork(key, image)) = rx.try_recv() {
                assert!(keys.contains(&key));
                finished += 1;
                if let Some(icon) = image {
                    assert!(icon.width() <= 64 && icon.height() <= 64);
                    images += 1;
                }
            }
        }
        println!(
            "Local environment, {} linked, {} projects, {images} images, {} monograms",
            catalog.linked.len(),
            list.projects.len(),
            finished - images
        );
        Ok(())
    }
    #[test]
    #[ignore = "read-only inventory on a running T3 instance"]
    fn t3_read_only_inventory() {
        let mut link = Link::connect(&home(), true).unwrap();
        let shell = link.shell().unwrap();
        assert_eq!(shell["schemaVersion"], 2);
        let now = chrono::Utc::now().timestamp_millis();
        let sidebar = crate::t3::Sidebar::from_value(&shell, true, false, now);
        let cfg = link.call("server.getConfig", json!({})).unwrap();
        let catalog = crate::t3::Catalog::parse(&cfg);
        for p in &catalog.profiles {
            let source = crate::t3::array(&cfg["providers"])
                .iter()
                .find(|v| v["instanceId"] == p.id)
                .unwrap();
            if let Some(display) = source["displayName"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
            {
                assert_eq!(p.name, display.trim());
            }
            let prefs = &cfg["settings"]["providerModelPreferences"][&p.id];
            let rows = catalog
                .models
                .iter()
                .filter(|m| m.provider == p.id && !m.hidden)
                .collect::<Vec<_>>();
            assert!(rows.iter().all(|m| {
                m.selection["instanceId"] == p.id
                    && !crate::t3::array(&prefs["hiddenModels"])
                        .iter()
                        .any(|slug| slug == &m.slug)
            }));
            println!(
                "Profile {}: {} visible, {} starred, {} with reasoning options",
                p.initials,
                rows.len(),
                rows.iter().filter(|m| m.favorite).count(),
                rows.iter().filter(|m| m.effort.is_some()).count()
            );
        }
        let mut with_default = 0;
        for project in &sidebar.projects {
            let value = &project.model;
            let Some(control) = catalog
                .model(
                    value["instanceId"].as_str().unwrap_or_default(),
                    value["model"].as_str().unwrap_or_default(),
                )
                .and_then(|m| m.effort.as_ref())
            else {
                continue;
            };
            if let Some(saved) = crate::t3::array(&value["options"])
                .iter()
                .find(|o| o["id"] == control.id)
                && control.levels.iter().any(|l| l.value == saved["value"])
            {
                assert!(
                    control
                        .selected(&value["options"], None)
                        .is_some_and(|l| l.value == saved["value"])
                );
                with_default += 1;
            }
        }
        println!("Verified {with_default} stored project effort levels.");
        println!(
            "Verified {} project rows, {} sidebar entries and {} providers",
            sidebar.projects.len(),
            sidebar.order.len(),
            crate::t3::array(&cfg["providers"]).len()
        );
    }
}
