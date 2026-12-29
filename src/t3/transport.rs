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
fn thread_link(environment: &str, id: &str) -> Result<String> {
    ensure!(
        valid_id(environment) && valid_id(id),
        "Open this thread from T3 Code."
    );
    Ok(format!("t3code://threads/{environment}/{id}"))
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

pub struct Link {
    origin: String,
    bearer: String,
    http: ureq::Agent,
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
            origin: format!("http://{addr}"),
            bearer,
            http: config.into(),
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
        })
    }
    pub(super) fn get(&self, path: &str) -> Result<Value> {
        let mut r = self
            .http
            .get(format!("{}{}", self.origin, path))
            .header("Authorization", &self.bearer)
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
        ensure!(valid_id(id), "Invalid T3 thread reference.");
        let raw = self.get(&format!(
            "/api/orchestration/threads/{id}/bounded?deferWork=1"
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
    #[ignore = "read-only inventory on a running T3 instance"]
    fn t3_read_only_inventory() {
        let mut link = Link::connect(&home(), true).unwrap();
        let shell = link.shell().unwrap();
        assert_eq!(shell["schemaVersion"], 2);
        let now = chrono::Utc::now().timestamp_millis();
        let sidebar = crate::t3::Sidebar::from_value(&shell, true, false, now);
        let cfg = link.call("server.getConfig", json!({})).unwrap();
        println!(
            "Verified {} project rows, {} sidebar entries and {} providers",
            sidebar.projects.len(),
            sidebar.order.len(),
            crate::t3::array(&cfg["providers"]).len()
        );
    }
}
