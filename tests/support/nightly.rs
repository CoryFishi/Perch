//! Disposable Windows integration backend used by Rust protocol and native UI tests.
use super::transport;
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    env, fs,
    net::TcpListener,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::PathBuf,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

// Keep Nightly's test-only subprocesses inside one disposable Windows job.
// This also prevents provider discovery from outliving its temporary home.
fn test_job(server: &Child) -> Result<OwnedHandle> {
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: an unnamed job with no inherited handles. Only the newly
    // spawned child belongs to this job. The guard is its sole owner.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        ensure!(!raw.is_null(), "Could not create the isolated job");
        let job = OwnedHandle::from_raw_handle(raw);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of_val(&info) as u32
            ) != 0,
            "Could not configure the isolated job"
        );
        ensure!(
            AssignProcessToJobObject(raw, server.as_raw_handle()) != 0,
            "Failed to isolate the test backend"
        );
        Ok(job)
    }
}

pub(crate) struct Isolated {
    job: Option<OwnedHandle>,
    server: Child,
    pub(crate) base: PathBuf,
    pub(crate) port: u16,
}

impl Drop for Isolated {
    fn drop(&mut self) {
        drop(self.job.take());
        let _ = self.server.kill();
        let _ = self.server.wait();
        let Ok(root) = self.base.canonicalize() else {
            return;
        };
        let Ok(temp) = env::temp_dir().canonicalize() else {
            return;
        };
        if root.parent() == Some(temp.as_path())
            && root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("perch-nightly-")
            && root.join("perch-test-only").is_file()
            && Some(&root) != transport::home().canonicalize().ok().as_ref()
        {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if fs::remove_dir_all(&root).is_ok() || !root.exists() || Instant::now() >= deadline
                {
                    break;
                }
                sleep(Duration::from_millis(80))
            }
        }
    }
}
impl Isolated {
    pub(crate) fn fresh_home() -> PathBuf {
        env::temp_dir().join(format!("perch-nightly-{}", uuid::Uuid::new_v4()))
    }
    pub(crate) fn start() -> Result<Self> {
        Self::start_at(Self::fresh_home())
    }
    pub(crate) fn start_at(base: PathBuf) -> Result<Self> {
        let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/debug/examples/fixture_provider.exe");
        ensure!(
            bin.is_file(),
            "Run cargo build --example fixture_provider first."
        );
        let exe = transport::desktop().context("T3 Code must be installed")?;
        let cli = exe
            .parent()
            .unwrap()
            .join("resources/server.asar/apps/server/dist/bin.mjs");
        ensure!(
            exe.parent()
                .unwrap()
                .join("resources/server.asar")
                .is_file(),
            "Missing Nightly server bundle"
        );
        ensure!(base.parent() == Some(env::temp_dir().as_path()) && !base.exists());
        fs::create_dir(&base)?;
        let profile = base.join("userdata");
        let provider = base.join("fixture");
        let appdata = base.join("Roaming");
        let local = base.join("Local");
        let fake = provider.join("perch-test-provider.exe");
        for p in [&profile, &provider, &appdata, &local] {
            fs::create_dir(p)?
        }
        fs::write(base.join("perch-test-only"), "")?;
        fs::write(provider.join("perch-test-only"), "")?;
        fs::copy(bin, &fake)?;
        let instance = json!({"instanceId":"perch-fixture","model":"perch-fixture"});
        let settings = json!({"providerInstances":{
            "perch-fixture":{"driver":"codex","enabled":true,"displayName":"Perch fixture",
                "config":{"binaryPath":fake,"homePath":provider,"setupMode":"existing","enabled":true}},
            "codex":{"driver":"codex","enabled":false}
        },"autoUpdateProviders":false,"defaultModelSelection":instance,"defaultRuntimeMode":"approval-required"});
        fs::write(
            profile.join("settings.json"),
            serde_json::to_vec_pretty(&settings)?,
        )?;
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut cmd = Command::new(exe);
        cmd.env_clear();
        for key in [
            "SystemRoot",
            "WINDIR",
            "COMSPEC",
            "PATHEXT",
            "TEMP",
            "TMP",
            "OS",
            "PROCESSOR_ARCHITECTURE",
            "ProgramData",
            "ProgramFiles",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let sys = PathBuf::from(env::var_os("SystemRoot").unwrap());
        let git = PathBuf::from(env::var_os("ProgramFiles").unwrap()).join("Git/cmd");
        let server = cmd
            .current_dir(&base)
            .env("PATH", env::join_paths([sys.join("System32"), sys, git])?)
            .env("USERPROFILE", &base)
            .env("HOME", &base)
            .env("LOCALAPPDATA", local)
            .env("APPDATA", appdata)
            .env("CODEX_HOME", &provider)
            .env("T3CODE_HOME", &base)
            .env("ELECTRON_RUN_AS_NODE", "1")
            .env("T3CODE_DESKTOP_CLI_LAUNCHER", "1")
            .env("T3CODE_TELEMETRY_DISABLED", "1")
            .env("DO_NOT_TRACK", "1")
            .env("npm_config_offline", "true")
            .env("npm_config_update_notifier", "false")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .arg(cli)
            .arg("serve")
            .arg("--base-dir")
            .arg(&base)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--no-browser",
                "--log-level",
                "error",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x08000000)
            .spawn()?;
        let mut run = Self {
            server,
            base,
            port,
            job: None,
        };
        run.job = Some(test_job(&run.server)?);
        let start = Instant::now();
        while !transport::can_connect(&run.base) {
            ensure!(
                run.server.try_wait()?.is_none(),
                "Nightly exited during setup."
            );
            ensure!(
                start.elapsed() < Duration::from_secs(20),
                "Nightly startup timeout"
            );
            sleep(Duration::from_millis(150))
        }
        ensure!(transport::local_port(&run.base)? == run.port);
        Ok(run)
    }
    pub(crate) fn events(&self) -> String {
        fs::read_to_string(self.base.join("fixture/fixture-events.txt")).unwrap_or_default()
    }
}
