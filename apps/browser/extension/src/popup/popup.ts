import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "./popup.css";
import { isError, userMessageForCode } from "../types/protocol";
import type { BrowserResponse, RpcRequest, RpcTarget } from "../types/protocol";
import {
  NativeHostError,
  callTargetRpc,
  deleteTargetCredential,
  hasEmbeddedCredentials,
  isHttpUrl,
  storeTargetCredential,
} from "../shared/native";
import { browserApi, sendRuntimeMessage } from "../shared/browser-api";
import type { BrowserTarget, ExtensionSettings } from "../background/service-worker";
import {
  downloadContextForStream,
  type MediaRequestContext,
} from "../background/media-interception";
import {
  formatIdForDownload,
  isVideoOnlyFormat,
  qualityLabelForFormat,
} from "./media-format";
import type { MediaFormat } from "./media-format";
import { parseBatchResult } from "./batch-result";
import type { InterceptRule } from "../types/rules";

// ──DOM refs ──────────────────────────────────────────────────────────────

const statusBadge    = q<HTMLElement>("#status-badge");
const statusText     = q<HTMLElement>("#status-text");
const urlInput       = q<HTMLInputElement>("#url-input");
const useTabBtn      = q<HTMLButtonElement>("#use-tab-btn");
const submitBtn      = q<HTMLButtonElement>("#submit-btn");
const fetchFormatsBtn = q<HTMLButtonElement>("#fetch-formats-btn");
const detectedMedia  = q<HTMLElement>("#media-detected");
const detectedMediaText = q<HTMLElement>("#media-detected-text");
const detectedMediaBtn = q<HTMLButtonElement>("#detected-media-btn");
const scanPageBtn    = q<HTMLButtonElement>("#scan-page-btn");
const qualityPanel   = q<HTMLElement>("#quality-panel");
const qualityTitle   = q<HTMLElement>("#quality-title");
const qualityList    = q<HTMLElement>("#quality-list");
const downloadAllFormatsBtn = q<HTMLButtonElement>("#download-all-formats-btn");
const btnText        = q<HTMLElement>("#btn-text");
const resultBanner   = q<HTMLElement>("#result-banner");
const taskList       = q<HTMLElement>("#task-list");
const taskFeedback   = q<HTMLElement>("#task-feedback");
const refreshBtn     = q<HTMLButtonElement>("#refresh-tasks-btn");
const scanBtn        = q<HTMLButtonElement>("#scan-btn");
const scanEmpty      = q<HTMLElement>("#scan-empty");
const scanTitle       = q<HTMLElement>("#scan-title");
const scanDescription = q<HTMLElement>("#scan-description");
const scanFeedback   = q<HTMLElement>("#scan-feedback");
const resourceList   = q<HTMLElement>("#resource-list");
const resourceFilters = q<HTMLElement>("#resource-filters");
const resActions     = q<HTMLElement>("#resource-actions");
const selectedCount  = q<HTMLElement>("#selected-count");
const dlSelectedBtn  = q<HTMLButtonElement>("#download-selected-btn");
const settingsBtn    = q<HTMLButtonElement>("#settings-btn");
const settingsPanel  = q<HTMLElement>("#settings-panel");
const settingsClose  = q<HTMLButtonElement>("#settings-close-btn");
const settingsSave   = q<HTMLButtonElement>("#settings-save-btn");
const settingsFeedback = q<HTMLElement>("#settings-feedback");
const setAutoIntercept = q<HTMLInputElement>("#set-auto-intercept");
const setMinSize     = q<HTMLInputElement>("#set-min-size");
const setNotif       = q<HTMLInputElement>("#set-notifications");
const targetSelect   = q<HTMLSelectElement>("#target-select");
const targetList     = q<HTMLElement>("#target-list");
const targetName     = q<HTMLInputElement>("#target-name");
const targetEndpoint = q<HTMLInputElement>("#target-endpoint");
const targetToken    = q<HTMLInputElement>("#target-token");
const targetAddBtn   = q<HTMLButtonElement>("#target-add-btn");
const targetResult   = q<HTMLElement>("#target-result");

function q<T extends Element>(sel: string): T {
  return document.querySelector<T>(sel)!;
}

// ──Tabs ──────────────────────────────────────────────────────────────────

const tabButtons = Array.from(document.querySelectorAll<HTMLButtonElement>(".tab-btn"));

function activateTab(btn: HTMLButtonElement, moveFocus = false) {
  for (const tab of tabButtons) {
    const active = tab === btn;
    tab.classList.toggle("tab-active", active);
    tab.setAttribute("aria-selected", String(active));
    tab.tabIndex = active ? 0 : -1;
  }
  document.querySelectorAll<HTMLElement>(".tab-panel").forEach((panel) => {
    panel.classList.toggle("hidden", panel.id !== `tab-${btn.dataset.tab}`);
  });
  if (moveFocus) btn.focus();
  if (btn.dataset.tab === "tasks") void loadTasks();
}

for (const btn of tabButtons) {
  btn.addEventListener("click", () => activateTab(btn));
}

document.querySelector<HTMLElement>('[role="tablist"]')?.addEventListener("keydown", (event) => {
  const index = tabButtons.findIndex((tab) => tab === document.activeElement);
  if (index < 0) return;

  let nextIndex: number | undefined;
  switch (event.key) {
    case "ArrowRight":
      nextIndex = (index + 1) % tabButtons.length;
      break;
    case "ArrowLeft":
      nextIndex = (index - 1 + tabButtons.length) % tabButtons.length;
      break;
    case "Home":
      nextIndex = 0;
      break;
    case "End":
      nextIndex = tabButtons.length - 1;
      break;
    default:
      return;
  }

  event.preventDefault();
  activateTab(tabButtons[nextIndex], true);
});

// ──Status ────────────────────────────────────────────────────────────────

function setStatus(state: "checking" | "connected" | "disconnected", label?: string) {
  statusBadge.className = `status-chip status-${state}`;
  const detail = label ?? {
    checking: "Checking target…",
    connected: "Connected",
    disconnected: "Could not reach the selected target.",
  }[state];
  statusText.textContent = state === "checking"
    ? "Checking"
    : state === "connected"
      ? "Connected"
      : detail.toLowerCase().includes("incompatible")
        ? "Incompatible"
        : "Offline";
  statusBadge.title = detail;
  statusBadge.setAttribute("aria-label", `Target status: ${detail}`);
}

// ──Result banner ─────────────────────────────────────────────────────────

function showResult(kind: "success" | "error", msg: string) {
  resultBanner.textContent = msg;
  resultBanner.className = `banner banner-${kind}`;
}
function clearResult() {
  resultBanner.className = "banner hidden";
  resultBanner.textContent = "";
}

// ──URL / Add tab ─────────────────────────────────────────────────────────

function validateUrl(url: string): string | null {
  if (!url.trim()) return "Enter a download URL.";
  if (!isHttpUrl(url)) return "Use an HTTP or HTTPS URL.";
  if (hasEmbeddedCredentials(url)) return "Remove the username and password from the URL.";
  return null;
}

function updateSubmit() {
  const invalid = validateUrl(urlInput.value.trim()) !== null;
  submitBtn.disabled = invalid;
  fetchFormatsBtn.disabled = invalid;
}

interface MediaInfo {
  title: string;
  formats: MediaFormat[];
}

let availableFormats: MediaFormat[] = [];

urlInput.addEventListener("input", () => {
  clearResult();
  availableFormats = [];
  qualityPanel.classList.add("hidden");
  updateSubmit();
});
urlInput.addEventListener("keydown", (e) => { if (e.key === "Enter" && !submitBtn.disabled) void submit(); });

useTabBtn.addEventListener("click", () => void fillTab());
fetchFormatsBtn.addEventListener("click", () => void fetchVideoFormats());
detectedMediaBtn.addEventListener("click", () => void chooseDetectedMediaQuality());
scanPageBtn.addEventListener("click", () => {
  document.querySelector<HTMLButtonElement>('[data-tab="resources"]')?.click();
  void scanPage();
});
downloadAllFormatsBtn.addEventListener("click", () => void downloadFormats(availableFormats));

async function fillTab(): Promise<boolean> {
  try {
    const [tab] = await browserApi.tabs.query({ active: true, currentWindow: true });
    if (tab?.url && isHttpUrl(tab.url) && !hasEmbeddedCredentials(tab.url)) {
      urlInput.value = tab.url; clearResult(); updateSubmit();
      return true;
    } else {
      showResult("error", "The current page does not have an HTTP or HTTPS URL.");
    }
  } catch { showResult("error", "Could not read the current page URL."); }
  return false;
}

async function refreshDetectedMedia() {
  try {
    const [tab] = await browserApi.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id || !tab.url || !isHttpUrl(tab.url) || hasEmbeddedCredentials(tab.url)) return;
    const streams = await sendRuntimeMessage<NetworkStream[]>({
      type: "get_media_for_tab",
      tabId: tab.id,
    });
    const count = Array.isArray(streams) ? streams.length : 0;
    if (count === 0) return;
    detectedMediaText.textContent =
      `Detected ${count} media stream${count === 1 ? "" : "s"} on this page.`;
    detectedMedia.classList.remove("hidden");
  } catch (error) {
    console.error("Could not check for detected media", error);
  }
}

async function chooseDetectedMediaQuality() {
  if (!await fillTab()) return;
  await fetchVideoFormats();
}

submitBtn.addEventListener("click", () => void submit());

async function submit() {
  const url = urlInput.value.trim();
  const err = validateUrl(url);
  if (err) { showResult("error", err); return; }
  clearResult();
  submitBtn.disabled = true;
  btnText.textContent = "Sending…";
  try {
    const resp = await sendRuntimeMessage<BrowserResponse>({ type: "add_download", url });
    if (isError(resp)) {
      showResult("error", userMessageForCode(resp.error.code));
    } else {
      showResult("success", "Download added to FetchX");
      urlInput.value = "";
      updateSubmit();
    }
  } catch (e) {
    showResult("error", e instanceof NativeHostError ? e.message : "Could not reach FetchX.");
  } finally {
    btnText.textContent = "Queue in FetchX";
    updateSubmit();
  }
}

async function fetchVideoFormats() {
  const url = urlInput.value.trim();
  const err = validateUrl(url);
  if (err) { showResult("error", err); return; }
  fetchFormatsBtn.disabled = true;
  fetchFormatsBtn.textContent = "Finding qualities…";
  clearResult();
  try {
    const target = await selectedRpcTarget();
    if (target.kind !== "local") {
      throw new Error("Video quality selection is currently available for This PC only.");
    }
    const response = await callTargetRpc(target, {
      jsonrpc: "2.0",
      id: crypto.randomUUID(),
      method: "media.extractFormats",
      params: { url },
    });
    const rpcResponse = getRpcResponse(response);
    if ("error" in rpcResponse) {
      throw new Error(rpcErrorMessage(rpcResponse) ?? "Could not fetch video qualities.");
    }
    const info = parseMediaInfo(rpcResponse.result);
    availableFormats = info.formats;
    qualityTitle.textContent = info.title || "Available formats";
    renderVideoFormats();
    qualityPanel.classList.remove("hidden");
    if (availableFormats.length === 0) {
      showResult("error", "No downloadable video qualities were found.");
    } else {
      qualityPanel.scrollIntoView({ block: "nearest" });
    }
  } catch (error) {
    showResult("error", error instanceof Error ? error.message : "Could not fetch video qualities.");
  } finally {
    fetchFormatsBtn.textContent = "Fetch video qualities";
    updateSubmit();
  }
}

function renderVideoFormats() {
  qualityList.replaceChildren();
  availableFormats.forEach((format) => {
    const row = document.createElement("div");
    row.className = "quality-item";

    const copy = document.createElement("div");
    copy.className = "quality-copy";

    const label = document.createElement("span");
    label.className = "quality-label";
    label.textContent = qualityLabelForFormat(format);

    const extension = format.ext.trim().toUpperCase() || "File";
    const details = document.createElement("span");
    details.className = "quality-detail";
    details.textContent = isVideoOnlyFormat(format)
      ? `${extension} · best available audio`
      : extension;

    const download = document.createElement("button");
    download.type = "button";
    download.className = "btn-text";
    download.textContent = "Download";
    download.setAttribute("aria-label", `Download ${label.textContent} ${extension} format`);
    download.addEventListener("click", () => void downloadFormats([format]));
    copy.append(label, details);
    row.append(copy, download);
    qualityList.append(row);
  });
  downloadAllFormatsBtn.disabled = availableFormats.length === 0;
}

async function downloadFormats(formats: MediaFormat[]) {
  if (!formats.length) return;
  const url = urlInput.value.trim();
  const err = validateUrl(url);
  if (err) { showResult("error", err); return; }
  downloadAllFormatsBtn.disabled = true;
  for (const button of Array.from(qualityList.querySelectorAll<HTMLButtonElement>("button"))) {
    button.disabled = true;
  }
  let added = 0;
  let failed = 0;
  try {
    const target = await selectedRpcTarget();
    if (target.kind !== "local") {
      throw new Error("Video quality selection is currently available for This PC only.");
    }
    for (const format of formats) {
      const response = await callTargetRpc(target, {
        jsonrpc: "2.0",
        id: crypto.randomUUID(),
        method: "media.addFormat",
        params: { url, format_id: formatIdForDownload(format), extension: format.ext },
      });
      const rpcResponse = getRpcResponse(response);
      if ("error" in rpcResponse) {
        failed++;
      } else {
        added++;
      }
    }
    const message = failed === 0
      ? `Added ${added} format${added === 1 ? "" : "s"} to FetchX`
      : `${added} added, ${failed} failed. Check yt-dlp in FetchX settings.`;
    showResult(failed === 0 ? "success" : "error", message);
  } catch (error) {
    showResult("error", error instanceof Error ? error.message : "Could not add the selected formats.");
  } finally {
    downloadAllFormatsBtn.disabled = availableFormats.length === 0;
    for (const button of Array.from(qualityList.querySelectorAll<HTMLButtonElement>("button"))) {
      button.disabled = false;
    }
  }
}

function rpcErrorMessage(response: Record<string, unknown>): string | undefined {
  const error = response.error;
  if (typeof error !== "object" || error === null) return undefined;
  const message = (error as Record<string, unknown>).message;
  return typeof message === "string" ? message : undefined;
}

function getRpcResponse(response: BrowserResponse): Record<string, unknown> {
  if (isError(response)) {
    throw new Error(userMessageForCode(response.error.code));
  }
  if (!("rpc_response" in response) || typeof response.rpc_response !== "object"
    || response.rpc_response === null) {
    throw new Error("FetchX returned an invalid media response.");
  }
  const rpcResponse = response.rpc_response;
  if (rpcResponse.jsonrpc !== "2.0") {
    throw new Error("FetchX returned an invalid media response.");
  }
  return rpcResponse;
}

function parseMediaInfo(value: unknown): MediaInfo {
  if (typeof value !== "object" || value === null) {
    throw new Error("FetchX returned invalid video qualities.");
  }
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.title !== "string" || !Array.isArray(candidate.formats)) {
    throw new Error("FetchX returned invalid video qualities.");
  }
  const formats = candidate.formats.filter((format): format is MediaFormat => {
    if (typeof format !== "object" || format === null) return false;
    const record = format as Record<string, unknown>;
    const hasValidCodec = (value: unknown) =>
      value === undefined || value === null || typeof value === "string";
    return typeof record.format_id === "string"
      && typeof record.label === "string"
      && typeof record.ext === "string"
      && hasValidCodec(record.video_codec)
      && hasValidCodec(record.audio_codec);
  });
  return { title: candidate.title, formats };
}

// ──Tasks tab ─────────────────────────────────────────────────────────────

const STATUS_CLASS: Record<string, string> = {
  downloading: "downloading",
  metadata_acquiring: "downloading",
  recovering: "downloading",
  seeding: "downloading",
  completed: "completed",
  failed: "failed",
  queued: "queued",
  preparing: "downloading",
  paused: "paused",
  cancelled: "cancelled",
};

function fmtBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 ** 2) return `${(b/1024).toFixed(1)} KB`;
  if (b < 1024 ** 3) return `${(b/1024**2).toFixed(1)} MB`;
  return `${(b/1024**3).toFixed(2)} GB`;
}

function fmtSpeed(b: number | null): string {
  if (!b) return "";
  return `${fmtBytes(b)}/s`;
}

interface DL {
  id: string;
  filename: string;
  status: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percentage_basis_points: number | null;
  speed_bytes_per_second: number | null;
}

interface TaskRefreshResponse {
  ok: boolean;
  downloads: DL[];
}

function makeEmptyState(title: string, description?: string): HTMLDivElement {
  const div = document.createElement("div");
  div.className = "empty-state";
  div.setAttribute("role", "status");
  const heading = document.createElement("p");
  heading.className = "empty-title";
  heading.textContent = title;
  div.append(heading);
  if (description) {
    const detail = document.createElement("p");
    detail.className = "empty-description";
    detail.textContent = description;
    div.append(detail);
  }
  return div;
}

function renderTasks(downloads: DL[]) {
  taskList.replaceChildren();
  if (!downloads.length) {
    taskList.append(makeEmptyState(
      "Queue is empty",
      "Downloads sent to the selected target appear here.",
    ));
    return;
  }
  for (const d of downloads) {
    const pct = d.percentage_basis_points != null
      ? Math.min(100, Math.max(0, Math.round(d.percentage_basis_points / 100)))
      : null;
    const meta = d.status.replaceAll("_", " ");
    const statusClass = STATUS_CLASS[d.status] ?? "queued";
    const speed = fmtSpeed(d.speed_bytes_per_second);
    const sizeInfo = [fmtBytes(d.downloaded_bytes), pct != null ? `${pct}%` : ""].filter(Boolean).join(" · ");

    const item = document.createElement("div");
    item.className = "task-item";
    item.dataset.status = statusClass;

    const header = document.createElement("div");
    header.className = "task-header";

    const nameEl = document.createElement("div");
    nameEl.className = "task-name";
    nameEl.title = d.filename;
    nameEl.textContent = d.filename;

    const statusEl = document.createElement("span");
    statusEl.className = `task-status task-status-${statusClass}`;
    statusEl.textContent = meta;

    header.append(nameEl, statusEl);

    const body = document.createElement("div");
    body.className = "task-body";

    const metaEl = document.createElement("div");
    metaEl.className = "task-meta";
    const sizeSpan = document.createElement("span");
    sizeSpan.textContent = sizeInfo;
    const speedSpan = document.createElement("span");
    speedSpan.textContent = speed;
    metaEl.append(sizeSpan);
    if (speed) metaEl.append(speedSpan);
    body.append(metaEl);

    if (pct != null && d.status === "downloading") {
      const prog = document.createElement("progress");
      prog.className = "task-progress";
      prog.value = pct;
      prog.max = 100;
      prog.setAttribute("aria-label", `Progress for ${d.filename}`);
      body.append(prog);
    }

    item.append(header, body);
    taskList.append(item);
  }
}

async function loadTasks(showLoading = true) {
  taskFeedback.classList.add("hidden");
  taskFeedback.textContent = "";
  taskList.setAttribute("aria-busy", "true");
  if (showLoading) taskList.replaceChildren(makeEmptyState("Loading queue…"));
  try {
    const result = await sendRuntimeMessage<TaskRefreshResponse>({ type: "refresh_tasks" });
    if (typeof result?.ok !== "boolean" || !Array.isArray(result.downloads)) {
      throw new Error("Invalid task refresh response");
    }
    if (!result.ok && result.downloads.length === 0 && showLoading) {
      taskList.replaceChildren(makeEmptyState(
        "Couldn’t reach the selected target",
        "Check the connection, then refresh the queue.",
      ));
    } else {
      renderTasks(result.downloads);
      if (!result.ok) {
        taskFeedback.textContent = "Couldn’t refresh. Showing the last available downloads.";
        taskFeedback.className = "banner banner-error";
        taskFeedback.setAttribute("role", "alert");
      }
    }
  } catch {
    if (showLoading) {
      taskList.replaceChildren(makeEmptyState(
        "Couldn’t reach the selected target",
        "Check the connection, then refresh the queue.",
      ));
    } else {
      taskFeedback.textContent = "Couldn’t refresh. Showing the list already loaded.";
      taskFeedback.className = "banner banner-error";
      taskFeedback.setAttribute("role", "alert");
    }
  } finally {
    taskList.removeAttribute("aria-busy");
  }
}

refreshBtn.addEventListener("click", () => void refreshTasks());

async function refreshTasks() {
  refreshBtn.disabled = true;
  refreshBtn.textContent = "Refreshing…";
  try {
    await loadTasks(false);
  } finally {
    refreshBtn.disabled = false;
    refreshBtn.textContent = "Refresh";
    taskList.removeAttribute("aria-busy");
  }
}

// ──Resources tab ─────────────────────────────────────────────────────────

interface Resource {
  url: string;
  type: string;
  label: string;
  context?: MediaRequestContext;
}

let currentResources: Resource[] = [];
let currentFilter = "all";
const selectedUrls = new Set<string>();

document.querySelectorAll<HTMLButtonElement>(".filter-pill").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll<HTMLButtonElement>(".filter-pill").forEach((b) => {
      b.classList.remove("active");
      b.setAttribute("aria-pressed", "false");
    });
    btn.classList.add("active");
    btn.setAttribute("aria-pressed", "true");
    currentFilter = btn.dataset.filter ?? "all";
    renderResources();
  });
});

scanBtn.addEventListener("click", () => void scanPage());

async function scanPage() {
  scanBtn.querySelector("span:last-child")!.textContent = "Scanning…";
  scanBtn.disabled = true;
  scanFeedback.textContent = "";
  scanFeedback.className = "banner hidden";
  scanFeedback.setAttribute("role", "status");
  scanFeedback.setAttribute("aria-live", "polite");
  try {
    const [tab] = await browserApi.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id) throw new Error("No active tab");

    // Run DOM scan (content script) + network media query (background) in parallel
    const [domResults, networkMedia] = await Promise.all([
      browserApi.tabs.sendMessage(tab.id, { type: "scan_resources" }) as Promise<Resource[]>,
      sendRuntimeMessage<NetworkStream[]>({ type: "get_media_for_tab", tabId: tab.id }),
    ]);

    const domResources: Resource[] = Array.isArray(domResults) ? domResults : [];
    const networkResources: Resource[] = (Array.isArray(networkMedia) ? networkMedia : [])
      .map((stream) => streamToResource(stream, tab.url ?? ""));
    const networkByUrl = new Map(networkResources.map((resource) => [resource.url, resource]));
    const seen = new Set(domResources.map((r) => r.url));
    const merged = [
      ...domResources.map((resource) => ({
        ...resource,
        context: networkByUrl.get(resource.url)?.context,
      })),
      ...networkResources.filter((resource) => !seen.has(resource.url)),
    ];

    currentResources = merged;
    selectedUrls.clear();
    if (merged.length === 0) {
      scanTitle.textContent = "No downloadable items found";
      scanDescription.textContent = "Try another page or wait for page media to load.";
      scanEmpty.classList.remove("hidden");
      resourceFilters.classList.add("hidden");
      resourceList.replaceChildren();
      resourceList.classList.add("hidden");
      updateSelectionUI();
      return;
    }

    scanTitle.textContent = "Find files and media";
    scanDescription.textContent = "Scan this page for links and detected streams.";
    scanEmpty.classList.add("hidden");
    resourceFilters.classList.remove("hidden");
    resourceList.classList.remove("hidden");
    renderResources();
  } catch {
    scanFeedback.textContent = "Could not scan this page. Reload it and try again.";
    scanFeedback.className = "banner banner-error";
    scanFeedback.setAttribute("role", "alert");
  } finally {
    scanBtn.querySelector("span:last-child")!.textContent = "Scan page";
    scanBtn.disabled = false;
  }
}

interface NetworkStream {
  kind: string;
  url: string;
  pageUrl: string;
  headers: Record<string, string>;
  suggestedFilename: string;
  mimeType: string | null;
  contentLength: number | null;
}

function streamToResource(s: NetworkStream, pageUrl: string): Resource {
  return {
    url: s.url,
    type: s.kind === "audio" ? "audio" : "video",
    label: s.suggestedFilename || s.url.split("/").pop() || s.url.slice(0, 60),
    context: downloadContextForStream(s, pageUrl),
  };
}

function renderResources() {
  const filtered = currentFilter === "all"
    ? currentResources
    : currentResources.filter((r) => r.type === currentFilter);

  resourceList.replaceChildren();

  if (!filtered.length) {
    const labels: Record<string, string> = {
      all: "resources",
      video: "videos",
      audio: "audio",
      image: "images",
      file: "files",
    };
    resourceList.append(makeEmptyState(
      `No ${labels[currentFilter] ?? "resources"} found`,
      "Choose another filter or scan this page again.",
    ));
    updateSelectionUI();
    return;
  }

  for (const r of filtered) {
    const type = ["video", "audio", "image", "file"].includes(r.type) ? r.type : "file";
    const isSelected = selectedUrls.has(r.url);

    const label = document.createElement("label");
    label.className = `resource-item${isSelected ? " selected" : ""}`;
    label.dataset.url = r.url;

    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.checked = isSelected;
    cb.dataset.url = r.url;
    cb.addEventListener("change", () => {
      cb.checked ? selectedUrls.add(r.url) : selectedUrls.delete(r.url);
      label.classList.toggle("selected", cb.checked);
      updateSelectionUI();
    });

    const typeSpan = document.createElement("span");
    typeSpan.className = `resource-type resource-type-${type}`;
    typeSpan.textContent = type;

    const nameSpan = document.createElement("span");
    nameSpan.className = "resource-name";
    nameSpan.title = r.url;
    nameSpan.textContent = r.label;

    const originSpan = document.createElement("span");
    originSpan.className = "resource-origin";
    try {
      originSpan.textContent = new URL(r.url).hostname;
    } catch {
      originSpan.textContent = r.url;
    }

    const copy = document.createElement("span");
    copy.className = "resource-copy";
    copy.append(nameSpan, originSpan);
    label.append(cb, typeSpan, copy);
    resourceList.append(label);
  }

  updateSelectionUI();
}

function updateSelectionUI() {
  const n = selectedUrls.size;
  selectedCount.textContent = `${n} selected`;
  dlSelectedBtn.disabled = n === 0;
  resActions.classList.toggle("hidden", currentResources.length === 0);
}

dlSelectedBtn.addEventListener("click", () => void downloadSelected());

async function downloadSelected() {
  if (!selectedUrls.size) return;
  dlSelectedBtn.disabled = true;
  dlSelectedBtn.querySelector("span:last-child")!.textContent = "Sending…";
  try {
    const downloads = currentResources
      .filter((resource) => selectedUrls.has(resource.url))
      .map(({ url, context }) => context ? { url, context } : { url });
    const response = await sendRuntimeMessage<unknown>({
      type: "add_batch",
      downloads,
    });
    const result = parseBatchResult(response, downloads.length);
    if (!result) throw new Error("Invalid batch result");

    if (result.failed === 0) {
      selectedUrls.clear();
      renderResources();
      showResourceFeedback(
        "success",
        `Added ${result.added} download${result.added === 1 ? "" : "s"}. Check Queue for progress.`,
      );
    } else if (result.added === 0) {
      showResourceFeedback(
        "error",
        `Could not confirm any of ${result.failed} downloads. Check Queue before retrying; your selection is kept.`,
      );
    } else {
      selectedUrls.clear();
      renderResources();
      showResourceFeedback(
        "error",
        `${result.added} confirmed, ${result.failed} not confirmed. Check Queue before retrying.`,
      );
    }
  } catch {
    showResourceFeedback(
      "error",
      "Could not confirm the batch result. Check Queue before retrying to avoid duplicate downloads.",
    );
  } finally {
    dlSelectedBtn.querySelector("span:last-child")!.textContent = "Queue selected";
    updateSelectionUI();
  }
}

function showResourceFeedback(kind: "success" | "error", message: string) {
  scanFeedback.textContent = message;
  scanFeedback.className = `banner banner-${kind}`;
  scanFeedback.setAttribute("role", kind === "error" ? "alert" : "status");
  scanFeedback.setAttribute("aria-live", kind === "error" ? "assertive" : "polite");
}

// ──Settings ──────────────────────────────────────────────────────────────

settingsBtn.addEventListener("click", () => {
  settingsPanel.classList.remove("hidden");
  settingsClose.focus();
  void loadSettings();
});
settingsClose.addEventListener("click", closeSettings);
settingsPanel.addEventListener("click", (event) => {
  if (event.target === settingsPanel) closeSettings();
});

function closeSettings() {
  settingsPanel.classList.add("hidden");
  settingsBtn.focus();
}

settingsPanel.addEventListener("keydown", (event: KeyboardEvent) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closeSettings();
    return;
  }
  if (event.key !== "Tab") return;

  const focusable = Array.from(settingsPanel.querySelectorAll<HTMLElement>(
    'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href], [tabindex]:not([tabindex="-1"])',
  )).filter((element) => !element.closest(".hidden"));
  if (!focusable.length) return;

  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
});

targetSelect.addEventListener("change", () => void selectTarget(targetSelect.value));
targetAddBtn.addEventListener("click", () => void addRemoteTarget());

let settingsReady = false;

async function loadSettings() {
  settingsReady = false;
  settingsSave.disabled = true;
  settingsSave.textContent = "Loading…";
  showSettingsFeedback("Loading settings…");
  try {
    const s = await sendRuntimeMessage<ExtensionSettings>({ type: "get_settings" });
    setAutoIntercept.checked = s.autoIntercept;
    setMinSize.value = String(s.minSizeMb);
    setNotif.checked = s.showNotifications;
    await loadTargets();
    await loadRules();
    settingsReady = true;
    clearSettingsFeedback();
  } catch {
    showSettingsFeedback(
      "Could not load extension settings. Try again.",
      "error",
    );
  } finally {
    settingsSave.disabled = false;
    settingsSave.textContent = settingsReady ? "Save" : "Retry";
  }
}

settingsSave.addEventListener("click", () => {
  if (settingsReady) void saveSettings();
  else void loadSettings();
});

async function saveSettings() {
  if (!settingsReady) return;
  const settings: Partial<ExtensionSettings> = {
    autoIntercept: setAutoIntercept.checked,
    minSizeMb: Number(setMinSize.value) || 0,
    showNotifications: setNotif.checked,
  };
  settingsSave.disabled = true;
  settingsSave.textContent = "Saving…";
  showSettingsFeedback("Saving settings…");
  try {
    await sendRuntimeMessage<unknown>({ type: "save_settings", settings });
    clearSettingsFeedback();
    closeSettings();
  } catch {
    showSettingsFeedback(
      "Could not save extension settings. Try again.",
      "error",
    );
  } finally {
    if (!settingsPanel.classList.contains("hidden")) {
      settingsSave.disabled = false;
      settingsSave.textContent = "Save";
    }
  }
}

function showSettingsFeedback(message: string, kind: "status" | "error" = "status") {
  settingsFeedback.textContent = message;
  settingsFeedback.className = kind === "error"
    ? "banner banner-error settings-feedback"
    : "banner settings-feedback";
  settingsFeedback.setAttribute("role", kind === "error" ? "alert" : "status");
  settingsFeedback.setAttribute("aria-live", kind === "error" ? "assertive" : "polite");
}

function clearSettingsFeedback() {
  settingsFeedback.textContent = "";
  settingsFeedback.className = "banner settings-feedback hidden";
}

const LOCAL_TARGET: BrowserTarget = {
  id: "local-windows",
  name: "This PC",
  kind: "local",
};

async function loadTargets() {
  const stored = await browserApi.storage.local.get(["browserTargets", "selectedTargetId"]);
  const remoteTargets = Array.isArray(stored.browserTargets)
    ? stored.browserTargets.filter(isBrowserTarget)
    : [];
  const targets = [LOCAL_TARGET, ...remoteTargets.filter((target) => target.kind === "remote")];
  const selectedId = typeof stored.selectedTargetId === "string"
    && targets.some((target) => target.id === stored.selectedTargetId)
    ? stored.selectedTargetId
    : LOCAL_TARGET.id;

  targetSelect.replaceChildren();
  for (const target of targets) {
    const option = document.createElement("option");
    option.value = target.id;
    option.textContent = target.name;
    targetSelect.append(option);
  }
  targetSelect.value = selectedId;

  targetList.replaceChildren();
  for (const target of remoteTargets) {
    const row = document.createElement("div");
    row.className = "target-card";
    const label = document.createElement("span");
    label.className = "target-name-ep";
    label.textContent = `${target.name} · ${target.endpoint}`;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "btn-remove";
    remove.textContent = "Remove";
    remove.addEventListener("click", () => void removeTarget(target));
    row.append(label, remove);
    targetList.append(row);
  }
}

async function selectTarget(targetId: string) {
  await browserApi.storage.local.set({ selectedTargetId: targetId });
  setStatus("checking", "Checking target…");
  await checkConnection();
  void sendRuntimeMessage<unknown>({ type: "target_changed" });
}

async function addRemoteTarget() {
  const name = targetName.value.trim();
  const endpoint = validateRemoteEndpoint(targetEndpoint.value.trim());
  const token = targetToken.value;
  if (!name || !endpoint || !token) {
    showTargetResult("error", "Enter a name, HTTPS server origin, and bearer token.");
    return;
  }
  targetAddBtn.disabled = true;
  showTargetResult("success", "Saving credential securely…");
  const credentialId = crypto.randomUUID();
  let credentialStored = false;
  try {
    const stored = await storeTargetCredential(credentialId, endpoint, token);
    targetToken.value = "";
    if (!stored.ok) throw new Error(userMessageForCode(stored.error.code));
    credentialStored = true;
    const target: BrowserTarget = {
      id: credentialId,
      name,
      kind: "remote",
      endpoint,
      credential_id: credentialId,
    };
    const current = await browserApi.storage.local.get("browserTargets");
    const targets = Array.isArray(current.browserTargets)
      ? current.browserTargets.filter(isBrowserTarget).filter((entry) => entry.kind === "remote")
      : [];
    await browserApi.storage.local.set({
      browserTargets: [...targets, target],
      selectedTargetId: target.id,
    });
    targetName.value = "";
    targetEndpoint.value = "";
    await loadTargets();
    showTargetResult("success", "Target added. The token is stored by Windows, not in extension storage.");
    await checkConnection();
  } catch (error) {
    if (credentialStored) {
      await deleteTargetCredential(credentialId, endpoint);
    }
    showTargetResult(
      "error",
      error instanceof Error ? error.message : "Could not save this target.",
    );
  } finally {
    targetToken.value = "";
    targetAddBtn.disabled = false;
  }
}

async function removeTarget(target: BrowserTarget) {
  if (target.kind !== "remote") return;
  try {
    const deleted = await deleteTargetCredential(target.credential_id, target.endpoint);
    if (!deleted.ok) {
      showTargetResult("error", userMessageForCode(deleted.error.code));
      return;
    }
    const current = await browserApi.storage.local.get(["browserTargets", "selectedTargetId"]);
    const targets = Array.isArray(current.browserTargets)
      ? current.browserTargets.filter(isBrowserTarget).filter((entry) => entry.id !== target.id)
      : [];
    await browserApi.storage.local.set({
      browserTargets: targets,
      selectedTargetId: current.selectedTargetId === target.id
        ? LOCAL_TARGET.id
        : current.selectedTargetId,
    });
    await loadTargets();
    await checkConnection();
  } catch (error) {
    showTargetResult(
      "error",
      error instanceof Error ? error.message : "Could not remove this target.",
    );
  }
}

async function selectedRpcTarget(): Promise<RpcTarget> {
  const stored = await browserApi.storage.local.get(["browserTargets", "selectedTargetId"]);
  const targets = Array.isArray(stored.browserTargets)
    ? stored.browserTargets.filter(isBrowserTarget)
    : [];
  const target = targets.find((entry) => entry.id === stored.selectedTargetId) ?? LOCAL_TARGET;
  if (target.kind === "local") return { kind: "local" };
  return {
    kind: "remote",
    endpoint: target.endpoint,
    credential_id: target.credential_id,
  };
}

async function checkConnection() {
  try {
    const request: RpcRequest = {
      jsonrpc: "2.0",
      id: crypto.randomUUID(),
      method: "system.discover",
    };
    const response = await callTargetRpc(await selectedRpcTarget(), request);
    if (!response.ok || !("rpc_response" in response)) {
      if (response.ok) {
        setStatus("disconnected", "Target returned an invalid RPC response.");
        return;
      }
      setStatus("disconnected", userMessageForCode(response.error.code));
      return;
    }
    const rpcResponse = response.rpc_response;
    if ("error" in rpcResponse) {
      setStatus("disconnected", "Target rejected the RPC request.");
      return;
    }
    const result = rpcResponse.result as { protocol_version?: unknown } | undefined;
    if (result?.protocol_version !== "fetchx.rpc.v1") {
      setStatus("disconnected", "Incompatible FetchX RPC server");
      return;
    }
    setStatus("connected", "Connected · fetchx.rpc.v1");
  } catch (error) {
    setStatus(
      "disconnected",
      error instanceof NativeHostError ? error.message : "Could not reach the selected target.",
    );
  }
}

function validateRemoteEndpoint(value: string): string | null {
  try {
    const url = new URL(value);
    if (url.protocol !== "https:" || url.username || url.password
      || (url.pathname !== "/" && url.pathname !== "")
      || url.search || url.hash) return null;
    return url.origin;
  } catch {
    return null;
  }
}

function isBrowserTarget(
  value: unknown,
): value is Extract<BrowserTarget, { kind: "remote" }> {
  if (typeof value !== "object" || value === null) return false;
  const target = value as Record<string, unknown>;
  return typeof target.id === "string"
    && typeof target.name === "string"
    && target.kind === "remote"
    && typeof target.endpoint === "string"
    && typeof target.credential_id === "string";
}

function showTargetResult(kind: "success" | "error", message: string) {
  targetResult.textContent = message;
  targetResult.className = `banner banner-${kind}`;
}

// ──Helpers ───────────────────────────────────────────────────────────────

// ──Rules ─────────────────────────────────────────────────────────────────

let currentRules: InterceptRule[] = [];

const rulesList = q<HTMLElement>("#rules-list");
const ruleAddForm = q<HTMLElement>("#rule-add-form");
const addRuleBtn = q<HTMLButtonElement>("#add-rule-btn");
const ruleFormCancel = q<HTMLButtonElement>("#rule-form-cancel");
const ruleFormSave = q<HTMLButtonElement>("#rule-form-save");
const ruleNameInput = q<HTMLInputElement>("#rule-name");
const ruleMatchType = q<HTMLSelectElement>("#rule-match-type");
const ruleMatchValue = q<HTMLInputElement>("#rule-match-value");
const ruleActionSelect = q<HTMLSelectElement>("#rule-action");

function matchSummary(rule: InterceptRule): string {
  switch (rule.match.kind) {
    case "domain": return `Domain: ${rule.match.domain}`;
    case "url_pattern": return `Pattern: ${rule.match.pattern}`;
    case "file_extension": return `Ext: .${rule.match.ext}`;
  }
}

function renderRules() {
  rulesList.replaceChildren();
  if (!currentRules.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state";
    const p = document.createElement("p");
    p.textContent = "No rules yet. Add one to override auto-intercept behaviour.";
    empty.append(p);
    rulesList.append(empty);
    return;
  }
  for (const rule of currentRules) {
    const item = document.createElement("div");
    item.className = "rule-item";

    const info = document.createElement("div");
    info.className = "rule-item-info";

    const name = document.createElement("span");
    name.className = "rule-item-name";
    name.textContent = rule.name;

    const summary = document.createElement("span");
    summary.className = "rule-item-summary";
    summary.textContent = `${matchSummary(rule)} · ${rule.action === "always_intercept" ? "Always intercept" : "Never intercept"}`;

    info.append(name, summary);

    const actions = document.createElement("div");
    actions.className = "rule-item-actions";

    const toggle = document.createElement("input");
    toggle.type = "checkbox";
    toggle.className = "toggle";
    toggle.checked = rule.enabled;
    toggle.setAttribute("aria-label", `Enable rule ${rule.name}`);
    toggle.addEventListener("change", () => void toggleRule(rule.id, toggle.checked));

    const del = document.createElement("button");
    del.type = "button";
    del.className = "btn-text rule-delete-btn";
    del.textContent = "Delete";
    del.setAttribute("aria-label", `Delete rule ${rule.name}`);
    del.addEventListener("click", () => void deleteRule(rule.id));

    actions.append(toggle, del);
    item.append(info, actions);
    rulesList.append(item);
  }
}

async function loadRules() {
  currentRules = await sendRuntimeMessage<InterceptRule[]>({ type: "get_intercept_rules" });
  if (!Array.isArray(currentRules)) currentRules = [];
  renderRules();
}

async function saveRules() {
  await sendRuntimeMessage<unknown>({ type: "set_intercept_rules", rules: currentRules });
}

async function toggleRule(id: string, enabled: boolean) {
  currentRules = currentRules.map((r) => r.id === id ? { ...r, enabled } : r);
  await saveRules();
}

async function deleteRule(id: string) {
  currentRules = currentRules.filter((r) => r.id !== id);
  await saveRules();
  renderRules();
}

addRuleBtn.addEventListener("click", () => {
  ruleAddForm.classList.remove("hidden");
  addRuleBtn.classList.add("hidden");
  ruleNameInput.value = "";
  ruleMatchType.value = "domain";
  ruleMatchValue.value = "";
  ruleActionSelect.value = "never_intercept";
  ruleNameInput.focus();
});

ruleFormCancel.addEventListener("click", () => {
  ruleAddForm.classList.add("hidden");
  addRuleBtn.classList.remove("hidden");
});

ruleFormSave.addEventListener("click", () => void saveNewRule());

async function saveNewRule() {
  const name = ruleNameInput.value.trim();
  const matchType = ruleMatchType.value as "domain" | "url_pattern" | "file_extension";
  const matchValue = ruleMatchValue.value.trim();
  const action = ruleActionSelect.value as "always_intercept" | "never_intercept";

  if (!name || !matchValue) return;

  let match: InterceptRule["match"];
  if (matchType === "domain") {
    match = { kind: "domain", domain: matchValue };
  } else if (matchType === "url_pattern") {
    match = { kind: "url_pattern", pattern: matchValue };
  } else {
    match = { kind: "file_extension", ext: matchValue.replace(/^\.+/, "") };
  }

  const rule: InterceptRule = {
    id: crypto.randomUUID(),
    enabled: true,
    name,
    match,
    action,
  };
  currentRules = [...currentRules, rule];
  await saveRules();
  renderRules();
  ruleAddForm.classList.add("hidden");
  addRuleBtn.classList.remove("hidden");
}

// ──Boot ──────────────────────────────────────────────────────────────────

async function init() {
  void fillTab();
  void refreshDetectedMedia();
  try {
    await loadTargets();
    await checkConnection();
  } catch {
    setStatus("disconnected", "Could not load FetchX target settings.");
  }
}

void init();
