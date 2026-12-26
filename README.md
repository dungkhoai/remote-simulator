# Remote Simulator

**English** | [Tiếng Việt](README.vi.md)

Hold your phone and use the apps running in simulators on your computer. The phone app shows the simulator full screen, sends your touches to it, and has tools to measure, record and report bugs.

| Your computer | iOS Simulator | Android Emulator |
| --- | --- | --- |
| Mac with Apple silicon | Yes | Yes |
| Linux, x86_64 | No, Apple only provides it for macOS | Yes |
| Windows | No | Not yet |

The phone can be an iPhone or an Android phone.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/devices.jpg" width="240" alt="List of iOS simulators and Android emulators on the Mac"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/tools.jpg" width="240" alt="Tools panel over an iOS simulator"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/mark-bug.jpg" width="240" alt="Marking a faulty area with a note"></td>
  </tr>
  <tr>
    <td align="center">Simulators and emulators on your Mac</td>
    <td align="center">Tools</td>
    <td align="center">Mark a bug</td>
  </tr>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/ruler.jpg" width="240" alt="Ruler showing a size in points"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android.jpg" width="240" alt="Tools panel over an Android emulator, with a Back button"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-mark-bug.jpg" width="240" alt="Marking a faulty area on an Android emulator, sized in dp"></td>
  </tr>
  <tr>
    <td align="center">Ruler</td>
    <td align="center">Android emulator</td>
    <td align="center">Mark a bug on Android</td>
  </tr>
</table>

The app and the server are in English and Vietnamese, following the language of each device.

## Install the server on your computer

On a Mac you need Apple silicon and Xcode. On Linux you need the Android SDK, which comes with Android Studio. One command installs the rest:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
```

Then start the server, which prints a QR code:

```sh
remote-simulator
```

Scan it with the phone app, or with the phone’s camera or any other QR app, which then opens the phone app.

To close Terminal and keep the server running, run it in the background instead:

| Command | What it does |
| --- | --- |
| `remote-simulator start` | Runs in the background until you log out, and restarts after a crash. Takes the same options as below; run it again to change them |
| `remote-simulator start --login` | Also starts every time you log in |
| `remote-simulator status` | Shows whether it is running, and its addresses |
| `remote-simulator qr` | Shows the QR code again |
| `remote-simulator stop` | Stops it, and no longer starts it at login |

Background mode uses launchd on a Mac and systemd on Linux. On a Linux computer you only reach over SSH, also run `loginctl enable-linger` once, so the server keeps running after you log out.

On a Mac, the first run downloads Baguette (46 MB, checked against a pinned hash). To update, run the install command again. To run from source instead, install Rust (`brew install rust`) and use `./start.sh`.

## Install the app on your Android phone

You need Android 8 or later. On the phone, download [remote-simulator.apk](https://github.com/dungkhoai/remote-simulator/releases/latest/download/remote-simulator.apk), open it, and allow installs from your browser when Android asks. Open the app and scan the QR code. To update, install the newer APK over the old one.

To build it yourself, open `app/android` in Android Studio and press Run.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-devices.jpg" width="240" alt="Device list in the Android app"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-tools.jpg" width="240" alt="Tools panel in the Android app"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-logs.jpg" width="240" alt="Live log in the Android app"></td>
  </tr>
</table>

## Install the app on your iPhone

You need [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).

```sh
git clone https://github.com/dungkhoai/remote-simulator.git
cd remote-simulator/app/ios && xcodegen generate && open RemoteSimulator.xcodeproj
```

In Xcode, choose your Team under Signing & Capabilities, change the Bundle Identifier if it is already taken, select your iPhone and press Run. Open the app and scan the QR code. The computer button in the top left corner adds more computers and switches between them.

## Android emulators

If the computer has the Android SDK (installed by Android Studio), its emulators appear in the list, and every tool below works on them too. The differences:

- There is a Back button, and sizes are in dp instead of pt.
- Emulators run without a window on the computer, and keep running when the server stops, like iOS simulators.
- Only emulators are listed, not Android phones connected by cable.
- Installed apps are listed by package name.
- Before Android 14, a video recording stops after 3 minutes.

The first connection downloads scrcpy-server (0.7 MB, checked against a pinned hash).

## Connection

| | Route | When |
| --- | --- | --- |
| Same Wi-Fi | Straight from the phone to the computer, encrypted, with the certificate pinned by the QR code | Always preferred |
| Another network | Through Cloudflare Tunnel, with no account and no open ports | When the computer cannot be reached over Wi-Fi |

The server runs on your computer, so the computer must be on and online.

The free Cloudflare address changes every time the server restarts. The server leaves the new address, signed, in a mailbox on ntfy.sh whose name is derived from the token. The app reads it by itself, so you do not need to scan the code again.

Cloudflare can decrypt the traffic that passes through it. To use Wi-Fi only, run with `--no-tunnel`.

## Tools

| Group | What it does |
| --- | --- |
| Control | Tap, swipe, two-finger pinch, home, app switcher, lock, rotate, keyboard, open an app or a link |
| Measure | Ruler in points, color picker, 8 pt grid, frames per second, CPU and RAM of the app in front |
| Capture | Screenshot, video recording, live log, region bug marking, bug report, bug history |

**Keyboard** has two ways to type:

- Turn on "Simulator Keyboard", then tap a text field and type on the simulator as on a real phone. You only need to turn it on once per simulator.
- Type with the phone keyboard and send the text over. This also handles accented text and emoji.

**Mark Bug**: the screen freezes, then you drag around the faulty area and write a note for it. Tap an area to edit or delete it. You can mark several areas, and each gets its own cropped image and coordinates in the report.

Both kinds of bug report are saved to `~/remote-simulator/bug-reports` (or `bug-reports/` next to the source code when you run `./start.sh`). A report holds `report.md`, the marked-up image, the last 2 minutes of log, and any crash files from the last 15 minutes.

**Bug History** lists the reports saved on the computer. Search or filter them, open one to see its images and log, share it, and set its status: Open, In Progress or Fixed. The status is a line in `report.md`.

## Let an agent read the bugs (MCP)

There are three tools:

- `list_bugs`: the list, which can be filtered by app, platform or status.
- `get_bug`: the report, an image of each area, the full screenshot and the end of the log.
- `set_bug_status`: marks a bug as open, in progress or fixed. It changes nothing else.

On the same computer, whether or not the server is running:

```sh
remote-simulator mcp --install
```

This adds the tools to Claude Code for all your projects, and prints the setup for Codex, Cursor and other agents. From source, use `./start.sh mcp --install`. The server tells the agent how to use the tools, so you can simply ask it to "fix the latest bug I marked".

While the server is running, MCP is also available over HTTP at `/mcp` with the same token. The server prints this command under the QR code when it starts:

```sh
claude mcp add --transport http simulator-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/remote-simulator/token)"
```

This token gives full control of the simulators, so only give it to an agent you trust.

## Server options

- `--no-tunnel`: Wi-Fi only.
- `--public-origin https://sim.example.com`: use your own tunnel with a fixed address, pointing to `http://127.0.0.1:7444`.
- `--mailbox https://ntfy.example.com`: use your own ntfy server for the mailbox. Leave it empty (`--mailbox ""`) to turn the mailbox off.
- `--max-bitrate 8`: limit the video to this many Mbps.
- `--device <udid>`: boot a simulator at startup. For Android use `avd-<AVD name>`. You can also boot one from the list in the app.
- `--reset-token`: change the token. Every phone then has to pair again.

## Good to know

- The QR code gives full control of the simulators, so do not share it. It is a link to a page in this repository that opens the app. The secret part comes after `#`, which phones do not send over the network. The token and key are kept in `~/.config/remote-simulator`.
- `print()` does not reach the system log, so it does not show up in the log tool. Use `Logger` or `NSLog`.
- Right after you switch apps, the log, CPU and bug report may still refer to the previous app for a few seconds, because iOS reports the change late.
- Frames per second is estimated from the video stream and drops to about 0 when nothing moves.
- iPhone Duo is not listed.
- CPU and RAM of iOS apps are measured on the Mac. Use them for comparison only, not in place of measurements on a real phone.
- While Device Hub in Xcode 27 is open, the home and lock buttons may not respond, sometimes touch does not either, and only unaccented text can be sent. The app warns you. Tapping "Fix" solves it, but closes the apps open in the simulator.

## Structure

- `server/`: the server, in Rust. `main.rs` holds the options and routes, `setup.rs` the token, certificate, tunnel and QR code, `service.rs` background mode, `live.rs` the video, touch and log streams, `api.rs` the tools and bug reports, `android.rs` everything specific to Android, `mcp.rs` the MCP server.
- Baguette 0.6.2: captures H.264 video and sends touches. The version is pinned because it uses private Apple APIs, so test again after updating Xcode.
- scrcpy-server 5.2: the same for Android. Its protocol changes between versions, so the version is pinned.
- `docs/pair/`: the page that opens the app after you scan the QR code, published with GitHub Pages.
- `app/ios/`: the iPhone app, in SwiftUI. Its project is generated from `project.yml`.
- `app/android/`: the Android app, in Kotlin and Jetpack Compose.

## License

[MIT](LICENSE). Baguette and scrcpy-server (both Apache-2.0) are downloaded separately and are not part of this source code.
