# Easy Login Muse — Build Report

A Tauri 2 rewrite of the Swift `muse-easy-login` app: a profile picker plus a dedicated Muse browser whose profiles never share cookies, local storage, IndexedDB or cache.

- **App:** Easy Login Muse
- **Identifier:** `id.dokun.easyloginmuse`
- **Stack:** Tauri 2.13.0 (Rust), vanilla HTML/CSS/JS, `@tauri-apps/api` only
- **Built on:** macOS arm64, cargo 1.100.0, node 24.22.2
- **Date:** 2026-12-03

## 1. Files created

| Path | Purpose |
| --- | --- |
| `package.json`, `package-lock.json` | npm scripts and `@tauri-apps/api` dependency |
| `src/index.html` | Home (profile grid) and browser toolbar markup |
| `src/styles.css` | AruKecil design tokens, light/dark themes, modals, cards |
| `src/main.js` | Profile rendering, modals, toolbar actions, Tauri invokes |
| `src-tauri/Cargo.toml` | `tauri = { version = "2", features = ["unstable"] }`, tauri-build 2, serde/serde_json |
| `src-tauri/build.rs` | Standard `tauri_build::build()` |
| `src-tauri/tauri.conf.json` | Product name, identifier, 1100×750 main window, `frontendDist: ../src` |
| `src-tauri/capabilities/default.json` | `core:default` for the `main` window/webview |
| `src-tauri/src/main.rs` | Binary entry point |
| `src-tauri/src/lib.rs` | All commands, profile persistence, child webview + isolation + resize logic |
| `src-tauri/icons/*` | Scaffold-generated app icons |
| `README.md` | Short run/build guide |
| `docs/REPORT.md` | This report |

`src-tauri/target/`, `src-tauri/gen/schemas/` and `node_modules/` are generated and ignored by git.

## 2. Build result

Command:

```bash
export PATH="$HOME/.cargo/bin:$HOME/.nvm/versions/node/v24.22.2/bin:$PATH"
npm run tauri build
```

Exit code `0`. Bundle produced at
`src-tauri/target/release/bundle/macos/Easy Login Muse.app` (4.03 MiB, arm64 Mach-O).
The ad-hoc signature is the normal Tauri dev build signature; the app is not notarized.

Build log tail:

```
   Compiling easy-login-muse v0.1.0 (/Users/dokun/Documents/VIBECODING/muse-easy-login-tauri/src-tauri)
    Finished `release` profile [optimized] target(s) in 36.54s
       Built application at: /Users/dokun/Documents/VIBECODING/muse-easy-login-tauri/src-tauri/target/release/easy-login-muse
    Bundling Easy Login Muse.app (/Users/dokun/Documents/VIBECODING/muse-easy-login-tauri/src-tauri/target/release/bundle/macos/Easy Login Muse.app)
    Finished 1 bundle at:
        /Users/dokun/Documents/VIBECODING/muse-easy-login-tauri/src-tauri/target/release/bundle/macos/Easy Login Muse.app (4.03 MiB)
```

`cargo test` passes 3 unit tests covering UUID generation/parsing and UTC timestamp formatting. The GUI app was not launched, per the task instructions.

## 3. How profile isolation works

The core rule: **one profile webview at a time, and it is created with that profile's native data store from the very first request.**

### macOS

```rust
#[cfg(target_os = "macos")]
builder = builder.data_store_identifier(uuid_bytes(&profile.id)?);
```

`uuid_bytes` converts the profile's UUID string into the 16 raw bytes expected by WebKit. Wry maps this to `WKWebsiteDataStore(forIdentifier:)`, so cookies, localStorage, IndexedDB and cache live in a per-UUID WebKit store. This requires macOS 14+ (the API is unavailable earlier).

### Windows / Linux

```rust
#[cfg(any(target_os = "windows", target_os = "linux"))]
{
    let data_dir = profile_dir(&app, &profile.id)?; // <app data>/profiles/<uuid>
    fs::create_dir_all(&data_dir)?;
    builder = builder.data_directory(data_dir);
}
```

Each profile gets its own WebView2 user-data folder, which keeps the entire browser profile (cookies, storage, cache, GPU shader cache) separate. Only one profile webview is alive at once, so a WebView2 folder is never opened twice concurrently.

### Lifecycle

1. `open_profile(id)` closes any current child webview first, so its native store is released.
2. It reads the window's logical inner size and adds a `WebviewBuilder` child labelled `profile-webview` at `(0, 52)` with the remaining height.
3. `on_new_window` denies native popups and navigates the same isolated webview instead, so a popup can never inherit a different store.
4. `lastUsedAt` is updated and `profiles.json` is rewritten.
5. `WindowEvent::Resized` recomputes the child position/size in Rust; Tauri's `auto_resize` is deliberately not used because it scales the 52 px offset proportionally.
6. `close_profile` removes the child and shows the grid again.

`browser_nav(action)` evaluates `history.back()`, `history.forward()` or `location.reload()` inside the child webview.

## 4. Profiles and UI

- `profiles.json` lives in the Tauri app data dir (`~/Library/Application Support/id.dokun.easyloginmuse/` on macOS) and stores `{ id, name, accent, createdAt, lastUsedAt }`.
- Commands: `list_profiles`, `add_profile(name, accent)`, `rename_profile(id, name)`, `delete_profile(id)`, `open_profile(id)`, `close_profile()`, `browser_nav(action)`.
- Home screen: profile cards with initials avatar, accent tint, last-used label, hover rename/delete actions, plus an Add profile card and a first-run empty state.
- Add and rename use custom modal dialogs (no native `prompt()`); delete uses a confirmation modal that names the profile and warns about data loss.
- Add dialog offers the six accent dots: coral `#FF7A59`, teal `#1FB6A6`, amber `#FFB020`, violet `#7C6BD9`, blue `#4A90D9`, green `#5BA85B`.
- Design tokens implement the specified AruKecil palette, 24 px cards, 16 px buttons, pill chips, soft shadows, Bricolage Grotesque headings and DM Sans body text. Dark mode follows `prefers-color-scheme`; every accent has a dark tint/ink pair. All eight interaction states are represented (hover, focus-visible, active, disabled, loading via the toolbar pulse, empty, error toast/field error, idle).

## 5. Deletion

`delete_profile`:

1. Validates the id is a UUID (prevents path traversal through `<app data>/profiles/<id>`).
2. Confirms the profile exists, then closes any open webview.
3. Removes `<app data>/profiles/<uuid>` if present.
4. On macOS, best-effort removes `~/Library/WebKit/id.dokun.easyloginmuse/WebsiteDataStore/<UUID>` trying uppercase, original and lowercase spellings.
5. Removes the entry from `profiles.json`.

The store is removed before the list entry so a failed deletion leaves the profile visible and retryable.

## 6. Honest limitations

- **No Windows artifact was produced on this Mac.** The Windows code path (`data_directory`, cfg-gated) is compiled only on Windows and has not been executed here. Building on Windows with WebView2 installed is required to verify it.
- **macOS store deletion is best-effort.** WebKit owns `~/Library/WebKit/.../WebsiteDataStore/<UUID>`; if the directory name differs or WebKit is still holding it, removal can silently fail. The app ignores that error by design.
- **macOS 14+ required** for persistent per-profile WebKit stores. On older macOS the data store identifier is unavailable.
- `data_store_identifier` is deprecated in Tauri 2.13 in favour of `profile_identifier` (which also supports Windows profiles). It is used here because the specification requires it; the call is marked `#[allow(deprecated)]`. A future Tauri major may remove it.
- Only one profile can be open at a time, and the app has no tabs, downloads UI, address bar or history UI.
- Muse popups are redirected into the current profile webview rather than opening new windows.
- The frontend loads Bricolage Grotesque and DM Sans from Google Fonts; offline, it falls back to `system-ui`.
- The bundle is ad-hoc signed and not notarized, so distribution to other Macs needs signing/notarization.
- The GUI was intentionally not launched during this build, so runtime interaction was not exercised end to end.

## 7. How to run

```bash
cd ~/Documents/VIBECODING/muse-easy-login-tauri
export PATH="$HOME/.cargo/bin:$HOME/.nvm/versions/node/v24.22.2/bin:$PATH"
npm install
npm run tauri dev      # development
npm run tauri build    # release .app
open "src-tauri/target/release/bundle/macos/Easy Login Muse.app"
```
