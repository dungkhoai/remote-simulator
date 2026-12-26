# Remote Simulator

**English** | [Tiếng Việt](README.vi.md)

Control and test apps in the iOS Simulator on your Mac from your iPhone. The iPhone app shows the simulator full screen, with the tools behind one draggable floating button.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/devices.jpg" width="200" alt="List of simulators on the Mac"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/tools.jpg" width="200" alt="Tools panel over the simulator"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/mark-bug.jpg" width="200" alt="Marking a faulty area with a note"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/ruler.jpg" width="200" alt="Ruler showing a size in points"></td>
  </tr>
  <tr>
    <td align="center">Simulators on your Mac</td>
    <td align="center">Tools</td>
    <td align="center">Mark a bug</td>
    <td align="center">Ruler</td>
  </tr>
</table>

The app and the server messages are currently in Vietnamese. This page gives the Vietnamese label wherever you need to tap one.

## Install the server on your Mac

You need Apple silicon and Xcode. One command installs the rest:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/install.sh | sh
```

Then start the server, which prints a QR code:

```sh
ios-remote-simulator
```

The first run downloads Baguette (46 MB, checked against a pinned hash). If you have the source code, `./start.sh` works too. To update, run the install command again.

## Install the app on your iPhone

You need [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).

```sh
git clone https://github.com/dungkhoai/ios-remote-simulator.git
cd ios-remote-simulator/app && xcodegen generate && open RemoteSimulator.xcodeproj
```

In Xcode, choose your Team under Signing & Capabilities, change the Bundle Identifier if it is already taken, select your iPhone and press Run. Open the app and scan the QR code. The computer button in the top corner adds more Macs and switches between them.

## Connection

| | Route | When |
| --- | --- | --- |
| Same Wi-Fi | Straight from the iPhone to the Mac, encrypted, with the certificate pinned by the QR code | Always preferred |
| Another network | Through Cloudflare Tunnel, with no account and no open ports | When the Mac cannot be reached over Wi-Fi |

The server runs on your Mac, so the Mac must be on and online.

The free Cloudflare address changes every time the server restarts. The server leaves the new address, signed, in a mailbox on ntfy.sh whose name is derived from the token. The app reads it by itself, so you do not need to scan the code again.

Cloudflare can decrypt the traffic that passes through it. To use Wi-Fi only, run with `--no-tunnel`.

## Tools

| Group | What it does |
| --- | --- |
| Control | Tap, swipe, two-finger pinch, home, app switcher, lock, rotate, keyboard, open an app or a link |
| Measure | Ruler in points, color picker, 8 pt grid, frames per second, CPU and RAM of the app in front |
| Capture | Screenshot, video recording, live log, region bug marking, bug report |

**Keyboard** ("Bàn phím") has two ways to type:

- Turn on "Bàn phím của máy ảo" (the simulator's keyboard), then tap a text field and type on the simulator as on a real phone. You only need to turn it on once per simulator.
- Type with the iPhone keyboard and send the text over. This also handles accented text and emoji.

**Mark a bug** ("Khoanh bug"): the screen freezes, then you drag around the faulty area and write a note for it. Tap an area to edit or delete it. You can mark several areas, and each gets its own cropped image and coordinates in the report.

Both kinds of bug report are saved to `~/ios-remote-simulator/bug-reports` (or `bug-reports/` next to the source code when you run `./start.sh`). A report holds `report.md`, the marked-up image, the last 2 minutes of log, and any crash files from the last 15 minutes.

## Let an agent read the bugs (MCP)

There are two read-only tools: `list_bugs` (the list, which can be filtered by app) and `get_bug` (the report, an image of each area, the full screenshot and the end of the log).

On the same Mac, without the server running:

```sh
claude mcp add --scope user ios-bugs -- ios-remote-simulator mcp
```

While the server is running, MCP is also available over HTTP at `/mcp` with the same token, for example:

```sh
claude mcp add --transport http ios-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/ios-remote-simulator/token)"
```

This token gives full control of the simulators, so only give it to an agent you trust.

## Server options

- `--no-tunnel`: Wi-Fi only.
- `--public-origin https://sim.example.com`: use your own tunnel with a fixed address, pointing to `http://127.0.0.1:7444`.
- `--mailbox https://ntfy.example.com`: use your own ntfy server for the mailbox. Leave it empty (`--mailbox ""`) to turn the mailbox off.
- `--max-bitrate 8`: limit the video to this many Mbps.
- `--device <udid>`: boot a simulator at startup. You can also boot one from the list in the app.
- `--reset-token`: change the token. Every phone then has to pair again.

## Good to know

- The QR code gives full control of the simulators, so do not share it. The token and key are kept in `~/.config/ios-remote-simulator`.
- `print()` does not reach the system log, so it does not show up in the log tool. Use `Logger` or `NSLog`.
- Right after you switch apps, the log, CPU and bug report may still refer to the previous app for a few seconds, because iOS reports the change late.
- Frames per second is estimated from the video stream and drops to about 0 when nothing moves.
- iPhone Duo is not listed.
- CPU and RAM are measured on the Mac. Use them for comparison only, not in place of measurements on a real iPhone.
- While Device Hub in Xcode 27 is open, the home and lock buttons may not respond, sometimes touch does not either, and only unaccented text can be sent. The app warns you. Tapping "Sửa" (Fix) solves it, but closes the apps open in the simulator.

## Structure

- `server/ios_remote_simulator/host.py`: authenticated entry point (TLS on the LAN, Cloudflare tunnel for remote access), log, bug reports, CPU and RAM.
- `server/ios_remote_simulator/mcp_server.py`: MCP server for agents to read bugs.
- Baguette 0.6.2: captures H.264 video and sends touches. The version is pinned because it uses private Apple APIs, so test again after updating Xcode.
- `app/`: the SwiftUI app. Its project is generated from `project.yml`.

## License

[MIT](LICENSE). Baguette (Apache-2.0) is downloaded separately on the first run and is not part of this source code.
