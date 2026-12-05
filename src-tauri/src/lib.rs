//! Muelo (Muse Easy Login) - a multi-profile browser for muse.ai.
//!
//! Every profile is a separate `Profile` record in `profiles.json` and, more
//! importantly, a separate webview data store. On macOS the isolation key is
//! the profile UUID handed to `WebviewBuilder::data_store_identifier`; on
//! Windows and Linux the same UUID becomes a dedicated WebView2 data
//! directory under the app data folder. Nothing is shared between profiles.

use std::{
    collections::HashMap,
    fs,
    hash::{BuildHasher, Hasher},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{
    webview::{NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize,
    State, Webview, WebviewUrl, Window, WindowEvent,
};

/// Label of the child webview that renders muse.ai inside the main window.
const PROFILE_WEBVIEW_LABEL: &str = "profile-webview";
/// Height of the frontend toolbar. The browser webview starts below it.
const TOOLBAR_HEIGHT: f64 = 52.0;
/// Height of the popup bar shown above a popup sub-tab. The popup webview
/// starts below toolbar + this bar.
const POPUP_BAR_HEIGHT: f64 = 36.0;
const START_URL: &str = "https://muse.ai";

/// Hosts that may load INSIDE a profile webview: Muse itself, plus the
/// sign-in providers its login flow redirects through. Every other link
/// is handed to the system browser, so a profile session can never be
/// navigated away from Muse by a stray link.
fn is_allowed_in_app_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "muse.ai"
        || host.ends_with(".muse.ai")
        || matches!(
            host.as_str(),
            "accounts.google.com"
                | "appleid.apple.com"
                | "login.microsoftonline.com"
                | "accounts.meta.com"
                | "github.com"
                | "facebook.com"
        )
        || host.ends_with(".facebook.com")
}

/// Open a URL in the user's default browser (never inside the app).
fn open_in_system_browser(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Frontend entry point for the footer credit link. Only vidokun.com may
/// be opened this way — this is not a general-purpose URL opener.
#[tauri::command]
fn open_credit_link() {
    open_in_system_browser("https://vidokun.com");
}

/// How camera / microphone / screen-capture requests from web content are
/// answered. Without a handler the platform webviews handle these
/// inconsistently (WebView2 and WebKitGTK deny silently), which is why
/// voice/video features in Muse never even prompted.
///
/// - macOS: `Default` maps to WebKit's own permission prompt, and macOS
///   TCC asks on top of it (the app's Info.plist carries the camera /
///   microphone usage descriptions that make that prompt legal).
/// - Windows / Linux: neither WebView2 nor WebKitGTK has a built-in
///   prompt UI, so media capture is granted at the webview layer; the
///   operating system's own privacy settings still apply.
fn media_permission_response(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Camera | PermissionKind::Microphone | PermissionKind::DisplayCapture => {
            if cfg!(target_os = "macos") {
                PermissionResponse::Default
            } else {
                PermissionResponse::Allow
            }
        }
        _ => PermissionResponse::Default,
    }
}
const ACCENTS: [&str; 6] = ["coral", "teal", "amber", "violet", "blue", "green"];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub accent: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

impl Profile {
    fn new(name: String, accent: String) -> Self {
        Self {
            id: new_uuid(),
            name,
            accent,
            created_at: now_iso8601(),
            last_used_at: None,
        }
    }
}

#[derive(Default)]
pub struct AppState {
    profiles: Mutex<Vec<Profile>>,
    open_profile: Mutex<Option<String>>,
    browsers: Mutex<HashMap<String, Webview>>,
    /// One popup sub-tab webview per profile (created on demand).
    popups: Mutex<HashMap<String, Webview>>,
    /// Current URL of each profile's popup sub-tab.
    popup_urls: Mutex<HashMap<String, String>>,
    viewport_height: Mutex<Option<f64>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PopupChanged {
    profile_id: String,
    url: Option<String>,
    open: bool,
}

fn popup_label(profile_id: &str) -> String {
    format!("popup-{}", &profile_id[..8.min(profile_id.len())])
}

/// Defer a popup request to the main thread: creating a webview from
/// inside a navigation / new-window callback can deadlock on some
/// platforms, so the actual work always happens on the main thread.
fn request_popup(app: AppHandle, profile_id: String, url: tauri::Url) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = open_popup(&handle, &profile_id, url);
    });
}

/// Open (or reuse) the profile's popup sub-tab with the given URL.
///
/// The popup is a child webview that shares the profile's data store, so
/// sign-in popups and linked pages keep the profile's session. It covers
/// the browser area below a slim popup bar (rendered by the frontend)
/// whose Close button dismisses it — Muelo handles popups itself instead
/// of throwing them out to the system browser.
fn open_popup(app: &AppHandle, profile_id: &str, url: tauri::Url) -> Result<(), String> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| state_error())?;

    if let Some(existing) = state
        .popups
        .lock()
        .map_err(|_| state_error())?
        .get(profile_id)
        .cloned()
    {
        existing
            .navigate(url.clone())
            .map_err(|err| format!("Cannot navigate popup: {err}"))?;
        if let Ok(mut urls) = state.popup_urls.lock() {
            urls.insert(profile_id.to_string(), url.to_string());
        }
        emit_popup_changed(app, profile_id);
        layout_browser(app);
        return Ok(());
    }

    let window = app
        .get_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;
    let (width, height) = window_logical_size(&window)?;
    let label = popup_label(profile_id);

    let mut builder = WebviewBuilder::new(&label, WebviewUrl::External(url.clone()))
        .incognito(false)
        .disable_drag_drop_handler()
        .on_permission_request(|_webview, kind| media_permission_response(kind));

    // Inside the popup sub-tab the user is in control: any http(s) page
    // may load here. Non-web schemes (mailto:, tel:, …) still go to the
    // system, and a popup spawned by the popup reuses the same sub-tab.
    builder = builder.on_navigation(|url| {
        if url.scheme() == "about" || matches!(url.scheme(), "http" | "https") {
            true
        } else {
            open_in_system_browser(url.as_str());
            false
        }
    });
    let nested_handle = app.clone();
    let nested_label = label.clone();
    builder = builder.on_new_window(move |url, _features| {
        if matches!(url.scheme(), "http" | "https") {
            let handle = nested_handle.clone();
            let eval_handle = handle.clone();
            let label = nested_label.clone();
            let target =
                serde_json::to_string(url.as_str()).unwrap_or_else(|_| "\"\"".into());
            let _ = handle.run_on_main_thread(move || {
                if let Some(webview) = eval_handle.get_webview(&label) {
                    let _ = webview.eval(format!("window.location.assign({target});"));
                }
            });
        } else {
            open_in_system_browser(url.as_str());
        }
        NewWindowResponse::Deny
    });
    let tracked_id = profile_id.to_string();
    builder = builder.on_page_load(move |webview, payload| {
        if payload.event() == PageLoadEvent::Finished {
            let handle = webview.app_handle();
            if let Some(state) = handle.try_state::<AppState>() {
                if let Ok(mut urls) = state.popup_urls.lock() {
                    urls.insert(tracked_id.clone(), payload.url().to_string());
                }
            }
            emit_popup_changed(&handle, &tracked_id);
        }
    });

    #[cfg(target_os = "macos")]
    {
        builder = builder.data_store_identifier(uuid_bytes(profile_id)?);
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let data_dir = profile_dir(app, profile_id)?;
        fs::create_dir_all(&data_dir)
            .map_err(|err| format!("Cannot create profile data directory: {err}"))?;
        builder = builder.data_directory(data_dir);
    }

    let popup = window
        .add_child(
            builder,
            LogicalPosition::new(0.0, TOOLBAR_HEIGHT + POPUP_BAR_HEIGHT),
            LogicalSize::new(
                width,
                (height - TOOLBAR_HEIGHT - POPUP_BAR_HEIGHT).max(1.0),
            ),
        )
        .map_err(|err| format!("Cannot create popup webview: {err}"))?;

    state
        .popups
        .lock()
        .map_err(|_| state_error())?
        .insert(profile_id.to_string(), popup);
    if let Ok(mut urls) = state.popup_urls.lock() {
        urls.insert(profile_id.to_string(), url.to_string());
    }
    emit_popup_changed(app, profile_id);
    layout_browser(app);
    Ok(())
}

fn close_popup_for(state: &AppState, profile_id: &str) {
    let popup = {
        let Ok(mut popups) = state.popups.lock() else {
            return;
        };
        popups.remove(profile_id)
    };
    if let Some(popup) = popup {
        let _ = popup.close();
    }
    if let Ok(mut urls) = state.popup_urls.lock() {
        urls.remove(profile_id);
    }
}

#[tauri::command]
fn close_popup(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let current = state
        .open_profile
        .lock()
        .map_err(|_| state_error())?
        .clone()
        .ok_or_else(|| "No profile is open".to_string())?;
    close_popup_for(&state, &current);
    emit_popup_changed(&app, &current);
    layout_browser(&app);
    Ok(())
}

#[tauri::command]
fn get_popup(state: State<'_, AppState>, id: String) -> Option<String> {
    state.popup_urls.lock().ok()?.get(&id).cloned()
}

#[tauri::command]
fn open_popup_in_browser(state: State<'_, AppState>) -> Result<(), String> {
    let current = state
        .open_profile
        .lock()
        .map_err(|_| state_error())?
        .clone()
        .ok_or_else(|| "No profile is open".to_string())?;
    let url = state
        .popup_urls
        .lock()
        .map_err(|_| state_error())?
        .get(&current)
        .cloned()
        .ok_or_else(|| "No popup is open".to_string())?;
    open_in_system_browser(&url);
    Ok(())
}

fn emit_popup_changed(app: &AppHandle, profile_id: &str) {
    let (open, url) = app
        .try_state::<AppState>()
        .and_then(|state| {
            let popups = state.popups.lock().ok()?;
            let urls = state.popup_urls.lock().ok()?;
            Some((
                popups.contains_key(profile_id),
                urls.get(profile_id).cloned(),
            ))
        })
        .unwrap_or((false, None));
    let _ = app.emit(
        "popup-changed",
        PopupChanged {
            profile_id: profile_id.to_string(),
            url,
            open,
        },
    );
}

fn state_error() -> String {
    "Profile state is unavailable".to_string()
}

fn profiles_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Cannot resolve app data directory: {err}"))?;
    Ok(dir.join("profiles.json"))
}

/// Per-profile WebView2 / WebKitGTK data directory on Windows and Linux.
fn profile_dir(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Cannot resolve app data directory: {err}"))?;
    Ok(dir.join("profiles").join(id))
}

fn load_profiles(app: &AppHandle) -> Vec<Profile> {
    let Ok(path) = profiles_path(app) else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_profiles(app: &AppHandle, profiles: &[Profile]) -> Result<(), String> {
    let path = profiles_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("Cannot create data directory: {err}"))?;
    }
    let pretty = serde_json::to_string_pretty(profiles)
        .map_err(|err| format!("Cannot serialize profiles: {err}"))?;
    fs::write(&path, pretty).map_err(|err| format!("Cannot write profiles: {err}"))
}



#[tauri::command]
fn report_viewport(state: State<'_, AppState>, height: f64) {
    if height > 0.0 {
        if let Ok(mut guard) = state.viewport_height.lock() {
            *guard = Some(height);
        }
    }
}

#[tauri::command]
fn list_profiles(state: State<'_, AppState>) -> Result<Vec<Profile>, String> {
    let profiles = state.profiles.lock().map_err(|_| state_error())?;
    Ok(profiles.clone())
}

#[tauri::command]
fn add_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    accent: String,
) -> Result<Profile, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    if name.chars().count() > 40 {
        return Err("Profile name must be 40 characters or fewer".into());
    }
    let accent = if ACCENTS.contains(&accent.as_str()) {
        accent
    } else {
        "coral".to_string()
    };

    let profile = Profile::new(name, accent);
    let mut profiles = state.profiles.lock().map_err(|_| state_error())?;
    profiles.push(profile.clone());
    save_profiles(&app, &profiles)?;
    Ok(profile)
}

#[tauri::command]
fn rename_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<Profile, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    if name.chars().count() > 40 {
        return Err("Profile name must be 40 characters or fewer".into());
    }

    let mut profiles = state.profiles.lock().map_err(|_| state_error())?;
    let profile = profiles
        .iter_mut()
        .find(|profile| profile.id == id)
        .ok_or_else(|| "Profile not found".to_string())?;
    profile.name = name;
    let updated = profile.clone();
    save_profiles(&app, &profiles)?;
    Ok(updated)
}

#[tauri::command]
fn delete_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    if !is_uuid(&id) {
        return Err("Invalid profile id".into());
    }

    {
        let profiles = state.profiles.lock().map_err(|_| state_error())?;
        if !profiles.iter().any(|profile| profile.id == id) {
            return Err("Profile not found".into());
        }
    }

    close_profile_webview(&state, &id);

    // Remove the on-disk store first: if that fails the profile stays listed
    // and the user can retry instead of losing the entry silently.
    let dir = profile_dir(&app, &id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|err| format!("Cannot remove profile data: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    remove_macos_store(&id);

    let mut profiles = state.profiles.lock().map_err(|_| state_error())?;
    profiles.retain(|profile| profile.id != id);
    save_profiles(&app, &profiles)?;
    Ok(())
}

#[tauri::command]
#[allow(deprecated)]
async fn open_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Profile, String> {
    let profile = {
        let profiles = state.profiles.lock().map_err(|_| state_error())?;
        profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or_else(|| "Profile not found".to_string())?
    };

    // Tab model: an opened profile keeps its webview alive. Switching
    // tabs only moves webviews around; nothing reloads, so the page,
    // scroll position and any in-progress work survive the switch.
    let existing = {
        let browsers = state.browsers.lock().map_err(|_| state_error())?;
        browsers.get(&profile.id).cloned()
    };
    if let Some(webview) = existing {
        activate(&app, &state, &profile.id, &webview);
    } else {
        let window = app
            .get_window("main")
            .ok_or_else(|| "Main window not found".to_string())?;
        let (width, height) = window_logical_size(&window)?;
        let label = format!("browser-{}", &profile.id[..8.min(profile.id.len())]);

        let mut builder = WebviewBuilder::new(
            &label,
            WebviewUrl::External(
                START_URL
                    .parse()
                    .map_err(|_| "Invalid start URL".to_string())?,
            ),
        )
        .incognito(false)
        // The window-level dragDropEnabled flag does NOT cover child
        // webviews: each WebviewBuilder installs Tauri's own drag-drop
        // handler, which consumes file drops before the page sees them.
        // Disabling it per webview lets drops fall through to the webview's
        // native handling, so Muse's HTML5 upload zones receive the files.
        .disable_drag_drop_handler()
        .on_permission_request(|_webview, kind| media_permission_response(kind));

        // Muse is locked in: a main-frame navigation to any host outside
        // the allowlist is blocked, and the link opens in the profile's
        // popup sub-tab instead (same data store, closable) — the profile
        // session itself never leaves Muse.
        let nav_app = app.clone();
        let nav_profile = profile.id.clone();
        builder = builder.on_navigation(move |url| {
            if url.scheme() == "about" {
                return true;
            }
            match url.host_str() {
                Some(host) if is_allowed_in_app_host(host) => true,
                _ => {
                    if matches!(url.scheme(), "http" | "https") {
                        request_popup(nav_app.clone(), nav_profile.clone(), url.clone());
                    } else {
                        open_in_system_browser(url.as_str());
                    }
                    false
                }
            }
        });

        // Popups (window.open / target=_blank) open in the profile's popup
        // sub-tab, which shares this profile's data store — sign-in popups
        // keep working and the user closes the sub-tab when done.
        let popup_app = app.clone();
        let popup_profile = profile.id.clone();
        builder = builder.on_new_window(move |url, _features| {
            if matches!(url.scheme(), "http" | "https") {
                request_popup(popup_app.clone(), popup_profile.clone(), url);
            } else {
                open_in_system_browser(url.as_str());
            }
            NewWindowResponse::Deny
        });

        #[cfg(target_os = "macos")]
        {
            builder = builder.data_store_identifier(uuid_bytes(&profile.id)?);
        }
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let data_dir = profile_dir(&app, &profile.id)?;
            fs::create_dir_all(&data_dir)
                .map_err(|err| format!("Cannot create profile data directory: {err}"))?;
            builder = builder.data_directory(data_dir);
        }

        let browser = window
            .add_child(
                builder,
                LogicalPosition::new(0.0, TOOLBAR_HEIGHT),
                LogicalSize::new(width, (height - TOOLBAR_HEIGHT).max(1.0)),
            )
            .map_err(|err| format!("Cannot create profile webview: {err}"))?;

        {
            let mut browsers = state.browsers.lock().map_err(|_| state_error())?;
            browsers.insert(profile.id.clone(), browser.clone());
        }
        activate(&app, &state, &profile.id, &browser);
    }

    let updated = {
        let mut profiles = state.profiles.lock().map_err(|_| state_error())?;
        let entry = profiles
            .iter_mut()
            .find(|entry| entry.id == profile.id)
            .ok_or_else(|| "Profile not found".to_string())?;
        entry.last_used_at = Some(now_iso8601());
        let updated = entry.clone();
        save_profiles(&app, &profiles)?;
        updated
    };

    Ok(updated)
}

#[tauri::command]
fn close_profile(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(browsers) = state.browsers.lock() {
        for webview in browsers.values() {
            park_webview(&app, webview);
        }
    }
    if let Ok(popups) = state.popups.lock() {
        for webview in popups.values() {
            park_webview(&app, webview);
        }
    }
    let mut current = state.open_profile.lock().map_err(|_| state_error())?;
    *current = None;
    Ok(())
}

#[tauri::command]
fn browser_nav(state: State<'_, AppState>, action: String) -> Result<(), String> {
    let current = state
        .open_profile
        .lock()
        .map_err(|_| state_error())?
        .clone()
        .ok_or_else(|| "No profile is open".to_string())?;
    // While the popup sub-tab is on top, the toolbar's back / forward /
    // reload buttons drive the popup, not the parked profile webview.
    let webview = state
        .popups
        .lock()
        .map_err(|_| state_error())?
        .get(&current)
        .cloned()
        .or_else(|| {
            state
                .browsers
                .lock()
                .ok()
                .and_then(|browsers| browsers.get(&current).cloned())
        })
        .ok_or_else(|| "No profile is open".to_string())?;

    let script = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        other => return Err(format!("Unsupported navigation action: {other}")),
    };

    webview
        .eval(script)
        .map_err(|err| format!("Cannot talk to the profile webview: {err}"))
}

fn park_webview(app: &AppHandle, webview: &Webview) {
    if let Some(window) = app.get_window("main") {
        if let Ok(inner) = window.inner_size() {
            let _ = webview.set_position(PhysicalPosition::new(0, inner.height as i32 + 200));
        }
    }
}

fn activate(app: &AppHandle, state: &AppState, id: &str, _webview: &Webview) {
    if let Ok(mut current) = state.open_profile.lock() {
        *current = Some(id.to_string());
    }
    // layout_browser parks every other profile's webviews and shows this
    // profile's popup sub-tab instead of its main webview when one is open.
    layout_browser(app);
}

fn close_profile_webview(state: &AppState, id: &str) {
    close_popup_for(state, id);
    let webview = {
        let Ok(mut browsers) = state.browsers.lock() else {
            return;
        };
        browsers.remove(id)
    };
    if let Some(webview) = webview {
        let _ = webview.close();
    }
    if let Ok(mut current) = state.open_profile.lock() {
        if current.as_deref() == Some(id) {
            *current = None;
        }
    }
}

fn window_logical_size(window: &Window) -> Result<(f64, f64), String> {
    let size = window
        .inner_size()
        .map_err(|err| format!("Cannot read window size: {err}"))?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let logical = size.to_logical::<f64>(scale);
    Ok((logical.width, logical.height))
}

/// Keeps the browser webview below the fixed 52px toolbar on every resize.
/// Tauri's `auto_resize` scales positions proportionally, which would move the
/// toolbar boundary, so the bounds are recomputed explicitly here.
/// Position the profile webview in PHYSICAL pixels.
///
/// wry does not scale the position passed to `add_child` / `set_position`
/// on Retina displays (the logical value lands as raw device pixels, so
/// the webview starts halfway up the toolbar), while sizes ARE scaled.
/// Computing the frame from `inner_size()` (already physical) and the
/// window's scale factor keeps the webview glued to the toolbar's bottom
/// edge on both 1x and 2x displays.
fn layout_browser_physical(app: &AppHandle, webview: &Webview) {
    layout_webview_physical(app, webview, 0.0);
}

/// Same physical-pixel layout as the profile webview, but the webview
/// starts `extra_top` logical pixels lower (the popup sub-tab sits below
/// the popup bar as well as the toolbar).
fn layout_webview_physical(app: &AppHandle, webview: &Webview, extra_top: f64) {
    let Some(window) = app.get_window("main") else {
        return;
    };
    let Ok(inner) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    // The main webview's page is inset from the top of its frame by the
    // macOS safe area (roughly the title bar height), so in window
    // coordinates the toolbar's bottom edge sits at TOOLBAR_HEIGHT +
    // inset, not at TOOLBAR_HEIGHT. The frontend reports its layout
    // viewport height; frame height minus viewport height is the inset.
    // This self-calibrates on any display and macOS version.
    let inset = app
        .try_state::<AppState>()
        .and_then(|state| state.viewport_height.lock().ok().and_then(|guard| *guard))
        .map(|viewport| ((inner.height as f64 / scale) - viewport).max(0.0))
        .unwrap_or(0.0);
    let top_physical = ((TOOLBAR_HEIGHT + extra_top + inset) * scale).round() as i32;
    let height = inner
        .height
        .saturating_sub(top_physical.max(0) as u32)
        .max(1);
    let _ = webview.set_position(PhysicalPosition::new(0, top_physical));
    let _ = webview.set_size(PhysicalSize::new(inner.width, height));
}

fn layout_browser(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let current = {
        let Ok(guard) = state.open_profile.lock() else {
            return;
        };
        guard.clone()
    };
    // The open profile shows its popup sub-tab on top when one exists;
    // its main webview is parked underneath until the popup closes.
    // Snapshots are cloned out of the locks first: holding an if-let
    // scrutinee guard here trips Rust's temporary-lifetime rules.
    let open_popup = current.as_ref().and_then(|id| {
        state
            .popups
            .lock()
            .ok()
            .and_then(|popups| popups.get(id).cloned())
    });
    let browsers_snapshot: Vec<(String, Webview)> = state
        .browsers
        .lock()
        .map(|guard| {
            guard
                .iter()
                .map(|(id, webview)| (id.clone(), webview.clone()))
                .collect()
        })
        .unwrap_or_default();
    for (profile_id, webview) in &browsers_snapshot {
        if current.as_deref() == Some(profile_id.as_str()) && open_popup.is_none() {
            layout_browser_physical(app, webview);
        } else {
            park_webview(app, webview);
        }
    }
    let popups_snapshot: Vec<(String, Webview)> = state
        .popups
        .lock()
        .map(|guard| {
            guard
                .iter()
                .map(|(id, webview)| (id.clone(), webview.clone()))
                .collect()
        })
        .unwrap_or_default();
    for (profile_id, webview) in &popups_snapshot {
        if current.as_deref() == Some(profile_id.as_str()) {
            layout_webview_physical(app, webview, POPUP_BAR_HEIGHT);
        } else {
            park_webview(app, webview);
        }
    }
}

fn install_resize_handler(app: &AppHandle) {
    let Some(window) = app.get_window("main") else {
        return;
    };
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Resized(_)) {
            layout_browser(&handle);
        }
    });
}

/// Best-effort removal of the WebKit store created for a profile UUID.
/// WebKit owns this directory; the app only removes it while no webview uses it.
#[cfg(target_os = "macos")]
fn remove_macos_store(profile_id: &str) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let base = PathBuf::from(home)
        .join("Library/WebKit/id.dokun.easyloginmuse/WebsiteDataStore");

    let mut candidates = vec![
        profile_id.to_uppercase(),
        profile_id.to_string(),
        profile_id.to_lowercase(),
    ];
    candidates.dedup();

    for candidate in candidates {
        let path = base.join(candidate);
        if path.is_dir() {
            let _ = fs::remove_dir_all(path);
            break;
        }
    }
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.chars().enumerate().all(|(index, character)| match index {
            8 | 13 | 18 | 23 => character == '-',
            _ => character.is_ascii_hexdigit(),
        })
}

fn uuid_bytes(id: &str) -> Result<[u8; 16], String> {
    if !is_uuid(id) {
        return Err("Profile id is not a valid UUID".into());
    }
    let hex: String = id.chars().filter(|character| *character != '-').collect();
    let mut bytes = [0u8; 16];
    for (index, slot) in bytes.iter_mut().enumerate() {
        let start = index * 2;
        *slot = u8::from_str_radix(&hex[start..start + 2], 16)
            .map_err(|_| "Profile id is not a valid UUID".to_string())?;
    }
    Ok(bytes)
}

/// UUID v4 formatted id. Entropy comes from the OS-seeded `RandomState` plus a
/// monotonic counter, so no extra crate is needed for a 122-bit random value.
fn new_uuid() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);

    let mut first = std::collections::hash_map::RandomState::new().build_hasher();
    first.write_u128(nanos);
    first.write_u64(counter);
    first.write_u32(std::process::id());
    let a = first.finish();

    let mut second = std::collections::hash_map::RandomState::new().build_hasher();
    second.write_u64(a);
    second.write_u128(nanos ^ 0x9e37_79b9_7f4a_7c15);
    let b = second.finish();

    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let hex = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn now_iso8601() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format_iso8601(seconds)
}

fn format_iso8601(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        remainder / 3_600,
        (remainder % 3_600) / 60,
        remainder % 60
    )
}

/// Howard Hinnant's days-to-civil-date algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u32;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let profiles = load_profiles(app.handle());
            app.manage(AppState {
                profiles: Mutex::new(profiles),
                open_profile: Mutex::new(None),
                browsers: Mutex::new(HashMap::new()),
                popups: Mutex::new(HashMap::new()),
                popup_urls: Mutex::new(HashMap::new()),
                viewport_height: Mutex::new(None),
            });
            install_resize_handler(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            report_viewport,
            add_profile,
            rename_profile,
            delete_profile,
            open_profile,
            close_profile,
            browser_nav,
            open_credit_link,
            close_popup,
            get_popup,
            open_popup_in_browser
        ])
        .run(tauri::generate_context!())
        .expect("error while running Easy Login Muse");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_round_trips_to_bytes() {
        let id = new_uuid();
        assert_eq!(id.len(), 36);
        let bytes = uuid_bytes(&id).expect("generated uuid must parse");
        assert_eq!(bytes[6] >> 4, 4);
        assert_eq!(bytes[8] >> 6, 2);
    }

    #[test]
    fn uuid_bytes_rejects_invalid_ids() {
        assert!(uuid_bytes("not-a-uuid").is_err());
        assert!(uuid_bytes("../../../../etc/passwd").is_err());
        assert!(!is_uuid("00000000-0000-4000-8000-00000000000/"));
    }

    #[test]
    fn media_permissions_are_answered_deliberately() {
        // Non-media kinds always fall through to the platform default.
        assert_eq!(
            media_permission_response(PermissionKind::Notifications),
            PermissionResponse::Default
        );
        // Media capture: macOS prompts (WebKit + TCC); other platforms
        // have no prompt UI, so the webview layer grants it.
        #[cfg(target_os = "macos")]
        assert_eq!(
            media_permission_response(PermissionKind::Camera),
            PermissionResponse::Default
        );
        #[cfg(not(target_os = "macos"))]
        assert_eq!(
            media_permission_response(PermissionKind::Camera),
            PermissionResponse::Allow
        );
    }

    #[test]
    fn in_app_host_allowlist_locks_to_muse_and_sign_in() {
        assert!(is_allowed_in_app_host("muse.ai"));
        assert!(is_allowed_in_app_host("chat.muse.ai"));
        assert!(is_allowed_in_app_host("MUSE.AI"));
        assert!(is_allowed_in_app_host("accounts.google.com"));
        assert!(!is_allowed_in_app_host("google.com"));
        assert!(!is_allowed_in_app_host("example.com"));
        assert!(!is_allowed_in_app_host("muse.ai.evil.example"));
        assert!(!is_allowed_in_app_host("notmuse.ai"));
    }

    #[test]
    fn iso8601_matches_known_timestamp() {
        assert_eq!(format_iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_iso8601(1_765_000_000), "2025-12-06T05:46:40Z");
    }
}
