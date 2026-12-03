<p align="center">
  <img src="src-tauri/icons/icon.png" width="128" alt="Muelo icon">
</p>

<h1 align="center">Muelo</h1>

<p align="center"><strong>Muse Easy Login</strong> — a tiny desktop app for people who live in more than one Muse account.</p>

---

Open Muelo, pick a profile, and that profile's Muse session opens right inside the app. Every profile is a completely separate browser identity: its own cookies, local storage and cache, strictly isolated from the others. No shared state, no accidental cross-login.

Switching accounts works like switching browser tabs — because that's exactly what it is. Each opened profile keeps its own live page in the background, so when you switch back, everything is exactly where you left it: scroll position, drafts, a response that was still streaming. Nothing reloads, nothing is lost.

## Features

- **Strict per-profile isolation** — on macOS each profile gets its own `WKWebsiteDataStore`; on Windows/Linux its own WebView2 data directory. Profiles never share cookies or storage.
- **Real tabs** — every profile is a tab in the top strip. One click switches; sessions stay alive in the background. The strip scrolls sideways when you have many profiles.
- **Lightweight** — a single ~4 MB native app (Tauri), no Electron, no bundled Chromium.
- **Follows your system** — light and dark appearance, with a soft, friendly design language and a colour accent per profile.
- **Private by design** — no account, no telemetry, no sync. Profiles live only on your machine.

## Download

Grab the latest build from [Releases](https://github.com/vidokun/muelo/releases) — Windows, Linux and macOS builds are published together by GitHub Actions on every version tag.

**Windows** — download the `-setup.exe` (NSIS) or `.msi` installer. WebView2 ships with Windows 10/11.

**Linux** — one universal AppImage works on Debian, Ubuntu, Arch, Fedora and most other distributions. Install it (no sudo, everything lands in your home directory) with:

```sh
curl -fsSL https://raw.githubusercontent.com/vidokun/muelo/main/install.sh | sh
```

Prefer a native package? The release also carries a `.deb` and an `.rpm`, plus the raw `.AppImage` for manual installs. Only x86_64 Linux builds are published for now.

The macOS build is not notarized yet, so on first launch macOS may refuse to open it. Right-click the app → **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Muelo.app
```

## Build from source

Requirements: [Rust](https://rustup.rs), Node.js 20+, and the platform prerequisites for [Tauri 2](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri build
```

For development:

```sh
npm run tauri dev
```

## Platform status

- **macOS (Apple Silicon)** — built and used daily.
- **Windows** — packaged builds (NSIS + MSI) on every release; per-profile WebView2 data directories.
- **Linux** — packaged builds (AppImage + deb + rpm) on every release; per-profile data directories. The AppImage is the universal option — see the install script above.

## How it works

Muelo is a thin Tauri shell. The profile grid and tab strip are plain HTML/CSS/JS; the Rust side owns one child webview per opened profile, each created with that profile's isolated data store and pointed at `muse.ai`. Popups are never allowed to escape into a foreign store — they are redirected into the same profile's webview. Inactive tabs are parked off-screen rather than closed, which is what makes switching lossless.

## License

[MIT](LICENSE)
