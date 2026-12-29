# Perch

A small Windows 11 bar for T3 Code, Spotify and Windows sound. Perch is an independent Rust app, unaffiliated with T3 Tools or Spotify.

![Compact Perch bar with sample work and music](docs/screens/bar.png)

**[Download Perch.exe for Windows 11 (x64)](https://github.com/CoryFishi/Perch/releases/latest/download/Perch.exe)** · [Release notes and SHA-256 checksum](https://github.com/CoryFishi/Perch/releases/latest)

## Start here

Save **Perch.exe** in a folder you want to keep and open it. It's a portable, unsigned app. Windows may show a publisher warning. To verify the download, run `Get-FileHash .\Perch.exe -Algorithm SHA256` in PowerShell from the download folder and compare the hash with the one on the release page.

Press **Ctrl + Alt + Space** to open Scratch. Type a prompt and press **Enter** to start a thread. **Shift + Enter** inserts a line. **Esc** closes a menu, goes back or collapses the bar. When you collapse it, Perch tries to return focus to the previous window.

Use the local **T3 Code Nightly** desktop app for agent work. Sound controls run independently. To control Spotify, start playback in the Spotify desktop app.

The app runs as your regular Windows user. It installs no service or startup entry. Launching it again reveals the existing bar. Right-click its **P** in the system tray to open Scratch, Threads, Sound or Settings, hide or show the bar, or quit.

| Control | What it does |
| --- | --- |
| **T3** | Show the local thread list. The green indicator counts running or waiting work. Search by title, group or project. |
| **Bell** | Filter to requests that need your attention. Click again for all threads. |
| **Scratch** | Start a new thread. Choose a project, model or permission mode if needed. A project can use a new Git worktree. The default base is HEAD. |
| **Chat** | Send a follow-up, steer the active turn or queue a separate one. When a turn is active, Enter steers and **Queue** schedules the follow-up. |
| **Review** or **Question** | Review the details, choose a response and confirm a permission, or send answers. Closing the panel grants nothing. |
| **Changes** | See saved changes from T3 checkpoints. Use the arrows on large diffs to move through pages. |
| **Manage** | Pin, unpin, snooze, wake, settle, reopen, stop an active turn or open related threads. Stopping one turn lets the queue continue. |
| **Open icon** | Ask T3 Code to open the selected thread. Use this for private requests and full history. |
| **Song title** | Open Spotify. When Windows exposes a Spotify session, the bar also offers play or pause and next. |
| **Speaker** | Select the default output and adjust master and app volume. **Windows Sound** opens system settings. |
| **Microphone** | Toggle mute for the Windows default recording endpoint. Green means unmuted, rose with a slash means muted, and gray means unavailable. |

## Layout and alerts

Click **T3 → gear**. **Edge** opens a single panel flush with the top of the focused monitor. **Floating** leaves a small margin and shows a split view when the display is wide enough. Change the Scratch shortcut here if another program already uses it. The tray still works if the shortcut is off.

Perch moves one bar between screens. It stays in place while you interact with it. Full-screen apps suppress the compact window and alert sounds. The shortcut can still summon Scratch. The temporary alert shows the thread that completed, failed or needs a decision. Click the alert to open it. Turn the sound off or try the soft cue in Settings.

### Screens from the app

These examples use simulated threads, music and devices. [Scratch](docs/screens/scratch.png), [Threads](docs/screens/list.png), [Question](docs/screens/float-question.png), [Sound mixer](docs/screens/mixer.png) and [Settings](docs/screens/settings.png) show the other controls. The Windows region clips the area beside and under the Floating pill after rendering.

![Floating view with a proposed edit and the available permission choices](docs/screens/float-edit.png)

## How your work is handled

- Opening the bar, browsing its last in-memory list, changing audio or writing a draft leaves a closed T3 alone. Opening a thread or submitting work can launch T3. A fresh Perch session has no cached list until it connects.
- New work defaults to **Ask first**, even if the T3 desktop uses a more permissive default. Pick another mode deliberately. An unfinished prompt keeps its destination. A fresh prompt starts in Scratch.
- The app uses T3's own agent accounts and permissions. Real prompts run real work and can incur provider charges. If a send times out, check the thread in T3 before trying again.
- Review cards use T3's permitted choices. Session and project approvals may affect future actions. Perch displays warnings and checks that the same request and proposed edit are still live before sending a decision. If T3 supplies paths without a patch, the card says so. Secret, sign-in and unsupported requests stay in T3.
- Only layout, shortcut and alert sound preferences are saved by Perch in `%LOCALAPPDATA%\Perch\settings.json`. Unsent text is held in memory and lost on exit. T3 stores work you submit. A copy button writes the selected message or diff to your Windows clipboard.

## Compatibility and recovery

Perch targets the local Windows installation of T3 Code Nightly. It reads the local profile in `%USERPROFILE%\.t3` or `T3CODE_HOME` and looks for the desktop in `%LOCALAPPDATA%\Programs\t3code`. **Settings → Reconnect** refreshes the connection and model list without launching a closed desktop. If an update changes Nightly's protocol, use T3 for work until the adapter is updated. Windows sound and Spotify operate independently.

The sidebar follows the connected local profile. Remote environments, private filters, transient drag positions, unsent desktop drafts and each client's collapsed groups may differ. Perch shows recent text and activity. Open T3 for older history, attachments, special tools and rich content.

The Windows mic button controls the default device. An app with its own mute or a different input can behave differently. Perch never starts a microphone recording. Output selection targets the console and multimedia defaults and preserves the communications role. Some apps pin their own devices. If switching fails, use **Windows Sound**. The mixer lists Windows audio sessions on the chosen output, grouped by executable when possible. Spotify requires a desktop media session. A browser playing music is left alone.

## Build and verify from source

Use stable x64 Rust with the MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. From the checkout in PowerShell, build the portable executable with the following commands.

```powershell
cargo build --release --locked
New-Item -ItemType Directory -Path .\dist -Force | Out-Null
Copy-Item -LiteralPath .\target\release\perch.exe -Destination .\dist\Perch.exe -Force
```

Quit the running copy before replacing its executable. To explore simulated controls independently of T3 and Windows audio, use `cargo run --locked -- --demo --floating --show edit`. To inspect only counts and availability, use `cargo run --locked -- --diagnose`.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
```

For the full Windows checks, quit Perch and leave local Nightly running. The UI tests use a separate, inactive desktop. These checks create disposable T3 profiles, use Git for a temporary worktree and adjust only a new silent test audio session. The scripted provider never runs a model or a command.

```powershell
cargo build --locked --example fixture_provider
cargo test --all-targets --locked -- --include-ignored --test-threads=1
```

To repeat just the native UI checks on the packaged executable, use the following commands after the build steps above. These checks compare the portable executable to the release build, exercise the controls and save simulated screenshots under `target`.

```powershell
$env:PERCH_TEST_PACKAGE = '1'
try {
    cargo test --test windows --locked -- --ignored --test-threads=1
} finally {
    Remove-Item -LiteralPath Env:\PERCH_TEST_PACKAGE
}
```

See the [design](docs/superpowers/specs/2026-12-29-perch-design.md), [T3 integration notes](docs/t3-integration.md) and [Windows test report](docs/windows-verification.md).
