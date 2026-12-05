<p align="center">
  <img src="src-tauri/icons/icon.png" width="128" alt="Muelo icon">
</p>

<h1 align="center">Muelo</h1>

<p align="center"><strong>Muse Easy Login</strong> — a tiny desktop app for people who live in more than one Muse account.</p>

<p align="center">
  <a href="https://github.com/vidokun/muelo/releases"><img src="https://img.shields.io/github/v/release/vidokun/muelo" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/vidokun/muelo" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-blue" alt="Platforms: Windows, macOS, Linux">
</p>

---

Open Muelo, pick a profile, and that profile's Muse session opens right inside the app. Every profile is a completely separate browser identity: its own cookies, local storage and cache, strictly isolated from the others. No shared state, no accidental cross-login.

Switching accounts works like switching browser tabs — because that's exactly what it is. Each opened profile keeps its own live page in the background, so when you switch back, everything is exactly where you left it: scroll position, drafts, a response that was still streaming. Nothing reloads, nothing is lost.

## Features

- **Strict per-profile isolation** — on macOS each profile gets its own `WKWebsiteDataStore`; on Windows and Linux its own dedicated WebView data directory. Profiles never share cookies or storage.
- **Real tabs** — every profile is a tab in the top strip. One click switches; sessions stay alive in the background. The strip scrolls sideways when you have many profiles.
- **Locked to Muse, popups included** — a profile session can only navigate inside `muse.ai` (plus the sign-in providers its login flow needs). Links and popups that point elsewhere open in a closable **popup sub-tab** inside Muelo — same profile session, never dragging the main tab away — with an "Open in browser" escape hatch on its bar.
- **Voice, video and uploads work** — camera/microphone permission requests are answered the standard way (WebKit's prompt plus the macOS system prompt on Mac; granted at the webview layer on Windows/Linux, where no prompt UI exists), and files can be dragged & dropped straight onto Muse's upload areas.
- **Lightweight** — a single small native app (Tauri), no Electron, no bundled Chromium. It uses the webview your OS already ships.
- **Follows your system** — light and dark appearance, with a soft, friendly design language and a colour accent per profile.
- **Private by design** — no account, no telemetry, no sync. Profiles live only on your machine.

## Download & install

All installers are on the [Releases](https://github.com/vidokun/muelo/releases) page. Windows, macOS and Linux builds are published together for every version. Every file comes with a matching `.sha256` checksum (see [Verifying your download](#verifying-your-download)).

### Windows

1. Download **`Muelo_<version>_x64-setup.exe`** (recommended) or the `.msi` installer.
2. Run it and follow the setup wizard.
3. The build is not code-signed yet, so SmartScreen may warn on first run: choose **More info → Run anyway**.

Requires Windows 10 or 11. The WebView2 runtime it needs already ships with both.

### macOS (Apple Silicon)

1. Download **`Muelo-macos.zip`** (or the `.dmg`) and open it.
2. Move **Muelo.app** to your Applications folder and launch it.
3. The build is not notarized yet, so on first launch macOS may refuse to open it. Right-click the app → **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Muelo.app
```

Apple Silicon (M1 and later) only for now.

### Linux

The universal **AppImage** build works on Debian, Ubuntu, Arch, Fedora and most other distributions — no distro package required. The easiest install is the one-liner below. It needs no `sudo` and puts everything in your home directory:

```sh
curl -fsSL https://raw.githubusercontent.com/vidokun/muelo/main/install.sh | sh
```

The script downloads the latest AppImage, verifies its SHA-256 checksum, installs it to `~/.local/bin/muelo`, and adds an app-menu entry. If your system has no FUSE, the script extracts the AppImage automatically instead. To pin a specific version:

```sh
MUELO_VERSION=v0.1.2 sh -c "$(curl -fsSL https://raw.githubusercontent.com/vidokun/muelo/main/install.sh)"
```

Prefer a native package or a manual install? The release also carries:

- **`Muelo_<version>_amd64.deb`** — Debian / Ubuntu: `sudo apt install ./Muelo_<version>_amd64.deb`
- **`Muelo-<version>-1.x86_64.rpm`** — Fedora / RHEL family: `sudo dnf install ./Muelo-<version>-1.x86_64.rpm`
- **`Muelo_<version>_amd64.AppImage`** — any distro: `chmod +x Muelo_<version>_amd64.AppImage` and run it. On Arch, this (or the install script) is the recommended route.

Only x86_64 Linux builds are published for now; the install script will tell you clearly if your machine is ARM64.

### Verifying your download

Each installer has a `<filename>.sha256` file next to it in the release. Check it before running:

```sh
# Linux / macOS
sha256sum -c Muelo_0.1.2_amd64.AppImage.sha256

# Windows (PowerShell)
(Get-FileHash .\Muelo_0.1.2_x64-setup.exe).Hash   # compare with the .sha256 file
```

## How it works

Muelo is a thin Tauri shell. The profile grid and tab strip are plain HTML/CSS/JS; the Rust side owns one child webview per opened profile, each created with that profile's isolated data store and pointed at `muse.ai`.

- **Isolation** — macOS: one `WKWebsiteDataStore` per profile UUID. Windows/Linux: one WebView data directory per profile under the app data folder. Deleting a profile deletes its store with it.
- **Tabs, not windows** — inactive profile webviews are parked off-screen rather than closed, which is what makes switching lossless: no reloads, no lost drafts.
- **Navigation lock + popup sub-tabs** — main-frame navigations are checked against an allowlist (`muse.ai` and the sign-in providers: Google, Apple, Microsoft, Meta, GitHub); anything else is blocked in the main tab. Popups and off-allowlist links open in a per-profile popup sub-tab that shares the profile's data store, sits under a slim bar showing its URL, and closes with one click — the main session stays exactly where it was.
- **Media permissions** — profile and popup webviews answer camera/microphone/display-capture requests deliberately instead of relying on each platform webview's inconsistent defaults; the macOS bundle declares the camera/microphone usage descriptions (and entitlements) those system prompts require.
- **Profiles on disk** — a small `profiles.json` (names and accents only — never credentials) in the app data directory. All session data belongs to the webview stores above.

## Build from source

Requirements: [Rust](https://rustup.rs), Node.js 20+, and the platform prerequisites for [Tauri 2](https://tauri.app/start/prerequisites/).

On Debian/Ubuntu, the Tauri prerequisites are:

```sh
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev patchelf
```

Then:

```sh
npm install
npm run tauri dev     # development
npm run tauri build   # production installers in src-tauri/target/release/bundle/
```

## Releasing

Releases are fully automated with GitHub Actions (`.github/workflows/release.yml`): pushing a version tag builds all three platforms in parallel and publishes a single GitHub Release with every installer and its checksum.

```sh
git tag v0.1.3
git push origin v0.1.3
```

Running the workflow manually from the Actions tab builds the same installers as downloadable artifacts without creating a release — handy for testing.

## Platform status

| Platform | Status |
| --- | --- |
| macOS (Apple Silicon) | Built and used daily |
| Windows 10/11 (x64) | Packaged builds (NSIS + MSI) on every release |
| Linux (x86_64) | Packaged builds (AppImage + deb + rpm) on every release |
| macOS (Intel) / Linux (ARM64) | Not published yet |

## License

[MIT](LICENSE)

---

<p align="center">by <a href="https://vidokun.com">vidokun.com</a></p>
