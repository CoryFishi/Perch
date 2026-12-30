<p align="center">
  <a href="https://github.com/CoryFishi/Perch/releases/latest">
    <img src="docs/banner.png" alt="Perch: your agents, music and sound in one small bar. For T3 Code, Spotify and Windows 11.">
  </a>
</p>

<h1 align="center">Perch</h1>

<p align="center">
A small Windows 11 bar for T3 Code, Spotify and Windows sound.<br>
One portable app, written in Rust.
</p>

<p align="center">
    <a href="https://github.com/CoryFishi/Perch/releases/latest/download/Perch.exe"><b>Download</b></a> •
    <a href="docs/guide.md"><b>Guide</b></a> •
    <a href="https://github.com/CoryFishi/Perch/releases/latest"><b>Release notes</b></a> •
    <a href="https://github.com/CoryFishi/Perch/issues"><b>Issues</b></a> •
    <a href="CONTRIBUTING.md"><b>Contributing</b></a>
</p>

<p align="center">
  <img src="docs/screens/float-edit.png" alt="Perch in its floating view, with a proposed edit and the available permission choices">
</p>

# What is Perch?

Perch sits at the top of your screen, so you can check on your agents or change the music without leaving the window you are in.

- **Agents.** Start T3 Code threads, read replies, answer questions and review permission requests.
- **Music.** See what Spotify is playing, skip, seek and set its volume. No Spotify sign-in is needed.
- **Sound.** Switch outputs, adjust each app's volume and mute your default microphone.

Perch is an independent app, unaffiliated with T3 Tools or Spotify.

# Installation

You need Windows 11 (x64). Agent work needs the local **T3 Code Nightly** desktop app, and music control needs the Spotify desktop app. Sound controls work without either.

1. **[Download Perch.exe](https://github.com/CoryFishi/Perch/releases/latest/download/Perch.exe)** and save it in a folder you want to keep.
2. Open it. Perch is unsigned, so Windows may show a publisher warning.
3. Press **Ctrl + Alt + Space** or click the **bot → + New thread**, type a prompt and press **Enter**.

Perch is portable. It runs as your regular Windows user and installs no service or startup entry. Right-click its **P** in the system tray to open a panel, hide the bar or quit.

> To verify the download, run `Get-FileHash .\Perch.exe -Algorithm SHA256` in PowerShell from the download folder and compare the hash with the one on the [release page](https://github.com/CoryFishi/Perch/releases/latest).

# Screenshots

These use simulated projects, profiles, threads, music and devices. There are [more in the guide](docs/guide.md#screens-from-the-app).

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/screens/activity.png" alt="Thread list grouped into active, working and settled"><br><b>Threads</b></td>
    <td width="50%" valign="top"><img src="docs/screens/reply.png" alt="A formatted agent reply with links and a code block"><br><b>Chat</b></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screens/model.png" alt="Model picker with provider profiles, reasoning levels and permission modes"><br><b>Models and permissions</b></td>
    <td width="50%" valign="top"><img src="docs/screens/float-question.png" alt="An agent question with answers to choose from in the floating view"><br><b>Questions</b></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/screens/music.png" alt="Music panel with album cover, seeking, shuffle and repeat"><br><b>Music</b></td>
    <td width="50%" valign="top"><img src="docs/screens/mixer.png" alt="Sound panel with output, master volume, microphone and app volumes"><br><b>Sound</b></td>
  </tr>
</table>

# Features

### Agents

- **Threads.** Search by title, group, project, folder or environment. The number beside the bot counts running or waiting work.
- **New threads.** Start in Scratch or a project, on this PC or a [linked machine](docs/guide.md#projects-and-environments), with an optional Git worktree.
- **Chat.** Read formatted replies with tables and code blocks. Send a follow-up, steer the active turn or queue the next message.
- **Requests.** Review permissions and proposed edits, or answer an agent's questions. Closing a panel grants nothing.
- **Models.** Pick a [provider profile](docs/guide.md#provider-profiles), model, reasoning level and permission mode in one place.
- **Voice.** Hold a key and [ask Perch](docs/guide.md#voice) what needs you, hear a reply, answer it, start a thread or turn down the music. Choose who reads to you, including [natural voices](docs/guide.md#voice) that run on your PC. Off until you turn it on.
- **Attachments and dictation.** Attach files or paste pictures, and [dictate](docs/guide.md#attachments-and-dictation) with the speech model you chose in T3.

### Music and sound

- **Spotify.** Album cover, seeking, previous, next, shuffle, repeat and volume.
- **Mixer.** Output device, master volume and a slider for each app.
- **Microphone.** Mute or unmute the default Windows input.
- **Calls.** [Pause Spotify for Teams](docs/guide.md#music-during-calls) and turn it down for Discord, then put it back.

### The bar

- **Layout.** Keep it flush with the top edge, or floating with a wider split view.
- **Glass.** Blur, Liquid or off.
- **Monitors.** Follow the mouse between screens, or stay on one.
- **Alerts.** See which thread completed, failed or needs a decision. Full-screen apps suppress alerts and the compact bar.
- **Agent icon.** Pip, Byte, Scout or Owl.

The [guide](docs/guide.md) explains every control.

# Privacy and permissions

- Prompts go through T3 and its own agent accounts. They run real work and can incur provider charges.
- [AI help with missed voice questions](docs/guide.md#help-with-missed-questions) is off by default. Turning it on can send short, unmatched transcripts to T3’s cleanup model and incur provider charges.
- New local threads start in **Auto**, which can approve actions without prompting you. Choose **Ask first** in the model picker to review protected actions yourself.
- Unsent text, attachments and recordings stay in memory and are lost when you quit. Settings are saved in `%LOCALAPPDATA%\Perch\settings.json`.

Read [how your work is handled](docs/guide.md#how-your-work-is-handled) for the details, and [compatibility and recovery](docs/guide.md#compatibility-and-recovery) if something stops working.

# Build and verify from source

Use stable x64 Rust 1.99 or newer with the MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. From the checkout in PowerShell, build the portable executable with the following commands.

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

# Contributing

Bug fixes, features and documentation improvements are welcome. Start with the [contributor guide](CONTRIBUTING.md), and report vulnerabilities as described in [SECURITY.md](SECURITY.md).

# License

[MIT](LICENSE)
