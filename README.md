# Perch

A small Windows 11 bar for T3 Code, Spotify and Windows sound. Perch is an independent Rust app, unaffiliated with T3 Tools or Spotify.

![Compact Perch bar with sample work and music](docs/screens/bar.png)

**[Download Perch.exe for Windows 11 (x64)](https://github.com/CoryFishi/Perch/releases/latest/download/Perch.exe)** · [Release notes and SHA-256 checksum](https://github.com/CoryFishi/Perch/releases/latest)

## Start here

Save **Perch.exe** in a folder you want to keep and open it. It's a portable, unsigned app. Windows may show a publisher warning. To verify the download, run `Get-FileHash .\Perch.exe -Algorithm SHA256` in PowerShell from the download folder and compare the hash with the one on the release page.

Click the **bot → + New thread** or press **Ctrl + Alt + Space**. A fresh draft starts in Scratch. Use **Environment** and **Project** at the top to choose where to work. Click the model name inside the text box to pick a provider profile, then type a prompt and click the **arrow** or press **Enter**. **Shift + Enter** inserts a line. **Esc** closes a menu, goes back or collapses the bar. When you collapse it, Perch tries to return focus to the previous window.

Use the local **T3 Code Nightly** desktop app for agent work. Sound controls run independently. To control Spotify, start playback in the Spotify desktop app. No Spotify sign-in is needed.

The app runs as your regular Windows user. It installs no service or startup entry. Launching it again reveals the existing bar. Right-click its **P** in the system tray to open Scratch, Threads, Sound or Settings, hide or show the bar, or quit.

| Control | What it does |
| --- | --- |
| **Bot** | Open the local thread list. The number beside the bot counts running or waiting work. Search by title, group, project, folder or environment. |
| **Environment name** | Choose this PC or a linked machine. Start in Scratch or a project, or open a recent remote thread in T3. |
| **All projects** | Search projects by name or folder. Select one to filter the thread list, or use **+ New** beside it to start a thread there. Select **All projects** to clear the filter. |
| **Bell** | Show pending requests across every local project. Click again for all threads. |
| **+ New thread** | Start in Scratch or the filtered project. Choose **Environment** and **Project**, then click the model name for more settings. For a new Git worktree, turn on **Worktree** and optionally change the base from HEAD. |
| **Model name** | Choose a profile, model, reasoning level and permissions in one picker. Click **Done** to return to your draft. Local threads default to **Auto**. Linked machines use **Ask first**. |
| **Chat** | Read [formatted replies](docs/screens/reply.png) with links, tables and code blocks. Web links open in your browser and file links show the file in File Explorer. Code blocks have **copy** and **wrap** buttons. Send a follow-up, steer the active turn or queue a separate one. When a turn is active, Enter steers. The buttons beside the arrow stop the turn or queue the message for after it. |
| **Paperclip** | [Attach files or pictures](docs/screens/attached.png), or paste them into the text box with **Ctrl + V**. |
| **Microphone in the text box** | [Dictate](docs/screens/dictating.png). Click the check mark or press **Enter** to add the words to your message, or **Esc** to discard the recording. |
| **Review** or **Question** | Review the details, choose a response and confirm a permission, or send answers. Closing the panel grants nothing. |
| **Changes** | See saved changes from T3 checkpoints. Use the arrows on large diffs to move through pages. |
| **Manage** | Pin, unpin, snooze, wake, settle, reopen, stop an active turn or open related threads. Stopping one turn lets the queue continue. |
| **Open icon** | Ask T3 Code to open the selected thread. Use this for private requests and full history. |
| **Song title** | Open [Music](docs/screens/music.png) for the album cover, seeking, previous, next, shuffle, repeat and Spotify’s volume. Play or pause and next are also on the bar. When no song is available, it opens Spotify. |
| **Speaker** | Open Sound to switch outputs and adjust master and app volume. **Windows Sound** opens system settings. |
| **Sound → Windows default mic** | Click the row or switch to mute or unmute the default Windows input. Green means on, a red slash means muted, and gray means unavailable. |

### Projects and environments

Active rows show the project above the title and the T3 environment below it. Settled rows use the project icon for a compact history. Perch displays T3's artwork, chosen emoji, Lucide icon or colored initials. **No project** means the thread started in Scratch.

Open [Environments](docs/screens/choose-environment.png) from **New thread**, or click the machine name in **Threads**. Choose a [linked machine](docs/screens/desktop-projects.png), then **+ Scratch** or **New** next to a project. From an existing draft, click **Choose** to move the prompt. Check the [machine and project](docs/screens/remote-project.png), type your prompt and click the arrow. After T3 accepts it, [Open in T3](docs/screens/remote-started.png) takes you to that thread for replies and approvals.

Seeing a machine in T3 Desktop means you can browse its cached shortcuts. To start work there, ask T3 on this PC to link the machine for new threads. Approve the link card with **Ask first** or broader access and refresh Environments. A read-only link allows browsing only. If the machine is [offline](docs/screens/remote-offline.png), the prompt stays in Perch.

If T3 rejects a plain HTTP address for a Tailscale IP, use the machine’s full MagicDNS name ending in `.ts.net` and the same T3 port in the link card. Check that the name resolves to the intended machine. A working HTTPS address is another option.

The [remote model picker](docs/screens/remote-model.png) uses the profiles, models and reasoning levels advertised by the destination. **Machine default** lets T3 select the model there. Perch remembers explicit choices separately for each machine. Remote launches use **Ask first**, even when the link allows more. T3 identifies these prompts to the agent as sent through its tools.

The project list filters existing threads. **+ New** opens that project's draft directly, including when you have text in Scratch. The keyboard shortcut opens Scratch or resumes an unfinished draft. To move a prompt, use **Project** inside the composer. If the destination already has a draft, Perch restores it and keeps the original under its previous project. Drafts and their settings stay in memory until you quit.

### Provider profiles

The [model picker](docs/screens/model.png) shows T3's profile names, colored initials, visible models and favorites. Opening the picker refreshes the local list while T3 is running. Select a linked machine or refresh its project page to reload its remote list. Type a profile name, initials or model name to search across accounts. Selecting a profile filters the list. Clicking a model sets the account for the thread. The [composer](docs/screens/selected.png) shows both before you send.

Perch remembers the profile, model and reasoning level of the last message T3 accepted through the bar, including follow-ups and queued messages. Steering, browsing and failed sends leave that preference unchanged. The next fresh Scratch or project draft uses it, even after a restart. Existing threads and unfinished drafts keep their own choices.

Perch matches the exact profile within the same T3 environment. If that combination is unavailable, a new draft uses its project or T3 defaults. If only the reasoning level is missing, the model stays selected. Worktree settings still come from the project. **T3 default** restores the environment’s model and reasoning for the current draft. Manage accounts, favorites and hidden models in T3.

### Attachments and dictation

You can attach up to 100 files to a message. T3 accepts pictures up to 10 MB each and other files up to 50 MB. A message can be files alone. Perch reads a file again when you send it, so the agent gets its current contents. Attachments wait with their draft and are sent only to T3 on this PC. T3 doesn't accept them for a linked machine.

Dictation uses the speech model, language, custom words and microphone order you chose in T3 under **Settings → Voice**. T3 must be running and a model must be installed. Perch adds the words at the cursor and never sends them for you. Opening another thread or closing the panel ends the recording and keeps the words in the draft you spoke them for. If T3 can't transcribe a recording, click **Try again**.

### Reasoning and permissions

Click the model name in [New thread](docs/screens/scratch.png). In the [model picker](docs/screens/reasoning.png), choose a level under **Reasoning** on the right and a permission mode along the bottom. Click **Done** to return to the draft. On narrow screens, hover over a profile badge to see the full name.

**Auto** uses the provider’s automatic approval policy. The other choices are **Ask first**, **Accept edits** and **Full access**. Hover over a choice for details. A permission change stays with the draft. New local drafts start in Auto, regardless of the T3 desktop default.

A check marks the selected level. **Default** marks the model's default when T3 reports one. Project and thread settings can override that default. Some providers call this control **Thinking Level**. If your Claude prompt contains the word *ultrathink*, remove it to change the level manually.

In an [existing thread](docs/screens/followup.png), click the model name to set the effort for your next message. While a turn runs, the [model settings](docs/screens/effort.png) apply to the next queued message. Steering keeps the running turn's effort. Existing thread permissions stay unchanged.

## Layout and alerts

Click the bot and then the gear. In [**Agent icon**](docs/screens/agents.png), choose Pip, Byte, Scout or Owl. Pip starts with a lilac [idle face](docs/screens/idle.png), uses green [chevrons while working](docs/screens/working.png) and shows an [amber exclamation mark](docs/screens/bar.png) when a request needs an answer. A new error also shows the attention face while its alert is visible. The icon dims when T3 is offline.

**Edge** opens a single panel flush with the top of the monitor. **Floating** leaves a small margin and shows a split view when the display is wide enough. Change the Scratch shortcut here if another program already uses it. The tray still works if the shortcut is off.

**Glass** changes what is behind the bar. **Blur** softens the windows underneath. **Liquid** bends and lights them like a piece of glass. It uses more memory and some graphics power, and it keeps Perch out of screenshots and screen shares because it has to capture the screen behind itself. That picture never leaves your PC and is not saved. If Liquid cannot run, Perch shows Blur. **Off** uses solid colors, and so does turning off **Transparency effects** in Windows Settings before launch.

Perch moves one bar between screens and follows the mouse, no click needed. An open panel stays where it is until you close it. To keep the bar on one screen, choose it under **Monitor**. If that monitor is disconnected, the bar follows the mouse until it returns. Full-screen apps suppress the compact window and alert sounds. The shortcut can still summon Scratch. The temporary alert shows the thread that completed, failed or needs a decision. Click the alert to open it. Turn the sound off or try the soft cue in Settings.

### Screens from the app

These examples use simulated projects, profiles, threads, music and devices. [Scratch](docs/screens/scratch.png), [Threads](docs/screens/activity.png), [Environments](docs/screens/environments.png), [Projects](docs/screens/projects.png), [Selected project](docs/screens/float-filtered.png), [Question](docs/screens/float-question.png), [Music](docs/screens/music.png), [Sound mixer](docs/screens/mixer.png) and [Settings](docs/screens/settings.png) show the other controls. The Windows region clips the area beside and under the Floating pill after rendering.

![Floating view with a proposed edit and the available permission choices](docs/screens/float-edit.png)

## How your work is handled

- Opening the bar, browsing its last in-memory list, changing audio or writing a draft leaves a closed T3 alone. Opening a thread or submitting work can launch T3. A fresh Perch session has no cached list until it connects.
- **Auto** can approve actions without prompting you. To review protected actions yourself, choose **Ask first** in the model picker before starting the thread. **Full access** requires an explicit selection and displays a warning in the composer.
- The app uses T3's own agent accounts and permissions. Real prompts run real work and can incur provider charges. If a send times out, check the thread in T3 before trying again.
- Review cards use T3's permitted choices. Session and project approvals may affect future actions. Perch displays warnings and checks that the same request and proposed edit are still live before sending a decision. If T3 supplies paths without a patch, the card says so. Secret, sign-in and unsupported requests stay in T3.
- Perch saves the layout, glass, monitor, shortcut, alert sound, agent icon and model preferences in `%LOCALAPPDATA%\Perch\settings.json`. Each preference contains only the environment, profile and model identifiers plus an available reasoning option. Unsent text, attachments and recordings are held in memory and lost on exit. T3 stores work you submit. A copy button writes the selected message, code block or diff to your Windows clipboard.
- An agent chooses the links in its replies. Perch opens only http and https addresses, never launches a linked file and refuses network paths. It has no button to run a code block.

## Compatibility and recovery

Perch targets the local Windows installation of T3 Code Nightly. It reads the local profile in `%USERPROFILE%\.t3` or `T3CODE_HOME` and looks for the desktop in `%LOCALAPPDATA%\Programs\t3code`. **Settings → Reconnect** refreshes the connection and model list without launching a closed desktop. If an update changes Nightly's protocol, use T3 for work until the adapter is updated. Windows sound and Spotify operate independently.

The sidebar shows threads and projects from the connected local profile. The environment picker also shows saved machines. Their cached projects and recent thread titles can be incomplete or out of date. Open the machine in T3 and refresh the picker to update them. Perch sends remote launches through the local T3 server, which manages the links and credentials. A failed remote launch never reroutes the prompt to this PC. If the result is uncertain, check T3 for the thread before clicking **Allow retry** and the arrow. Private filters, transient drag positions, unsent desktop drafts and each client's collapsed groups may differ. Perch shows recent text and activity. Open T3 for older history, attachments and special tools.

The mic switch in Sound controls the default Windows input. An app with its own mute or a different input can behave differently. Perch records only while the composer shows the level meter. The recording stays in memory, goes only to T3 on this PC and is discarded once it becomes text. Output selection targets the console and multimedia defaults and preserves the communications role. Some apps pin their own devices. If switching fails, use **Windows Sound**. The mixer lists Windows audio sessions on the chosen output, grouped by executable when possible. Spotify requires a desktop media session. A browser playing music is left alone. Songs, covers and positions come from Windows and are not saved. Spotify can turn off controls, such as skipping during an ad, and Perch grays them out. Playlists, search, the queue and liked songs stay in Spotify.

## Build and verify from source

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
