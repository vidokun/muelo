const { invoke } = window.__TAURI__.core;

const ACCENTS = ["coral", "teal", "amber", "violet", "blue", "green"];

const ICONS = {
  back: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 18l-6-6 6-6"/></svg>',
  forward:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 6l6 6-6 6"/></svg>',
  reload:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20.5 12a8.5 8.5 0 1 1-2.6-6.1"/><path d="M20.5 3.5v5h-5"/></svg>',
  rename:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>',
  delete:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 6h18"/><path d="M8 6V4h8v2"/><path d="M19 6l-1 14H6L5 6"/><path d="M10 11v6M14 11v6"/></svg>',
  open: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 17L17 7"/><path d="M8 7h9v9"/></svg>',
};

const ui = {
  profiles: [],
  current: null,
  modal: null,
  accent: "coral",
  opening: false,
  openIds: new Set(),
  toastTimer: null,
  popupUrl: null,
};

const dom = {
  home: document.getElementById("home-screen"),
  browser: document.getElementById("browser-screen"),
  grid: document.getElementById("profile-grid"),
  empty: document.getElementById("empty-state"),
  modalRoot: document.getElementById("modal-root"),
  toast: document.getElementById("toast"),
  tabStrip: document.getElementById("tab-strip"),
  popupBar: document.getElementById("popup-bar"),
  popupUrl: document.getElementById("popup-url"),
};

/* ------------------------------------------------------------- helpers */

function escapeHtml(value) {
  return String(value).replace(
    /[&<>"']/g,
    (character) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[character],
  );
}

function safeAccent(accent) {
  return ACCENTS.includes(accent) ? accent : "coral";
}

function initials(name) {
  const words = String(name).trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[words.length - 1][0]).toUpperCase();
}

function lastUsedLabel(profile) {
  if (!profile.lastUsedAt) return "Never used";
  const timestamp = new Date(profile.lastUsedAt).getTime();
  if (Number.isNaN(timestamp)) return "Never used";
  const minutes = Math.max(0, Math.floor((Date.now() - timestamp) / 60_000));
  if (minutes < 1) return "Used just now";
  if (minutes < 60) return `Used ${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `Used ${hours} h ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "Used yesterday";
  if (days < 30) return `Used ${days} d ago`;
  return `Used ${new Date(profile.lastUsedAt).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  })}`;
}

function showToast(message, tone = "error") {
  dom.toast.textContent = message;
  dom.toast.classList.toggle("is-error", tone === "error");
  dom.toast.hidden = false;
  clearTimeout(ui.toastTimer);
  ui.toastTimer = setTimeout(() => {
    dom.toast.hidden = true;
  }, 4200);
}

function errorMessage(error) {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong.";
}

/* ------------------------------------------------------------- rendering */

function renderProfiles() {
  const hasProfiles = ui.profiles.length > 0;
  dom.empty.hidden = hasProfiles;
  dom.grid.hidden = !hasProfiles;

  if (!hasProfiles) {
    dom.grid.innerHTML = "";
    return;
  }

  const cards = ui.profiles
    .map((profile) => {
      const accent = safeAccent(profile.accent);
      const name = escapeHtml(profile.name);
      return `
        <article class="profile-card accent-${accent}" data-id="${profile.id}" role="button" tabindex="0" aria-label="Open profile ${name}">
          <div class="card-top">
            <span class="avatar" aria-hidden="true">${escapeHtml(initials(profile.name))}</span>
            <div class="card-actions">
              <button class="icon-btn" type="button" data-action="rename" data-id="${profile.id}" aria-label="Rename ${name}" title="Rename">${ICONS.rename}</button>
              <button class="icon-btn is-danger" type="button" data-action="delete" data-id="${profile.id}" aria-label="Delete ${name}" title="Delete">${ICONS.delete}</button>
            </div>
          </div>
          <div class="card-bottom">
            <div>
              <h3 class="profile-name" title="${name}">${name}</h3>
              <p class="profile-meta">${escapeHtml(lastUsedLabel(profile))}</p>
            </div>
            <span class="card-open" aria-hidden="true">${ICONS.open}</span>
          </div>
        </article>`;
    })
    .join("");

  dom.grid.innerHTML = `${cards}
    <button class="add-card" id="add-card" type="button">
      <span class="add-plus" aria-hidden="true">+</span>
      <span>Add profile</span>
    </button>`;
}

function renderToolbar() {
  if (!dom.tabStrip) return;
  dom.tabStrip.replaceChildren(
    ...ui.profiles.map((profile) => {
      const tab = document.createElement("button");
      tab.type = "button";
      tab.className =
        "tab accent-" +
        safeAccent(profile.accent) +
        (ui.current && profile.id === ui.current.id ? " is-active" : "") +
        (ui.openIds.has(profile.id) ? " is-open" : "");
      tab.setAttribute("role", "tab");
      tab.setAttribute(
        "aria-selected",
        ui.current && profile.id === ui.current.id ? "true" : "false"
      );
      tab.title = profile.name;
      const avatar = document.createElement("span");
      avatar.className = "tab-avatar";
      avatar.textContent = initials(profile.name);
      const label = document.createElement("span");
      label.className = "tab-name";
      label.textContent = profile.name;
      tab.append(avatar, label);
      tab.addEventListener("click", () => {
        if (!ui.current || profile.id !== ui.current.id) {
          openProfile(profile.id);
        }
      });
      return tab;
    })
  );
}

function showHome() {
  dom.browser.hidden = true;
  dom.home.hidden = false;
  document.body.dataset.view = "home";
}

function showBrowser() {
  dom.home.hidden = true;
  dom.browser.hidden = false;
  document.body.dataset.view = "browser";
}

/* ------------------------------------------------------------- data */

async function refresh() {
  try {
    ui.profiles = await invoke("list_profiles");
    renderProfiles();
  } catch (error) {
    showToast(`Cannot load profiles: ${errorMessage(error)}`);
  }
}

async function openProfile(id) {
  if (ui.opening) return;
  ui.opening = true;
  try {
    await invoke("report_viewport", { height: window.innerHeight }).catch(() => {});
    const profile = await invoke("open_profile", { id });
    ui.current = profile;
    ui.openIds.add(profile.id);
    renderToolbar();
    showBrowser();
    await syncPopup();
  } catch (error) {
    showToast(`Cannot open profile: ${errorMessage(error)}`);
  } finally {
    ui.opening = false;
  }
}

async function closeProfile() {
  try {
    await invoke("close_profile");
  } catch (error) {
    showToast(`Cannot close profile: ${errorMessage(error)}`);
  }
  ui.current = null;
  ui.popupUrl = null;
  renderPopup();
  showHome();
  await refresh();
}

/* ------------------------------------------------------------- popup */

// The popup sub-tab is a native webview owned by Rust; this bar is only
// its chrome. Rust emits `popup-changed` whenever a popup opens, navigates
// or closes, and get_popup re-syncs the bar after tab switches.
function renderPopup() {
  const show = Boolean(ui.current && ui.popupUrl);
  dom.popupBar.hidden = !show;
  dom.popupUrl.textContent = show ? ui.popupUrl : "";
  dom.popupUrl.title = show ? ui.popupUrl : "";
}

async function syncPopup() {
  if (!ui.current) {
    ui.popupUrl = null;
    renderPopup();
    return;
  }
  try {
    ui.popupUrl = await invoke("get_popup", { id: ui.current.id });
  } catch {
    ui.popupUrl = null;
  }
  renderPopup();
}

async function closePopup() {
  try {
    await invoke("close_popup");
  } catch (error) {
    showToast(`Cannot close popup: ${errorMessage(error)}`);
  }
  ui.popupUrl = null;
  renderPopup();
}

async function navigate(action) {
  try {
    await invoke("browser_nav", { action });
  } catch (error) {
    showToast(`Navigation failed: ${errorMessage(error)}`);
  }
}

/* ------------------------------------------------------------- modal */

function nextAccent() {
  const used = new Set(ui.profiles.map((profile) => safeAccent(profile.accent)));
  return ACCENTS.find((accent) => !used.has(accent)) ?? "coral";
}

function accentDots() {
  return ACCENTS.map(
    (accent) => `
      <button
        class="accent-dot accent-${accent}"
        type="button"
        role="radio"
        aria-checked="${accent === ui.accent}"
        aria-label="${accent[0].toUpperCase() + accent.slice(1)}"
        data-accent="${accent}"
      ></button>`,
  ).join("");
}

function nameField(value) {
  return `
    <label class="field-label" for="profile-name">Profile name</label>
    <input
      class="text-input"
      id="profile-name"
      type="text"
      maxlength="40"
      autocomplete="off"
      spellcheck="false"
      placeholder="e.g. Studio account"
      value="${escapeHtml(value)}"
    />
    <p class="field-error" id="field-error" hidden></p>`;
}

function renderModal() {
  if (!ui.modal) {
    dom.modalRoot.innerHTML = "";
    return;
  }

  const { mode, profile } = ui.modal;

  if (mode === "delete") {
    dom.modalRoot.innerHTML = `
      <div class="modal-backdrop" data-close="true">
        <div class="modal" role="dialog" aria-modal="true" aria-labelledby="modal-title">
          <h2 id="modal-title">Delete this profile?</h2>
          <div class="modal-body">
            <p class="modal-note">
              <strong>${escapeHtml(profile.name)}</strong> and its cookies, local storage and cache
              will be removed from this device.
            </p>
            <p class="modal-footnote">This cannot be undone.</p>
          </div>
          <div class="modal-actions">
            <button class="btn btn-ghost" type="button" data-close="true">Cancel</button>
            <button class="btn btn-danger" type="button" id="modal-submit">Delete profile</button>
          </div>
        </div>
      </div>`;
  } else {
    const title = mode === "rename" ? "Rename profile" : "New profile";
    const submit = mode === "rename" ? "Save name" : "Create profile";
    dom.modalRoot.innerHTML = `
      <div class="modal-backdrop" data-close="true">
        <div class="modal" role="dialog" aria-modal="true" aria-labelledby="modal-title">
          <h2 id="modal-title">${title}</h2>
          <p class="modal-sub">Each profile keeps its own cookies and local storage.</p>
          <div class="modal-body">
            ${nameField(mode === "rename" ? profile.name : "")}
            ${
              mode === "add"
                ? `<p class="field-label">Accent colour</p>
                   <div class="accent-row" role="radiogroup" aria-label="Accent colour">${accentDots()}</div>`
                : ""
            }
          </div>
          <div class="modal-actions">
            <button class="btn btn-ghost" type="button" data-close="true">Cancel</button>
            <button class="btn btn-primary" type="button" id="modal-submit">${submit}</button>
          </div>
        </div>
      </div>`;
  }

  const submit = document.getElementById("modal-submit");
  submit.addEventListener("click", submitModal);

  const input = document.getElementById("profile-name");
  if (input) {
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        submitModal();
      }
    });
    input.focus();
    input.select();
  } else {
    submit.focus();
  }
}

function openModal(mode, profile = null) {
  ui.modal = { mode, profile };
  if (mode === "add") ui.accent = nextAccent();
  renderModal();
}

function closeModal() {
  ui.modal = null;
  renderModal();
}

function setFieldError(message) {
  const input = document.getElementById("profile-name");
  const error = document.getElementById("field-error");
  if (input) input.setAttribute("aria-invalid", "true");
  if (error) {
    error.textContent = message;
    error.hidden = false;
  }
}

async function submitModal() {
  if (!ui.modal) return;
  const { mode, profile } = ui.modal;

  if (mode === "delete") {
    try {
      await invoke("delete_profile", { id: profile.id });
      if (ui.current?.id === profile.id) ui.current = null;
      ui.openIds.delete(profile.id);
      closeModal();
      await refresh();
      showToast("Profile deleted.", "info");
    } catch (error) {
      showToast(`Cannot delete profile: ${errorMessage(error)}`);
    }
    return;
  }

  const input = document.getElementById("profile-name");
  const name = input?.value.trim() ?? "";
  if (!name) {
    setFieldError("Please enter a profile name.");
    input?.focus();
    return;
  }

  try {
    if (mode === "add") {
      await invoke("add_profile", { name, accent: ui.accent });
    } else {
      await invoke("rename_profile", { id: profile.id, name });
    }
    closeModal();
    await refresh();
  } catch (error) {
    setFieldError(errorMessage(error));
  }
}

/* ------------------------------------------------------------- events */

function onGridClick(event) {
  const actionButton = event.target.closest("[data-action]");
  if (actionButton) {
    event.stopPropagation();
    const profile = ui.profiles.find((entry) => entry.id === actionButton.dataset.id);
    if (!profile) return;
    if (actionButton.dataset.action === "rename") openModal("rename", profile);
    if (actionButton.dataset.action === "delete") openModal("delete", profile);
    return;
  }

  if (event.target.closest("#add-card")) {
    openModal("add");
    return;
  }

  const card = event.target.closest(".profile-card");
  if (card) openProfile(card.dataset.id);
}

function onGridKeydown(event) {
  if (event.key !== "Enter" && event.key !== " ") return;
  const card = event.target.closest(".profile-card");
  if (!card || event.target.closest("[data-action]")) return;
  event.preventDefault();
  openProfile(card.dataset.id);
}

function onModalClick(event) {
  if (event.target.classList.contains("modal-backdrop")) {
    closeModal();
    return;
  }

  if (event.target.closest("button[data-close]")) {
    closeModal();
    return;
  }

  const dot = event.target.closest("[data-accent]");
  if (dot) {
    ui.accent = dot.dataset.accent;
    document.querySelectorAll("[data-accent]").forEach((element) => {
      element.setAttribute("aria-checked", String(element.dataset.accent === ui.accent));
    });
  }
}

function onGlobalKeydown(event) {
  if (event.key === "Escape" && ui.modal) {
    closeModal();
    return;
  }
  const modifier = event.metaKey || event.ctrlKey;
  if (modifier && event.key.toLowerCase() === "n" && !ui.modal && !ui.current) {
    event.preventDefault();
    openModal("add");
  }
}

function bindEvents() {
  document.getElementById("add-profile").addEventListener("click", () => openModal("add"));
  document.getElementById("add-profile-empty").addEventListener("click", () => openModal("add"));

  dom.grid.addEventListener("click", onGridClick);
  dom.grid.addEventListener("keydown", onGridKeydown);

  document.getElementById("back-to-profiles").addEventListener("click", closeProfile);

  document.querySelectorAll(".credit-link").forEach((button) => {
    button.addEventListener("click", () => {
      invoke("open_credit_link").catch(() => {});
    });
  });

  document.getElementById("popup-close").addEventListener("click", closePopup);
  document.getElementById("popup-external").addEventListener("click", () => {
    invoke("open_popup_in_browser").catch((error) => {
      showToast(`Cannot open in browser: ${errorMessage(error)}`);
    });
  });

  const { listen } = window.__TAURI__.event;
  listen("popup-changed", (event) => {
    const payload = event.payload;
    if (!ui.current || payload.profileId !== ui.current.id) return;
    ui.popupUrl = payload.open ? payload.url : null;
    renderPopup();
  }).catch(() => {});

  document.querySelectorAll("[data-nav]").forEach((button) => {
    button.innerHTML = ICONS[button.dataset.nav];
    button.addEventListener("click", () => navigate(button.dataset.nav));
  });

  dom.modalRoot.addEventListener("click", onModalClick);
  document.addEventListener("keydown", onGlobalKeydown);

  window.addEventListener("focus", () => {
    if (!ui.current && !ui.modal) refresh();
  });
  const reportViewport = () => {
    invoke("report_viewport", { height: window.innerHeight }).catch(() => {});
  };
  window.addEventListener("resize", reportViewport);
  reportViewport();
}

async function init() {
  bindEvents();
  await refresh();
  showHome();
}

init();
