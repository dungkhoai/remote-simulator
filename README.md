<div align="center">

<img src="docs/logo.png" width="112" alt="Remote Simulator logo">

# Remote Simulator

**Test the apps running in your simulators from the phone in your hand.**

Control the iOS Simulator and the Android Emulator on your computer from an iPhone or an Android phone,<br>and mark bugs right where you see them.

[![Release](https://img.shields.io/github/v/release/dungkhoai/remote-simulator?label=release&color=0b5cd6)](https://github.com/dungkhoai/remote-simulator/releases/latest)
[![License](https://img.shields.io/github/license/dungkhoai/remote-simulator?color=0b5cd6)](LICENSE)
![Server](https://img.shields.io/badge/server-macOS%20%7C%20Linux-444)
![App](https://img.shields.io/badge/app-iOS%20%7C%20Android-444)
![Rust](https://img.shields.io/badge/built%20with-Rust-b7410e)

**English** · [Tiếng Việt](README.vi.md)

[Quick start](#quick-start) · [Features](#features) · [AI agents](#let-an-ai-agent-fix-the-bugs) · [How it works](#how-it-works) · [Contributing](#contributing)

<img src="docs/hero.webp" width="860" alt="Three phone screens: the list of simulators, marking a faulty area, and the bug history">

</div>

## Quick start

**1. Install the server** on the computer that runs your simulators:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
```

**2. Install the app** on your phone:

- **Android 8 or later:** download [remote-simulator.apk](https://github.com/dungkhoai/remote-simulator/releases/latest/download/remote-simulator.apk) and open it.
- **iPhone, iOS 17 or later:** [build it with Xcode](#build-from-source).

**3. Start the server and scan the QR code** with the app, or with your phone’s camera:

```sh
remote-simulator
```

That’s it. Pick a simulator and start tapping.

### What you need

| Your computer | iOS Simulator | Android Emulator | Requires |
| --- | :---: | :---: | --- |
| **Mac**, Apple silicon | ✅ | ✅ | Xcode; Android Studio for Android |
| **Linux**, x86_64 | — | ✅ | Android Studio or the Android SDK |
| **Windows** | — | Planned | |

Apple only provides the iOS Simulator for macOS. Linux support is new, so please [report anything that breaks](https://github.com/dungkhoai/remote-simulator/issues).

## Features

- 📱 **Feels like the real thing.** Live video, full screen. Tap, swipe, pinch, rotate, lock and type on the simulator.
- 🐞 **Mark bugs on the screen.** Draw around the problem and add a note. The report keeps the cropped image, the coordinates, the last 2 minutes of log and any crash files.
- 🗂️ **Bug history.** Search, edit and delete past reports, and track them as Open, In Progress or Fixed.
- 🤖 **Made for AI agents.** An MCP server lets Claude Code, Codex, Cursor and others read your reports and fix them.
- 📏 **Measure.** Ruler, color picker, 8 pt grid, frame rate, CPU and RAM.
- 🎥 **Capture.** Screenshots, video recordings and a live, filterable log.
- 🌍 **Works away from home.** Direct and encrypted on the same Wi‑Fi, and when you turn on remote access, through a free Cloudflare Tunnel anywhere else. No account, no open ports.

The apps and the server are in English and Vietnamese.

<table>
  <tr>
    <td><img src="docs/screenshots/tools.jpg" width="200" alt="Tools panel over an iOS simulator"></td>
    <td><img src="docs/screenshots/ruler.jpg" width="200" alt="Ruler showing a size in points"></td>
    <td><img src="docs/screenshots/android.jpg" width="200" alt="Tools panel over an Android emulator, with a Back button"></td>
    <td><img src="docs/screenshots/android-app-logs.jpg" width="200" alt="Live log in the Android app"></td>
  </tr>
  <tr>
    <td align="center">Tools</td>
    <td align="center">Ruler</td>
    <td align="center">Android emulator</td>
    <td align="center">Live log</td>
  </tr>
</table>

## Let an AI agent fix the bugs

Mark a bug on your phone, then tell your agent: *“fix the latest bug I marked”*.

```sh
remote-simulator mcp --install
```

This adds the tools to Claude Code for all your projects, and prints the setup for Codex, Cursor and other agents. It works even when the server is off.

| Tool | What it does |
| --- | --- |
| `list_bugs` | Lists the reports, filtered by app, platform or status |
| `get_bug` | Returns one report with an image of each area, the full screenshot and the end of the log |
| `set_bug_status` | Marks a bug as open, in progress or fixed, and changes nothing else |

<details>
<summary>Connect over HTTP instead</summary>

While the server is running, MCP is also available at `/mcp`. The server prints this command when it starts:

```sh
claude mcp add --transport http simulator-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/remote-simulator/token)"
```

This token gives full control of the simulators, so only give it to an agent you trust.

</details>

## Run in the background

Close Terminal and keep the server running. It restarts by itself after a crash.

| Command | What it does |
| --- | --- |
| `remote-simulator start` | Runs in the background until you log out |
| `remote-simulator start --login` | Also starts every time you log in |
| `remote-simulator status` | Shows whether it is running, and its addresses |
| `remote-simulator qr` | Shows the QR code again |
| `remote-simulator stop` | Stops it, and no longer starts it at login |
| `remote-simulator remote on` | Allows connections from outside your network. `remote off` closes it |
| `remote-simulator update` | Installs the latest version and restarts the background server |

On a Mac you can also open **Remote Simulator** from the app list. While the server runs in the background, a menu bar icon shows its status and the QR code, and lets you turn remote access on or off, update, restart and stop.

On a Linux computer you only reach over SSH, run `loginctl enable-linger` once so the server keeps running after you log out.

<details>
<summary><b>Server options</b></summary>

These work with both `remote-simulator` and `remote-simulator start`. To change them later, run `start` again.

| Option | What it does |
| --- | --- |
| `--tunnel` | Starts with remote access on. By default only the local network works |
| `--no-tunnel` | Never allows turning on remote access |
| `--no-menubar` | Hides the menu bar icon on a Mac |
| `--public-origin https://sim.example.com` | Uses your own tunnel with a fixed address, pointing to `http://127.0.0.1:7444` |
| `--mailbox https://ntfy.example.com` | Uses your own ntfy server for the [mailbox](#how-it-works). Leave it empty (`--mailbox ""`) to turn the mailbox off |
| `--max-bitrate 8` | Limits the video to this many Mbps |
| `--device <udid>` | Boots a simulator at startup. For Android use `avd-<AVD name>` |
| `--reports-dir <folder>` | Saves bug reports in another folder |
| `--reset-token` | Changes the token, so every phone has to pair again |

</details>

<details>
<summary><b>Tips and known limits</b></summary>

**Typing**

- Turn on “Simulator Keyboard” once per simulator, then type on the simulator as on a real phone.
- Or type with your phone’s keyboard and send the text over. This also handles accented text and emoji.

**iOS**

- `print()` does not reach the system log, so it does not show up in the log tool. Use `Logger` or `NSLog`.
- Right after you switch apps, the log, CPU and bug report may refer to the previous app for a few seconds.
- While Device Hub in Xcode 27 is open, buttons or touch may not respond, and only unaccented text can be sent. The app warns you. Tapping “Fix” solves it, but closes the apps open in the simulator.
- iPhone Duo is not listed.

**Android**

- Emulators run without a window on the computer, and keep running when the server stops.
- Only emulators are listed, not phones connected by cable.
- Before Android 14, a video recording stops after 3 minutes.

**Measurements**

- Frame rate is estimated from the video stream, and drops to about 0 when nothing moves.
- CPU and RAM are for comparison only, not in place of measurements on a real phone.

</details>

## How it works

```mermaid
flowchart LR
  P["📱 Phone app"] -- "Same Wi‑Fi: TLS, pinned certificate" --> S["🖥️ Server (Rust)"]
  P -. "Elsewhere: Cloudflare Tunnel" .-> S
  S -- "Baguette, simctl" --> I["iOS Simulator"]
  S -- "scrcpy, adb" --> A["Android Emulator"]
  S --> R["Bug reports"]
  G["🤖 AI agent"] -- MCP --> R
```

The server runs on your computer, so the computer must be on and online. The app always prefers the direct Wi‑Fi connection.

The free Cloudflare address changes every time the server restarts. The server leaves the new address, signed, in a mailbox on ntfy.sh whose name is derived from the token, and the app reads it by itself. You do not need to scan the code again.

Bug reports are plain files in `~/remote-simulator/bug-reports`: a `report.md` with the images and the log next to it.

### Security

- **The QR code gives full control of the simulators, so do not share it.** Use `--reset-token` if it leaks.
- The code is a link to a page in this repository that opens the app. The secret part comes after `#`, which browsers never send over the network.
- On the same Wi‑Fi, traffic is encrypted and the app only accepts the certificate from the QR code.
- Cloudflare can decrypt the traffic that passes through its tunnel. It is off until you turn on remote access.

## Build from source

**Server:** install Rust, then run `./start.sh`. It takes the same commands and options, and saves bug reports to `bug-reports/` in this folder.

**iPhone app:** install [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`), then:

```sh
git clone https://github.com/dungkhoai/remote-simulator.git
cd remote-simulator/app/ios && xcodegen generate && open RemoteSimulator.xcodeproj
```

In Xcode, choose your Team under Signing & Capabilities, change the Bundle Identifier if it is already taken, select your iPhone and press Run.

**Android app:** open `app/android` in Android Studio and press Run.

<details>
<summary><b>Project structure</b></summary>

| Path | What is inside |
| --- | --- |
| `server/` | The server, in Rust: `main.rs` options and routes, `setup.rs` token, certificate, tunnel and QR code, `service.rs` background mode, `live.rs` video, touch and log streams, `api.rs` tools and bug reports, `android.rs` everything specific to Android, `mcp.rs` the MCP server |
| `app/ios/` | The iPhone app, in SwiftUI. Its project is generated from `project.yml` |
| `app/android/` | The Android app, in Kotlin and Jetpack Compose |
| `docs/pair/` | The page that opens the app after you scan the QR code |

Baguette 0.6.2 and scrcpy-server 5.2 are downloaded on first use and checked against pinned hashes. Their versions are pinned because they rely on private interfaces that change between releases.

</details>

## Contributing

Bug reports, ideas and pull requests are welcome.

- **Found a problem?** [Open an issue](https://github.com/dungkhoai/remote-simulator/issues) with your phone, your computer and the simulator version.
- **Changing the code?** Run the tests first: `cargo test` in `server/`, and `./gradlew :app:testDebugUnitTest` in `app/android/`.
- **Good places to help:** the Windows server, trying the Linux server on different distributions, and new translations.

## License

[MIT](LICENSE). Built on [Baguette](https://github.com/tddworks/baguette) and [scrcpy](https://github.com/Genymobile/scrcpy), both Apache-2.0, which are downloaded separately and are not part of this source code.
