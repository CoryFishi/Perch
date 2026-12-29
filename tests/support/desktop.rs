//! A real, inactive Win32 desktop for the test thread and its Perch child.
//! User input and full-screen windows stay on the user's desktop. No desktop switch.
use std::{
    collections::BTreeMap,
    ffi::OsString,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GENERIC_ALL, WAIT_OBJECT_0},
    System::{StationsAndDesktops::*, Threading::*},
    UI::Input::KeyboardAndMouse::SetKeyboardState,
};

pub struct Desktop {
    handle: HDESK,
    prior: HDESK,
    name: Vec<u16>,
}

impl Desktop {
    pub fn create() -> Self {
        let name = format!("PerchTest{}\0", uuid::Uuid::new_v4())
            .encode_utf16()
            .collect::<Vec<_>>();
        // SAFETY: valid UTF-16 name and no inherited handles. Only this test
        // thread changes its desktop. The input desktop is never switched.
        unsafe {
            let prior = GetThreadDesktop(GetCurrentThreadId());
            assert!(!prior.is_null());
            let handle = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            assert!(
                !handle.is_null(),
                "CreateDesktopW: {}",
                std::io::Error::last_os_error()
            );
            let guard = Self {
                handle,
                prior,
                name,
            };
            assert_ne!(
                SetThreadDesktop(handle),
                0,
                "SetThreadDesktop: {}",
                std::io::Error::last_os_error()
            );
            guard
        }
    }

    pub fn launch(&self, demo: bool, overrides: &[(&str, &Path)]) -> Process {
        self.start(
            if demo {
                " --demo --virtual-pointer"
            } else if overrides.iter().any(|(name, path)| {
                *name == "T3CODE_HOME" && path.join("perch-test-only").is_file()
            }) {
                " --virtual-pointer"
            } else {
                ""
            },
            overrides,
        )
    }

    pub fn capture(&self, scene: &str) -> Process {
        assert!(scene.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
        let (mode, page) = match scene.strip_prefix("float-") {
            Some(page) => (" --floating", page),
            None => ("", scene),
        };
        self.start(
            &format!(" --demo{mode} --show {page} --capture target/test-perch-{scene}.png"),
            &[],
        )
    }

    fn start(&self, flags: &str, overrides: &[(&str, &Path)]) -> Process {
        // CommandExt::desktop is unstable. Use STARTUPINFO directly, with the
        // exact Cargo binary and fixed switches. No command interpreter.
        let exe = if std::env::var("PERCH_TEST_PACKAGE").as_deref() == Ok("1") {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), r"\dist\Perch.exe");
            let built = if cfg!(debug_assertions) {
                concat!(env!("CARGO_MANIFEST_DIR"), r"\target\release\perch.exe")
            } else {
                env!("CARGO_BIN_EXE_perch")
            };
            assert!(
                std::fs::read(path).unwrap() == std::fs::read(built).unwrap(),
                "The portable executable must match the local release build"
            );
            path
        } else {
            env!("CARGO_BIN_EXE_perch")
        };
        let mut args = format!("\"{exe}\"{flags}\0")
            .encode_utf16()
            .collect::<Vec<_>>();
        let path = format!("{exe}\0").encode_utf16().collect::<Vec<_>>();
        let mut desktop = self.name.clone();
        let start = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: desktop.as_mut_ptr(),
            ..Default::default()
        };
        let environment = environment(overrides);
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: all buffers are NUL-terminated and live through CreateProcess.
        // On success the process guard owns hProcess. The primary thread handle
        // is not needed by the tests.
        unsafe {
            assert_ne!(
                CreateProcessW(
                    path.as_ptr(),
                    args.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                    environment.as_ptr().cast(),
                    null(),
                    &start,
                    &mut info
                ),
                0,
                "CreateProcessW: {}",
                std::io::Error::last_os_error()
            );
            CloseHandle(info.hThread);
            Process {
                handle: OwnedHandle::from_raw_handle(info.hProcess),
                id: info.dwProcessId,
            }
        }
    }
}

fn environment(overrides: &[(&str, &Path)]) -> Vec<u16> {
    let mut env: BTreeMap<String, OsString> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().to_uppercase(), v))
        .collect();
    for &(name, path) in overrides {
        env.insert(name.to_owned(), path.as_os_str().to_owned());
    }
    let mut block = Vec::new();
    for (name, value) in env {
        block.extend(name.encode_utf16());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: restores the same thread after the test closes its windows.
        unsafe {
            SetThreadDesktop(self.prior);
            CloseDesktop(self.handle);
        }
    }
}

// Keyboard state for a new Windows thread can include a modifier that was held
// at process startup. Only join the two private queues and clear their initial
// state. No global keyboard events or changes on the interactive desktop.
pub struct Input(u32, u32);
impl Input {
    pub fn connect(target: u32) -> Self {
        // SAFETY: both threads belong to this test's inactive desktop, and
        // the caller has verified the target's process ID.
        unsafe {
            let caller = GetCurrentThreadId();
            assert_ne!(
                AttachThreadInput(caller, target, 1),
                0,
                "Cannot join test input queues: {}",
                std::io::Error::last_os_error()
            );
            let guard = Self(caller, target);
            assert_ne!(SetKeyboardState([0; 256].as_ptr()), 0);
            guard
        }
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: disconnect precisely the two queues joined above.
        unsafe {
            AttachThreadInput(self.0, self.1, 0);
        }
    }
}

pub struct Process {
    handle: OwnedHandle,
    pub id: u32,
}
impl Process {
    pub fn finished(&self) -> bool {
        // SAFETY: borrowed handle to the child returned by CreateProcessW.
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }
    pub fn finish(&self) {
        if !self.finished() {
            // SAFETY: a failing test can only stop its own child via this handle.
            unsafe {
                TerminateProcess(self.handle.as_raw_handle(), 1);
                WaitForSingleObject(self.handle.as_raw_handle(), 5000);
            }
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.finish();
    }
}
