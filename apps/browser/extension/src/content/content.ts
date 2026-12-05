/**
 * Content script — runs on every page.
 *
 * Responsibilities:
 * 1. Scan the DOM for video, audio, and downloadable links on request.
 * 2. Show an in-page quality picker when a video page is detected.
 */

import type {
  PageMediaMessage,
  PageVideoDownloadResponse,
  PageVideoFormatOption,
  PageVideoFormatsResponse,
  PageVideoPickerResponse,
} from "../shared/page-media";

interface ResourceItem {
  url: string;
  type: "video" | "audio" | "image" | "file";
  label: string;
}

function getExtension(url: string): string {
  try {
    const path = new URL(url).pathname;
    const ext = path.split(".").pop()?.toLowerCase() ?? "";
    return ext;
  } catch {
    return "";
  }
}

const VIDEO_EXTS = new Set(["mp4", "webm", "mkv", "avi", "mov", "flv", "m4v", "ts", "m3u8"]);
const AUDIO_EXTS = new Set(["mp3", "aac", "ogg", "flac", "wav", "m4a", "opus", "wma"]);
const IMAGE_EXTS = new Set(["jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "avif"]);
const FILE_EXTS  = new Set(["zip", "rar", "7z", "tar", "gz", "iso", "exe", "msi", "dmg",
                             "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
                             "apk", "deb", "rpm", "pkg"]);

function classifyUrl(url: string): ResourceItem["type"] | null {
  const ext = getExtension(url);
  if (VIDEO_EXTS.has(ext)) return "video";
  if (AUDIO_EXTS.has(ext)) return "audio";
  if (IMAGE_EXTS.has(ext)) return "image";
  if (FILE_EXTS.has(ext))  return "file";
  return null;
}

function labelFor(url: string): string {
  try {
    const u = new URL(url);
    const parts = u.pathname.split("/").filter(Boolean);
    return decodeURIComponent(parts[parts.length - 1] || u.hostname);
  } catch {
    return url.slice(0, 60);
  }
}

function isHttpUrl(url: string): boolean {
  try {
    const u = new URL(url);
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

function scanResources(): ResourceItem[] {
  const seen = new Set<string>();
  const results: ResourceItem[] = [];

  function add(url: string, forcedType?: ResourceItem["type"]) {
    if (!url || !isHttpUrl(url) || seen.has(url)) return;
    seen.add(url);
    const type = forcedType ?? classifyUrl(url);
    if (!type) return;
    results.push({ url, type, label: labelFor(url) });
  }

  // <video src> and <video><source src>
  document.querySelectorAll<HTMLVideoElement>("video[src]").forEach(v => add(v.src, "video"));
  document.querySelectorAll<HTMLSourceElement>("video source[src]").forEach(s => add(s.src, "video"));

  // <audio>
  document.querySelectorAll<HTMLAudioElement>("audio[src]").forEach(a => add(a.src, "audio"));
  document.querySelectorAll<HTMLSourceElement>("audio source[src]").forEach(s => add(s.src, "audio"));

  // <img> — only external, sized images (skip tiny icons)
  document.querySelectorAll<HTMLImageElement>("img[src]").forEach(img => {
    if (img.naturalWidth >= 100 && img.naturalHeight >= 100) add(img.src, "image");
  });

  // <a href> — only links with downloadable extensions
  document.querySelectorAll<HTMLAnchorElement>("a[href]").forEach(a => {
    const href = a.href;
    if (href && classifyUrl(href)) add(href);
  });

  // Sort: files and video first
  const order: Record<ResourceItem["type"], number> = { file: 0, video: 1, audio: 2, image: 3 };
  results.sort((a, b) => order[a.type] - order[b.type]);

  return results;
}

// Listen for messages from the popup / background
(typeof browser === "undefined" ? chrome.runtime : browser.runtime).onMessage.addListener(
  (message: unknown, _sender, sendResponse): boolean => {
    if (typeof message !== "object" || message === null) return false;
    const type = (message as { type?: string }).type;
    if (type === "scan_resources") {
      sendResponse(scanResources());
    } else if (type === "open_page_video_picker") {
      sendResponse(openPageVideoPicker());
    }
    return false;
  },
);

const WIDGET_STYLES = `
  :host {
    all: initial;
    box-sizing: border-box;
    display: block;
    position: fixed;
    top: 12px;
    left: 12px;
    z-index: 2147483647;
    max-width: calc(100vw - 24px);
    color-scheme: dark;
    font: 13px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  }
  *, *::before, *::after { box-sizing: border-box; }
  button {
    font: inherit;
    transition: transform 140ms cubic-bezier(0.23, 1, 0.32, 1), background-color 140ms ease;
  }
  #controls { display: flex; align-items: center; gap: 4px; width: max-content; max-width: 100%; }
  #trigger {
    display: flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    min-height: 26px;
    padding: 0 8px;
    border: 1px solid rgba(237, 237, 237, 0.18);
    border-radius: 999px;
    background: rgba(25, 25, 27, 0.6);
    color: #ededed;
    cursor: pointer;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.18);
    backdrop-filter: blur(14px) saturate(120%);
  }
  #brand { color: #e0b354; font-size: 11px; font-weight: 600; }
  #trigger-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 11px; }
  #dismiss {
    position: relative;
    display: grid;
    flex: 0 0 23px;
    width: 23px;
    height: 23px;
    place-items: center;
    padding: 0;
    border: 1px solid rgba(237, 237, 237, 0.12);
    border-radius: 50%;
    background: rgba(25, 25, 27, 0.58);
    color: #c6c6ca;
    cursor: pointer;
    backdrop-filter: blur(14px);
  }
  #dismiss::before, #dismiss::after, #close-panel::before, #close-panel::after {
    position: absolute;
    width: 10px;
    height: 1.5px;
    border-radius: 1px;
    background: currentColor;
    content: "";
  }
  #dismiss::before, #close-panel::before { transform: rotate(45deg); }
  #dismiss::after, #close-panel::after { transform: rotate(-45deg); }
  #dismiss:active, #close-panel:active, #trigger:active, .download:active, #download-all:active {
    transform: scale(0.97);
  }
  #panel {
    position: absolute;
    top: calc(100% + 7px);
    left: 0;
    display: flex;
    flex-direction: column;
    width: min(288px, calc(100vw - 24px));
    max-height: min(320px, calc(100vh - 24px));
    overflow: hidden;
    border: 1px solid rgba(237, 237, 237, 0.18);
    border-radius: 9px;
    background: rgba(25, 25, 27, 0.66);
    color: #ededed;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.24);
    backdrop-filter: blur(16px) saturate(120%);
  }
  #panel[hidden] { display: none; }
  #panel[data-side="above"] { top: auto; bottom: calc(100% + 7px); }
  #panel-header {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px;
    border-bottom: 1px solid rgba(237, 237, 237, 0.08);
  }
  #heading-copy { flex: 1; min-width: 0; }
  #title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; font-weight: 500; }
  #message { margin-top: 2px; color: #b7b7bc; font-size: 11px; }
  #close-panel {
    position: relative;
    display: grid;
    flex: 0 0 24px;
    width: 24px;
    height: 24px;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: #c6c6ca;
    cursor: pointer;
    font-size: 18px;
    line-height: 1;
  }
  #format-list {
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 0 8px;
    scrollbar-color: rgba(237, 237, 237, 0.22) transparent;
    scrollbar-width: thin;
  }
  .format-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 4px;
    border-bottom: 1px solid rgba(237, 237, 237, 0.08);
    border-radius: 4px;
  }
  .format-copy { display: flex; flex: 1; flex-direction: column; gap: 2px; min-width: 0; }
  .quality { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; font-weight: 500; }
  .detail { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: #a3a3a8; font-size: 11px; }
  .download {
    flex: 0 0 auto;
    min-height: 28px;
    padding: 4px 7px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: #e0b354;
    cursor: pointer;
    font-size: 11px;
  }
  .download:disabled { opacity: 0.55; cursor: wait; }
  #panel-footer { padding: 8px; border-top: 1px solid rgba(237, 237, 237, 0.08); }
  #download-all {
    width: 100%;
    min-height: 28px;
    border: 0;
    border-radius: 4px;
    background: rgba(212, 162, 66, 0.84);
    color: #141415;
    font-weight: 500;
    cursor: pointer;
    font-size: 11px;
  }
  #download-all:disabled { background: #232325; color: #929299; cursor: wait; }
  #notice { margin-top: 8px; color: #b7b7bc; font-size: 11px; }
  button:focus-visible { outline: 2px solid #d4a242; outline-offset: 2px; }
  @media (hover: hover) and (pointer: fine) {
    #trigger:hover { background: rgba(42, 42, 45, 0.72); }
    #dismiss:hover, #close-panel:hover { background: rgba(255, 255, 255, 0.1); }
    .format-row:hover { background: rgba(255, 255, 255, 0.045); }
    .download:hover { background: rgba(255, 255, 255, 0.08); }
    #download-all:hover:not(:disabled) { background: rgba(212, 162, 66, 0.94); }
  }
`;

type VideoWidgetState = "scanning" | "ready" | "empty" | "error";

interface PageVideoWidget {
  host: HTMLDivElement;
  controls: HTMLDivElement;
  trigger: HTMLButtonElement;
  triggerLabel: HTMLSpanElement;
  dismissButton: HTMLButtonElement;
  panel: HTMLElement;
  title: HTMLElement;
  message: HTMLElement;
  formatList: HTMLElement;
  downloadAll: HTMLButtonElement;
  notice: HTMLElement;
  pageUrl: string;
  generation: number;
  state: VideoWidgetState;
  formats: PageVideoFormatOption[];
}

interface PageVideoWidgetPlacement {
  left: number;
  top: number;
  panelLeft: number;
  panelSide: "above" | "below";
}

function sendBackgroundMessage<T>(message: PageMediaMessage): Promise<T> {
  return (typeof browser === "undefined"
    ? chrome.runtime.sendMessage(message)
    : browser.runtime.sendMessage(message)) as Promise<T>;
}

let pageVideoWidget: PageVideoWidget | null = null;
let scannedPageUrl: string | null = null;
let observedPageUrl = location.href;
let dismissedPageUrl: string | null = null;
let pageScanGeneration = 0;
let pageCheckScheduled = false;
let pagePositionFrame = 0;

function isSafePageUrl(url: string): boolean {
  try {
    const parsed = new URL(url);
    return (parsed.protocol === "http:" || parsed.protocol === "https:")
      && !parsed.username
      && !parsed.password;
  } catch {
    return false;
  }
}

function hasVideoCandidate(): boolean {
  if (!isSafePageUrl(location.href)) return false;
  if (classifyUrl(location.href) === "video") return true;

  const pageUrl = new URL(location.href);
  const host = pageUrl.hostname.replace(/^www\./, "");
  const youtubeVideoPage = (
    (host === "youtube.com" && (
      (pageUrl.pathname === "/watch" && pageUrl.searchParams.has("v"))
      || pageUrl.pathname.startsWith("/shorts/")
    ))
    || (host === "youtu.be" && pageUrl.pathname.length > 1)
  );
  if (youtubeVideoPage) return true;

  const openGraphType = document.querySelector<HTMLMetaElement>('meta[property="og:type"]')?.content;
  if (openGraphType?.toLowerCase().startsWith("video")) return true;

  return Array.from(document.querySelectorAll<HTMLVideoElement>("video")).some((video) => {
    const bounds = video.getBoundingClientRect();
    const style = getComputedStyle(video);
    const visible = style.display !== "none"
      && style.visibility !== "hidden"
      && bounds.width >= 120
      && bounds.height >= 80
      && Math.max(bounds.width, bounds.height) >= 180;
    return visible && Boolean(
      video.currentSrc
      || video.src
      || video.querySelector("source[src]")
      || video.videoWidth > 0,
    );
  });
}

function createPageVideoWidget(pageUrl: string, generation: number): PageVideoWidget {
  const host = document.createElement("div");
  host.id = "fetchx-page-video-widget";
  const shadow = host.attachShadow({ mode: "closed" });

  const style = document.createElement("style");
  style.textContent = WIDGET_STYLES;

  const controls = document.createElement("div");
  controls.id = "controls";

  const trigger = document.createElement("button");
  trigger.id = "trigger";
  trigger.type = "button";
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.setAttribute("aria-expanded", "false");
  trigger.setAttribute("aria-controls", "panel");
  const brand = document.createElement("span");
  brand.id = "brand";
  brand.textContent = "FetchX";
  const triggerLabel = document.createElement("span");
  triggerLabel.id = "trigger-label";
  triggerLabel.textContent = "Scanning video...";
  trigger.append(brand, triggerLabel);

  const dismissButton = document.createElement("button");
  dismissButton.id = "dismiss";
  dismissButton.type = "button";
  dismissButton.setAttribute("aria-label", "Hide FetchX video picker for this page");
  dismissButton.title = "Hide FetchX video picker";
  controls.append(trigger, dismissButton);

  const panel = document.createElement("section");
  panel.id = "panel";
  panel.hidden = true;
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", "Video download options");

  const header = document.createElement("header");
  header.id = "panel-header";
  const headingCopy = document.createElement("div");
  headingCopy.id = "heading-copy";
  const title = document.createElement("div");
  title.id = "title";
  title.textContent = document.title || "Video";
  const message = document.createElement("div");
  message.id = "message";
  message.setAttribute("role", "status");
  message.setAttribute("aria-live", "polite");
  message.textContent = "Finding available qualities...";
  headingCopy.append(title, message);
  const closePanelButton = document.createElement("button");
  closePanelButton.id = "close-panel";
  closePanelButton.type = "button";
  closePanelButton.setAttribute("aria-label", "Close video options");
  header.append(headingCopy, closePanelButton);

  const formatList = document.createElement("div");
  formatList.id = "format-list";

  const footer = document.createElement("footer");
  footer.id = "panel-footer";
  const downloadAll = document.createElement("button");
  downloadAll.id = "download-all";
  downloadAll.type = "button";
  downloadAll.textContent = "Download all";
  downloadAll.hidden = true;
  const notice = document.createElement("div");
  notice.id = "notice";
  notice.setAttribute("role", "status");
  notice.setAttribute("aria-live", "polite");
  footer.append(downloadAll, notice);

  panel.append(header, formatList, footer);
  shadow.append(style, controls, panel);

  const widget: PageVideoWidget = {
    host,
    controls,
    trigger,
    triggerLabel,
    dismissButton,
    panel,
    title,
    message,
    formatList,
    downloadAll,
    notice,
    pageUrl,
    generation,
    state: "scanning",
    formats: [],
  };

  trigger.addEventListener("click", () => {
    if (widget.state === "error") {
      widget.generation = ++pageScanGeneration;
      void loadPageVideoFormats(widget);
    }
    setPageVideoPanelOpen(widget, widget.panel.hidden);
  });
  closePanelButton.addEventListener("click", () => {
    setPageVideoPanelOpen(widget, false);
    widget.trigger.focus();
  });
  dismissButton.addEventListener("click", () => {
    dismissedPageUrl = widget.pageUrl;
    pageScanGeneration++;
    pageVideoWidget = null;
    widget.host.remove();
  });
  downloadAll.addEventListener("click", () => {
    void enqueuePageVideoFormats(widget, [...new Set(widget.formats.map((format) => format.format_id))]);
  });
  shadow.addEventListener("keydown", (event) => {
    if (event instanceof KeyboardEvent && event.key === "Escape" && !widget.panel.hidden) {
      setPageVideoPanelOpen(widget, false);
      widget.trigger.focus();
    }
  });
  shadow.addEventListener("click", (event) => event.stopPropagation());

  host.style.visibility = "hidden";
  document.documentElement.append(host);
  positionPageVideoWidget(widget, false);
  return widget;
}

function setPageVideoPanelOpen(widget: PageVideoWidget, open: boolean): boolean {
  if (open && !positionPageVideoWidget(widget, true)) {
    widget.trigger.title = "Move the video player to make room for FetchX options.";
    return false;
  }
  widget.panel.hidden = !open;
  widget.trigger.setAttribute("aria-expanded", String(open));
  if (!open) positionPageVideoWidget(widget, false);
  return true;
}

function openPageVideoPicker(): PageVideoPickerResponse {
  const pageUrl = location.href;
  if (!isSafePageUrl(pageUrl) || !hasVideoCandidate()) {
    return { ok: false, error: "No supported video was found on this page." };
  }
  dismissedPageUrl = null;
  let widget = pageVideoWidget;
  if (!widget || widget.pageUrl !== pageUrl) {
    pageVideoWidget?.host.remove();
    scannedPageUrl = pageUrl;
    widget = createPageVideoWidget(pageUrl, ++pageScanGeneration);
    pageVideoWidget = widget;
    void loadPageVideoFormats(widget);
  } else if (widget.state === "error") {
    widget.generation = ++pageScanGeneration;
    void loadPageVideoFormats(widget);
  }
  if (!setPageVideoPanelOpen(widget, true)) {
    return { ok: false, error: "Move the video player to make room for FetchX options." };
  }
  return { ok: true };
}

function positionPageVideoWidget(widget: PageVideoWidget, includePanel: boolean): boolean {
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  const margin = 12;
  const gap = 8;
  const controls = widget.controls.getBoundingClientRect();
  const maxLeft = viewportWidth - controls.width - margin;
  const maxTop = viewportHeight - controls.height - margin;
  if (maxLeft < margin || maxTop < margin) {
    widget.host.style.visibility = "hidden";
    return false;
  }

  let panelWidth = 0;
  let panelHeight = 0;
  if (includePanel) {
    const wasHidden = widget.panel.hidden;
    widget.panel.hidden = false;
    const panelBounds = widget.panel.getBoundingClientRect();
    panelWidth = panelBounds.width;
    panelHeight = panelBounds.height;
    widget.panel.hidden = wasHidden;
  }

  const videos = visiblePageVideoRects();
  const placements: PageVideoWidgetPlacement[] = [];
  const addPlacement = (
    left: number,
    top: number,
    panelSide: "above" | "below",
    panelAlignment: "left" | "right",
  ) => {
    if (
      left < margin
      || top < margin
      || left > maxLeft
      || top > maxTop
    ) return;

    const controlsRect = {
      left,
      top,
      right: left + controls.width,
      bottom: top + controls.height,
    };
    if (videos.some((video) => overlapsVideo(controlsRect, video, gap))) return;

    let panelLeft = 0;
    if (includePanel) {
      const desiredPanelLeft = panelAlignment === "right"
        ? left + controls.width - panelWidth
        : left;
      const panelX = clamp(
        desiredPanelLeft,
        margin,
        viewportWidth - panelWidth - margin,
      );
      const panelTop = panelSide === "below"
        ? top + controls.height + gap
        : top - panelHeight - gap;
      const panelRect = {
        left: panelX,
        top: panelTop,
        right: panelX + panelWidth,
        bottom: panelTop + panelHeight,
      };
      if (
        panelRect.top < margin
        || panelRect.bottom > viewportHeight - margin
        || videos.some((video) => overlapsVideo(panelRect, video, gap))
      ) return;
      panelLeft = panelX - left;
    }

    placements.push({ left, top, panelLeft, panelSide });
  };

  const right = maxLeft;
  const bottom = maxTop;
  addPlacement(right, margin, "below", "right");
  addPlacement(margin, margin, "below", "left");
  addPlacement(right, bottom, "above", "right");
  addPlacement(margin, bottom, "above", "left");

  for (const video of videos) {
    const videoLeft = clamp(video.left, margin, maxLeft);
    const videoRight = clamp(video.right - controls.width, margin, maxLeft);
    const above = video.top - controls.height - gap;
    const below = video.bottom + gap;
    for (const left of new Set([videoLeft, videoRight])) {
      addPlacement(left, above, "above", "left");
      addPlacement(left, below, "below", "left");
    }

    const leftOfVideo = video.left - controls.width - gap;
    const rightOfVideo = video.right + gap;
    const top = clamp(video.top, margin, maxTop);
    const lower = clamp(video.bottom - controls.height, margin, maxTop);
    for (const y of new Set([top, lower])) {
      addPlacement(leftOfVideo, y, "below", "right");
      addPlacement(leftOfVideo, y, "above", "right");
      addPlacement(rightOfVideo, y, "below", "left");
      addPlacement(rightOfVideo, y, "above", "left");
    }
  }

  const placement = placements[0];
  if (!placement) {
    widget.host.style.visibility = "hidden";
    return false;
  }
  widget.host.style.left = `${Math.round(placement.left)}px`;
  widget.host.style.top = `${Math.round(placement.top)}px`;
  widget.panel.style.left = `${Math.round(placement.panelLeft)}px`;
  widget.panel.dataset.side = placement.panelSide;
  widget.host.style.visibility = "";
  widget.trigger.title = "";
  return true;
}

interface PageVideoRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

function visiblePageVideoRects(): PageVideoRect[] {
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  return Array.from(document.querySelectorAll<HTMLVideoElement>("video")).flatMap((video) => {
    const style = getComputedStyle(video);
    const bounds = video.getBoundingClientRect();
    if (
      style.display === "none"
      || style.visibility === "hidden"
      || bounds.width <= 0
      || bounds.height <= 0
    ) return [];

    const rect = {
      left: Math.max(0, bounds.left),
      top: Math.max(0, bounds.top),
      right: Math.min(viewportWidth, bounds.right),
      bottom: Math.min(viewportHeight, bounds.bottom),
    };
    return rect.right > rect.left && rect.bottom > rect.top ? [rect] : [];
  });
}

function overlapsVideo(widget: PageVideoRect, video: PageVideoRect, gap: number): boolean {
  return widget.left < video.right + gap
    && widget.right > video.left - gap
    && widget.top < video.bottom + gap
    && widget.bottom > video.top - gap;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function isCurrentPageVideoWidget(widget: PageVideoWidget): boolean {
  return pageVideoWidget === widget
    && widget.pageUrl === location.href
    && widget.generation === pageScanGeneration;
}

async function loadPageVideoFormats(widget: PageVideoWidget): Promise<void> {
  widget.state = "scanning";
  widget.triggerLabel.textContent = "Scanning video...";
  widget.message.textContent = "Finding available qualities...";
  widget.notice.textContent = "";
  try {
    const response = parsePageVideoFormatsResponse(
      await sendBackgroundMessage<unknown>({ type: "get_page_video_formats" }),
    );
    if (!isCurrentPageVideoWidget(widget)) return;
    if (!response.ok) throw new Error(response.error);
    renderPageVideoFormats(widget, response.title, response.formats);
  } catch (error) {
    if (!isCurrentPageVideoWidget(widget)) return;
    widget.state = "error";
    widget.triggerLabel.textContent = "Retry scan";
    widget.message.textContent = error instanceof Error
      ? error.message
      : "Could not scan this video page.";
    if (!widget.panel.hidden && !positionPageVideoWidget(widget, true)) {
      setPageVideoPanelOpen(widget, false);
    }
  }
}

function renderPageVideoFormats(
  widget: PageVideoWidget,
  title: string,
  formats: PageVideoFormatOption[],
): void {
  widget.formats = formats;
  widget.title.textContent = title || document.title || "Video";
  widget.formatList.replaceChildren();
  widget.downloadAll.hidden = formats.length < 2;
  widget.downloadAll.disabled = formats.length === 0;

  if (formats.length === 0) {
    widget.state = "empty";
    widget.triggerLabel.textContent = "No formats found";
    widget.message.textContent = "No downloadable video qualities were found.";
    if (!widget.panel.hidden && !positionPageVideoWidget(widget, true)) {
      setPageVideoPanelOpen(widget, false);
    }
    return;
  }

  widget.state = "ready";
  widget.triggerLabel.textContent = `${formats.length} ${formats.length === 1 ? "quality" : "qualities"}`;
  widget.message.textContent = "Choose a quality to add it to FetchX.";

  formats.forEach((format) => {
    const row = document.createElement("div");
    row.className = "format-row";
    const copy = document.createElement("div");
    copy.className = "format-copy";
    const quality = document.createElement("span");
    quality.className = "quality";
    quality.textContent = format.quality_label;
    const detail = document.createElement("span");
    detail.className = "detail";
    detail.textContent = format.details;
    const download = document.createElement("button");
    download.type = "button";
    download.className = "download";
    download.textContent = "Download";
    download.setAttribute("aria-label", `Download ${quality.textContent} ${format.details} format`);
    download.addEventListener("click", () => {
      void enqueuePageVideoFormats(widget, [format.format_id]);
    });
    copy.append(quality, detail);
    row.append(copy, download);
    widget.formatList.append(row);
  });
  if (!widget.panel.hidden && !positionPageVideoWidget(widget, true)) {
    setPageVideoPanelOpen(widget, false);
  }
}

async function enqueuePageVideoFormats(widget: PageVideoWidget, formatIds: string[]): Promise<void> {
  if (!formatIds.length || !isCurrentPageVideoWidget(widget)) return;
  const buttons = Array.from(widget.formatList.querySelectorAll<HTMLButtonElement>("button"));
  buttons.forEach((button) => { button.disabled = true; });
  widget.downloadAll.disabled = true;
  widget.notice.textContent = "Adding to FetchX...";

  try {
    const response = await sendBackgroundMessage<unknown>({
      type: "add_page_video_formats",
      format_ids: formatIds,
    });
    const result = parsePageVideoDownloadResponse(response);
    if (!result.ok) throw new Error(result.error);
    if (result.failed === 0) {
      widget.notice.textContent = `Added ${result.added} format${result.added === 1 ? "" : "s"} to FetchX.`;
    } else {
      const summary = `${result.added} added, ${result.failed} failed.`;
      widget.notice.textContent = result.error ? `${summary} ${result.error}` : summary;
    }
  } catch (error) {
    widget.notice.textContent = error instanceof Error
      ? error.message
      : "Could not add video formats to FetchX.";
  } finally {
    buttons.forEach((button) => { button.disabled = false; });
    widget.downloadAll.disabled = widget.formats.length < 2;
    if (!widget.panel.hidden && !positionPageVideoWidget(widget, true)) {
      setPageVideoPanelOpen(widget, false);
    }
  }
}

function parsePageVideoFormatsResponse(value: unknown): PageVideoFormatsResponse {
  if (typeof value !== "object" || value === null) {
    throw new Error("FetchX returned an invalid video response.");
  }
  const response = value as Record<string, unknown>;
  if (response.ok === false && typeof response.error === "string") {
    return { ok: false, error: response.error };
  }
  if (
    response.ok !== true
    || typeof response.title !== "string"
    || !isPageVideoFormatOptions(response.formats)
  ) {
    throw new Error("FetchX returned an invalid video response.");
  }
  return { ok: true, title: response.title, formats: response.formats };
}

function isPageVideoFormatOptions(value: unknown): value is PageVideoFormatOption[] {
  return Array.isArray(value) && value.every((format: unknown) => {
    if (typeof format !== "object" || format === null) return false;
    const candidate = format as Record<string, unknown>;
    return typeof candidate.format_id === "string"
      && typeof candidate.quality_label === "string"
      && typeof candidate.details === "string";
  });
}

function parsePageVideoDownloadResponse(value: unknown): PageVideoDownloadResponse {
  if (typeof value !== "object" || value === null) {
    throw new Error("FetchX returned an invalid download response.");
  }
  const response = value as Record<string, unknown>;
  if (response.ok === false && typeof response.error === "string") {
    return { ok: false, error: response.error };
  }
  if (
    response.ok !== true
    || !Number.isSafeInteger(response.added)
    || !Number.isSafeInteger(response.failed)
    || (response.added as number) < 0
    || (response.failed as number) < 0
    || (response.error !== undefined && typeof response.error !== "string")
  ) {
    throw new Error("FetchX returned an invalid download response.");
  }
  return {
    ok: true,
    added: response.added as number,
    failed: response.failed as number,
    ...(typeof response.error === "string" ? { error: response.error } : {}),
  };
}

document.addEventListener("pointerdown", (event) => {
  if (
    pageVideoWidget
    && event.target instanceof Node
    && !pageVideoWidget.host.contains(event.target)
  ) {
    setPageVideoPanelOpen(pageVideoWidget, false);
  }
});

function scanCurrentPageForVideo(): void {
  const pageUrl = location.href;
  if (pageUrl !== observedPageUrl) {
    observedPageUrl = pageUrl;
    scannedPageUrl = null;
    dismissedPageUrl = null;
    pageScanGeneration++;
    pageVideoWidget?.host.remove();
    pageVideoWidget = null;
  }
  if (pageVideoWidget) {
    const panelOpen = !pageVideoWidget.panel.hidden;
    if (!positionPageVideoWidget(pageVideoWidget, panelOpen) && panelOpen) {
      setPageVideoPanelOpen(pageVideoWidget, false);
    }
  }
  if (dismissedPageUrl === pageUrl || scannedPageUrl === pageUrl || !hasVideoCandidate()) return;

  scannedPageUrl = pageUrl;
  const generation = ++pageScanGeneration;
  const widget = createPageVideoWidget(pageUrl, generation);
  pageVideoWidget = widget;
  void loadPageVideoFormats(widget);
}

function schedulePageVideoScan(): void {
  schedulePageVideoPosition();
  if (pageCheckScheduled) return;
  pageCheckScheduled = true;
  window.setTimeout(() => {
    pageCheckScheduled = false;
    document.querySelectorAll<HTMLVideoElement>("video").forEach((video) => {
      pageVideoResizeObserver.observe(video);
    });
    scanCurrentPageForVideo();
  }, 300);
}

function schedulePageVideoPosition(): void {
  if (pagePositionFrame) return;
  pagePositionFrame = window.requestAnimationFrame(() => {
    pagePositionFrame = 0;
    const widget = pageVideoWidget;
    if (!widget) return;
    if (widget.pageUrl !== location.href) {
      scanCurrentPageForVideo();
      return;
    }
    const panelOpen = !widget.panel.hidden;
    if (!positionPageVideoWidget(widget, panelOpen) && panelOpen) {
      setPageVideoPanelOpen(widget, false);
    }
  });
}

const pageObserver = new MutationObserver(schedulePageVideoScan);
const pageVideoResizeObserver = new ResizeObserver(schedulePageVideoPosition);
pageObserver.observe(document.documentElement, { childList: true, subtree: true });
document.addEventListener("loadedmetadata", schedulePageVideoScan, true);
document.addEventListener("yt-navigate-finish", schedulePageVideoScan);
window.addEventListener("popstate", schedulePageVideoScan);
window.addEventListener("hashchange", schedulePageVideoScan);
window.addEventListener("resize", schedulePageVideoScan);
window.addEventListener("scroll", schedulePageVideoPosition, true);
window.addEventListener("pageshow", () => {
  dismissedPageUrl = null;
  if (!pageVideoWidget) {
    scannedPageUrl = null;
    scanCurrentPageForVideo();
  }
});
document.querySelectorAll<HTMLVideoElement>("video").forEach((video) => {
  pageVideoResizeObserver.observe(video);
});
scanCurrentPageForVideo();
