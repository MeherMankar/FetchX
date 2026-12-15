/**
 * FetchX Extension — Background Service Worker
 *
 * Features (matches Motrix extension):
 * 1. Context menu on links and page
 * 2. Auto-intercept browser downloads (configurable size threshold)
 * 3. Message handler for popup (add, get_recent, get_settings, set_settings)
 * 4. Download task cache for popup's task list
 */

import { isError, userMessageForCode } from "../types/protocol";
import type { BrowserErrorCode, BrowserResponse } from "../types/protocol";
import {
  NativeHostError,
  callTargetRpc,
  hasEmbeddedCredentials,
  isHttpUrl,
  startNativeHostConnection,
} from "../shared/native";
import { browserApi } from "../shared/browser-api";
import { PROTOCOL_VERSION } from "../types/protocol";
import type { RpcRequest, RpcTarget } from "../types/protocol";
import {
  claimDownloadEvent,
  evaluateInterceptRules,
  filenameFromBrowserPath,
  handoffBrowserDownload,
  isBlockedDomain,
  submitDownloadWithResolvedFilename,
  type DownloadSubmission,
} from "./download-interception";
import type { InterceptRule } from "../types/rules";
import {
  registerMediaInterception,
  getMediaForTab,
  clearMediaForTab,
  type DetectedStream,
  type MediaRequestContext,
} from "./media-interception";
import { parseTaskListResponse, type CachedDownload } from "./task-list";
import {
  formatIdForDownload,
  isVideoOnlyFormat,
  parseMediaInfo,
  qualityLabelForFormat,
} from "../shared/media-format";
import type { MediaFormat } from "../shared/media-format";
import type {
  PageVideoDownloadResponse,
  PageVideoFormatsResponse,
} from "../shared/page-media";

startNativeHostConnection();
browserApi.runtime.onStartup.addListener(startNativeHostConnection);

// ────────────────────────────────────────────────────────────
// Settings (persisted in chrome.storage.local)
// ────────────────────────────────────────────────────────────

export interface ExtensionSettings {
  /** Intercept browser downloads automatically */
  autoIntercept: boolean;
  /** Minimum file size in MB to intercept (0 = all) */
  minSizeMb: number;
  /** Domains to never intercept (user-managed blocklist) */
  blockedDomains: string[];
  /** Show a notification on successful intercept */
  showNotifications: boolean;
}

const DEFAULT_SETTINGS: ExtensionSettings = {
  autoIntercept: true,
  minSizeMb: 0,
  blockedDomains: [],
  showNotifications: true,
};

export type BrowserTarget =
  | {
    id: string;
    name: string;
    kind: "local";
  }
  | {
    id: string;
    name: string;
    kind: "remote";
    endpoint: string;
    credential_id: string;
  };

const LOCAL_TARGET: BrowserTarget = {
  id: "local-windows",
  name: "This PC",
  kind: "local",
};

async function getSelectedTarget(): Promise<BrowserTarget> {
  const stored = await browserApi.storage.local.get(["browserTargets", "selectedTargetId"]);
  const targets = Array.isArray(stored.browserTargets)
    ? stored.browserTargets.filter(isBrowserTarget)
    : [];
  const selected = targets.find((target) => target.id === stored.selectedTargetId);
  return selected ?? LOCAL_TARGET;
}

async function getSettings(): Promise<ExtensionSettings> {
  const stored = await browserApi.storage.local.get("settings");
  return { ...DEFAULT_SETTINGS, ...(stored.settings ?? {}) } as ExtensionSettings;
}

async function saveSettings(settings: Partial<ExtensionSettings>): Promise<ExtensionSettings> {
  const current = await getSettings();
  const updated = { ...current, ...settings };
  await browserApi.storage.local.set({ settings: updated });
  return updated;
}

// ────────────────────────────────────────────────────────────
// In-memory task cache (updated after each successful list refresh)
// ────────────────────────────────────────────────────────────

let taskCache: CachedDownload[] = [];
const pageVideoFormatCache = new Map<number, { pageUrl: string; formats: MediaFormat[] }>();
const MAX_CACHED_PAGE_FORMATS = 64;
const CLAIMED_DOWNLOAD_IDS_KEY = "interceptedBrowserDownloadIds";
const MAX_CLAIMED_DOWNLOAD_IDS = 512;
const claimingDownloadIds = new Set<number>();

// ────────────────────────────────────────────────────────────
// Network-level media interception (HLS, DASH, video/audio)
// ────────────────────────────────────────────────────────────

// Register webRequest listeners for media detection.
// The onStreamDetected callback fires when a new stream is found on a tab.
const webRequestApi = (browserApi as unknown as {
  webRequest?: {
    onSendHeaders: { addListener: (cb: Function, filter: object, extra: string[]) => void };
    onResponseStarted: { addListener: (cb: Function, filter: object, extra: string[]) => void };
  };
}).webRequest;

if (webRequestApi) {
  registerMediaInterception(
    webRequestApi,
    (stream: DetectedStream) => {
      // Optionally notify — we keep it silent unless user has notifications on
      void getSettings().then((s) => {
        if (s.showNotifications) {
          const label =
            stream.kind === "hls" ? "HLS stream"
              : stream.kind === "dash" ? "DASH stream"
              : stream.kind === "audio" ? "Audio"
              : "Video";
          notify(`Media detected on tab ${stream.tabId}`, `${label}: ${stream.suggestedFilename}`);
        }
      });
    },
  );
}

// Clear per-tab media when the tab navigates or is closed.
browserApi.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.url) {
    clearMediaForTab(tabId);
  }
});

browserApi.tabs.onRemoved.addListener((tabId) => {
  clearMediaForTab(tabId);
});

// ────────────────────────────────────────────────────────────
// Context menus
// ────────────────────────────────────────────────────────────

const MENU_LINK = "md-link";
const MENU_PAGE = "md-page";
const MENU_VIDEO = "md-video";

browserApi.runtime.onInstalled.addListener(() => {
  void browserApi.storage.local.get("browserTargets").then((stored) => {
    if (!Array.isArray(stored.browserTargets)) {
      return browserApi.storage.local.set({ browserTargets: [] });
    }
  });
  void browserApi.contextMenus.removeAll().then(() => {
    browserApi.contextMenus.create({
      id: MENU_LINK,
      title: "Download link with FetchX",
      contexts: ["link"],
    });
    browserApi.contextMenus.create({
      id: MENU_PAGE,
      title: "Download page URL with FetchX",
      contexts: ["page"],
    });
    browserApi.contextMenus.create({
      id: MENU_VIDEO,
      title: "Download video with FetchX",
      contexts: ["video"],
    });
  });
});

browserApi.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === MENU_VIDEO) {
    if (typeof tab?.id !== "number") {
      notify("FetchX", "Could not identify the video tab.");
      return;
    }
    try {
      const response: unknown = await browserApi.tabs.sendMessage(
        tab.id,
        { type: "open_page_video_picker" },
      );
      if (
        typeof response === "object"
        && response !== null
        && (response as Record<string, unknown>).ok === true
      ) return;
      const error = typeof response === "object" && response !== null
        ? (response as Record<string, unknown>).error
        : undefined;
      notify(
        "FetchX",
        typeof error === "string" ? error : "Could not open video options on this page.",
      );
    } catch {
      notify("FetchX", "Reload the video page and try again.");
    }
    return;
  }

  const url = info.linkUrl ?? info.pageUrl;
  if (!url) return;
  const context = await captureDownloadContext(url, info.pageUrl ?? tab?.url);
  void handleAddDownload(url, context).then((result) => {
    const settings = getSettings();
    void settings.then((s) => {
      if (!s.showNotifications) return;
      if (result.ok) {
        notify("Download added", `"${hostnameOf(url)}" is being downloaded by FetchX.`);
      } else if (!result.ok) {
        notify("FetchX", result.error.message);
      }
    });
  });
});

// ────────────────────────────────────────────────────────────
// Auto-intercept browser downloads
// ────────────────────────────────────────────────────────────

browserApi.downloads.onCreated.addListener((item) => {
  void interceptBrowserDownload(item).catch((error: unknown) => {
    console.error(
      "Could not process browser download event",
      error instanceof Error ? error.message : "unknown error",
    );
  });
});

type DownloadContext = MediaRequestContext;

interface BatchDownloadRequest {
  url: string;
  context?: DownloadContext;
}

interface ParsedBatchDownloadRequests {
  downloads: BatchDownloadRequest[];
  invalidCount: number;
}

async function captureDownloadContext(url: string, referrer?: string): Promise<DownloadContext> {
  let cookies: string | undefined;
  try {
    const cookieApi = (browserApi as unknown as { cookies?: { getAll: (details: { url: string }) => Promise<Array<{ name: string; value: string }>> } }).cookies;
    if (cookieApi && typeof cookieApi.getAll === "function") {
      const found = await cookieApi.getAll({ url });
      if (Array.isArray(found) && found.length > 0) {
        cookies = found.map((c) => `${c.name}=${c.value}`).join("; ");
      }
    }
  } catch {
    // Ignore cookie retrieval failures
  }

  return {
    referer: referrer || undefined,
    userAgent: typeof navigator !== "undefined" ? navigator.userAgent : undefined,
    cookies,
  };
}

interface BrowserDownloadItem {
  id: number;
  url: string;
  filename: string;
  fileSize: number;
  referrer?: string;
}

const INTERCEPT_RULES_KEY = "intercept_rules";

async function getInterceptRules(): Promise<InterceptRule[]> {
  const stored = await browserApi.storage.local.get(INTERCEPT_RULES_KEY);
  const raw = stored[INTERCEPT_RULES_KEY];
  return Array.isArray(raw) ? (raw as InterceptRule[]) : [];
}

async function saveInterceptRules(rules: InterceptRule[]): Promise<void> {
  await browserApi.storage.local.set({ [INTERCEPT_RULES_KEY]: rules });
}

async function interceptBrowserDownload(item: BrowserDownloadItem): Promise<void> {
    if (!isHttpUrl(item.url)) return;
    if (hasEmbeddedCredentials(item.url)) return;

    // Evaluate user-defined intercept rules first
    const rules = await getInterceptRules();
    const ruleDecision = evaluateInterceptRules(item.url, rules);
    if (ruleDecision === "never") return;

    const settings = await getSettings();

    // If no rule forces interception, apply the autoIntercept setting
    if (ruleDecision === null && !settings.autoIntercept) return;

    const hostname = new URL(item.url).hostname;
    if (ruleDecision === null && isBlockedDomain(hostname, settings.blockedDomains)) return;

    // Check size threshold
    const fileSizeBytes = item.fileSize ?? 0;
    const minBytes = settings.minSizeMb * 1024 * 1024;
    if (minBytes > 0 && fileSizeBytes > 0 && fileSizeBytes < minBytes) return;

    if (!await claimBrowserDownloadEvent(item.id)) return;

    const context = await captureDownloadContext(item.url, item.referrer);

    const result = await handoffBrowserDownload(item.id, {
      pause: (downloadId) => browserApi.downloads.pause(downloadId),
      resume: (downloadId) => browserApi.downloads.resume(downloadId),
      cancel: (downloadId) => browserApi.downloads.cancel(downloadId),
      submit: () => submitDownloadWithResolvedFilename(item, {
          search: async (downloadId) => browserApi.downloads.search({ id: downloadId }),
          addChangedListener: (listener) => browserApi.downloads.onChanged.addListener(listener),
          removeChangedListener: (listener) => browserApi.downloads.onChanged.removeListener(listener),
        }, (url, filename) => submitBrowserDownload(url, filename, context)),
    });
    const displayName = filenameFromBrowserPath(item.filename) ?? hostname;

    switch (result.kind) {
      case "not_paused":
        if (settings.showNotifications) {
          notify("FetchX", `"${displayName}" was not intercepted; the browser download continues.`);
        }
        break;
      case "accepted":
        if (result.browserDownloadCancelled) {
          if (settings.showNotifications) {
            notify("Intercepted", `"${displayName}" handed to FetchX.`);
          }
        } else {
          notify(
            "FetchX accepted the download",
            `"${displayName}" may also remain in the browser. Check its Downloads list.`,
          );
        }
        break;
      case "rejected":
        if (result.browserDownloadResumed) {
          if (settings.showNotifications) notify("FetchX", result.message);
        } else {
          notify(
            "FetchX handoff failed",
            `The browser download could not be resumed. Check the browser Downloads list for "${displayName}".`,
          );
        }
        break;
      case "unknown":
        notify(
          "FetchX handoff unconfirmed",
          `"${displayName}" remains paused. Check FetchX before resuming the browser download.`,
        );
        break;
    }
}

async function claimBrowserDownloadEvent(downloadId: number): Promise<boolean> {
  return claimDownloadEvent(
    downloadId,
    claimingDownloadIds,
    {
      load: async () => {
        const stored = await browserApi.storage.local.get(CLAIMED_DOWNLOAD_IDS_KEY);
        return stored[CLAIMED_DOWNLOAD_IDS_KEY];
      },
      save: async (ids) => {
        await browserApi.storage.local.set({ [CLAIMED_DOWNLOAD_IDS_KEY]: ids });
      },
    },
    MAX_CLAIMED_DOWNLOAD_IDS,
  );
}

// ────────────────────────────────────────────────────────────
// Message handler (popup ↔ background)
// ────────────────────────────────────────────────────────────

interface Msg { type: string; [k: string]: unknown }

browserApi.runtime.onMessage.addListener(
  (message: unknown, sender, sendResponse): boolean => {
    if (!isMsg(message)) { sendResponse(null); return false; }

    switch (message.type) {
      case "get_page_video_formats":
        void getPageVideoFormats(sender).then(sendResponse);
        return true;

      case "add_page_video_formats":
        if (Array.isArray(message.format_ids)
          && message.format_ids.every((id): id is string => typeof id === "string")) {
          void addPageVideoFormats(sender, message.format_ids).then(sendResponse);
          return true;
        }
        sendResponse({ ok: false, error: "The selected video formats are invalid." });
        return false;

      case "add_download":
        if (typeof message.url === "string") {
          void handleAddDownload(message.url).then(sendResponse);
          return true;
        }
        break;

      case "add_batch": {
        const parsed = Array.isArray(message.downloads)
          ? parseBatchDownloadRequests(message.downloads)
          : Array.isArray(message.urls)
            ? {
              downloads: message.urls
                .filter((url): url is string => typeof url === "string")
                .map((url) => ({ url })),
              invalidCount: message.urls.filter((url) => typeof url !== "string").length,
            }
            : { downloads: [], invalidCount: 1 };
        void handleBatchDownload(parsed.downloads).then((result) =>
          sendResponse({ ...result, failed: result.failed + parsed.invalidCount }),
        );
        return true;
      }

      case "get_intercept_rules":
        void getInterceptRules().then(sendResponse);
        return true;

      case "set_intercept_rules":
        if (Array.isArray(message.rules)) {
          void saveInterceptRules(message.rules as InterceptRule[]).then(() =>
            sendResponse({ ok: true }),
          );
          return true;
        }
        break;

      case "get_settings":
        void getSettings().then(sendResponse);
        return true;

      case "save_settings":
        void saveSettings(message.settings as Partial<ExtensionSettings>).then(sendResponse);
        return true;

      case "refresh_tasks":
        void refreshTasks().then((ok) => sendResponse({ ok, downloads: taskCache }));
        return true;

      case "target_changed":
        void refreshTasks().then((ok) => sendResponse({ ok }));
        return true;

      case "get_media_for_tab":
        if (typeof message.tabId === "number") {
          sendResponse(getMediaForTab(message.tabId));
        } else {
          sendResponse([]);
        }
        return false;

      case "clear_media_for_tab":
        if (typeof message.tabId === "number") {
          clearMediaForTab(message.tabId);
        }
        sendResponse({ ok: true });
        return false;
    }

    sendResponse(null);
    return false;
  },
);

interface ContentPageSender {
  tab?: { id?: number; url?: string };
  frameId?: number;
  url?: string;
}

interface ContentPageContext {
  tabId: number;
  pageUrl: string;
}

function getContentPageContext(sender: ContentPageSender): ContentPageContext | null {
  const tabId = sender.tab?.id;
  const pageUrl = sender.url ?? sender.tab?.url;
  if (
    typeof tabId !== "number"
    || !Number.isSafeInteger(tabId)
    || (sender.frameId !== undefined && sender.frameId !== 0)
    || !pageUrl
    || !isHttpUrl(pageUrl)
    || hasEmbeddedCredentials(pageUrl)
  ) {
    return null;
  }
  return { tabId, pageUrl };
}

async function getPageVideoFormats(sender: ContentPageSender): Promise<PageVideoFormatsResponse> {
  const context = getContentPageContext(sender);
  if (!context) {
    return { ok: false, error: "FetchX could not identify this video page." };
  }

  try {
    const target = await getSelectedTarget();
    if (target.kind !== "local") {
      return { ok: false, error: "In-page video formats currently require the This PC target." };
    }

    const requestId = crypto.randomUUID();
    const response = await callTargetRpc(toRpcTarget(target), {
      jsonrpc: "2.0",
      id: requestId,
      method: "media.extractFormats",
      params: { url: context.pageUrl },
    });
    const info = parseMediaInfo(getMediaRpcResult(response, requestId));
    pageVideoFormatCache.delete(context.tabId);
    pageVideoFormatCache.set(context.tabId, {
      pageUrl: context.pageUrl,
      formats: info.formats,
    });
    while (pageVideoFormatCache.size > MAX_CACHED_PAGE_FORMATS) {
      const oldestTabId = pageVideoFormatCache.keys().next().value;
      if (oldestTabId === undefined) break;
      pageVideoFormatCache.delete(oldestTabId);
    }
    return {
      ok: true,
      title: info.title,
      formats: info.formats.map((format) => {
        const extension = format.ext.trim().toUpperCase() || "File";
        return {
          format_id: format.format_id,
          quality_label: qualityLabelForFormat(format),
          details: isVideoOnlyFormat(format)
            ? `${extension} - best available audio`
            : extension,
        };
      }),
    };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Could not scan this video page.",
    };
  }
}

async function addPageVideoFormats(
  sender: ContentPageSender,
  formatIds: string[],
): Promise<PageVideoDownloadResponse> {
  const context = getContentPageContext(sender);
  if (!context) {
    return { ok: false, error: "FetchX could not identify this video page." };
  }
  if (
    formatIds.length === 0
    || formatIds.length > 128
    || formatIds.some((id) => !id || id.length > 128)
    || new Set(formatIds).size !== formatIds.length
  ) {
    return { ok: false, error: "The selected video formats are invalid." };
  }

  const cached = pageVideoFormatCache.get(context.tabId);
  if (!cached || cached.pageUrl !== context.pageUrl) {
    pageVideoFormatCache.delete(context.tabId);
    return { ok: false, error: "Video options expired. Scan this page again." };
  }

  const formatsById = new Map(cached.formats.map((format) => [format.format_id, format]));
  const formats = formatIds.map((id) => formatsById.get(id));
  if (formats.some((format) => format === undefined)) {
    return { ok: false, error: "One or more selected video options are no longer available." };
  }

  try {
    const target = await getSelectedTarget();
    if (target.kind !== "local") {
      return { ok: false, error: "In-page video downloads currently require the This PC target." };
    }

    let added = 0;
    let failed = 0;
    let lastError: string | undefined;
    for (let index = 0; index < formats.length; index++) {
      const format = formats[index];
      if (!format) continue;
      const requestId = crypto.randomUUID();
      try {
        const response = await callTargetRpc(toRpcTarget(target), {
          jsonrpc: "2.0",
          id: requestId,
          method: "media.addFormat",
          params: {
            url: context.pageUrl,
            format_id: formatIdForDownload(format),
            extension: format.ext,
          },
        });
        getMediaRpcResult(response, requestId);
        added++;
      } catch (error) {
        failed++;
        lastError = error instanceof Error ? error.message : "FetchX could not add this format.";
        if (error instanceof NativeHostError) {
          failed += formats.length - index - 1;
          break;
        }
      }
    }
    return { ok: true, added, failed, ...(lastError ? { error: lastError } : {}) };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Could not add video formats to FetchX.",
    };
  }
}

function getMediaRpcResult(response: BrowserResponse, requestId: string): unknown {
  if (isError(response)) {
    throw new Error(userMessageForCode(response.error.code));
  }
  if (!("rpc_response" in response)) {
    throw new Error("FetchX returned an invalid media response.");
  }
  const rpcResponse = response.rpc_response;
  if (rpcResponse.jsonrpc !== "2.0" || rpcResponse.id !== requestId) {
    throw new Error("FetchX returned an invalid media response.");
  }
  if ("error" in rpcResponse) {
    const rpcError = rpcResponse.error;
    const message = typeof rpcError === "object" && rpcError !== null
      ? (rpcError as Record<string, unknown>).message
      : undefined;
    throw new Error(typeof message === "string" ? message : "FetchX could not process this video format.");
  }
  return rpcResponse.result;
}

browserApi.tabs.onRemoved.addListener((tabId) => {
  pageVideoFormatCache.delete(tabId);
});

// ────────────────────────────────────────────────────────────
// Core download submission
// ────────────────────────────────────────────────────────────

async function handleAddDownload(url: string, context?: DownloadContext): Promise<BrowserResponse> {
  if (!isHttpUrl(url)) {
    return err("unsupported_scheme", "Only HTTP and HTTPS URLs are accepted.");
  }
  if (hasEmbeddedCredentials(url)) {
    return err("credentials_in_url", "URLs containing credentials are not accepted.");
  }

  const submission = await submitBrowserDownload(url, undefined, context);
  if (submission.kind === "accepted") {
    void refreshTasks();
    return {
      version: PROTOCOL_VERSION,
      ok: true,
      download_id: submission.downloadId,
    };
  }
  if (submission.kind === "unknown") {
    return err("request_outcome_unknown", submission.message);
  }
  return err("download_rejected", submission.message);
}

async function submitBrowserDownload(
  url: string,
  filename?: string,
  context?: DownloadContext,
): Promise<DownloadSubmission> {
  if (!isHttpUrl(url)) {
    return { kind: "rejected", message: "Only HTTP and HTTPS URLs are accepted." };
  }
  if (hasEmbeddedCredentials(url)) {
    return { kind: "rejected", message: "URLs containing credentials are not accepted." };
  }

  let target: BrowserTarget;
  try {
    target = await getSelectedTarget();
  } catch {
    return { kind: "rejected", message: "The selected FetchX target could not be loaded." };
  }

  const localContext = target.kind === "local" ? context : undefined;
  const params: Record<string, unknown> = { url };
  if (filename) params.filename = filename;
  if (localContext?.referer) params.referer = localContext.referer;
  if (localContext?.userAgent) params.user_agent = localContext.userAgent;
  if (localContext?.cookies) params.cookies = localContext.cookies;

  const rpcRequest: RpcRequest = {
    jsonrpc: "2.0",
    id: crypto.randomUUID(),
    method: "download.create",
    params,
  };

  try {
    const response = await callTargetRpc(toRpcTarget(target), rpcRequest);
    if (!response.ok) {
      return response.error.code === "request_outcome_unknown"
        ? {
          kind: "unknown",
          message: "FetchX may have accepted the download, but confirmation was not received.",
        }
        : { kind: "rejected", message: response.error.message };
    }
    if (!("rpc_response" in response)) {
      return {
        kind: "unknown",
        message: "FetchX may have accepted the download, but returned no confirmation.",
      };
    }

    let rpcResponse = response.rpc_response;
    if (!isMatchingRpcResponse(rpcResponse, rpcRequest.id)) {
      return {
        kind: "unknown",
        message: "FetchX may have accepted the download, but returned an invalid confirmation.",
      };
    }
    if (
      (filename || localContext?.referer || localContext?.userAgent || localContext?.cookies)
      && isRpcError(rpcResponse)
      && (rpcResponse.error.code === -32600 || rpcResponse.error.code === -32602)
    ) {
      const legacyRequest = { ...rpcRequest, params: { url } };
      const legacyResponse = await callTargetRpc(toRpcTarget(target), legacyRequest);
      if (!legacyResponse.ok) {
        return legacyResponse.error.code === "request_outcome_unknown"
          ? {
            kind: "unknown",
            message: "FetchX may have accepted the download, but confirmation was not received.",
          }
          : { kind: "rejected", message: legacyResponse.error.message };
      }
      if (!("rpc_response" in legacyResponse)) {
        return {
          kind: "unknown",
          message: "FetchX may have accepted the download, but returned no confirmation.",
        };
      }
      rpcResponse = legacyResponse.rpc_response;
      if (!isMatchingRpcResponse(rpcResponse, rpcRequest.id)) {
        return {
          kind: "unknown",
          message: "FetchX may have accepted the download, but returned an invalid confirmation.",
        };
      }
    }

    if (isRpcError(rpcResponse)) {
      if (rpcResponse.error.code === -32011 || rpcResponse.error.code === -32603) {
        return {
          kind: "unknown",
          message: "FetchX may have accepted the download, but confirmation was not received.",
        };
      }
      return { kind: "rejected", message: "FetchX rejected the download request." };
    }

    const downloadId = extractRpcDownloadId(rpcResponse.result);
    if (
      rpcResponse.id !== rpcRequest.id
      || downloadId === undefined
    ) {
      return {
        kind: "unknown",
        message: "FetchX may have accepted the download, but returned an invalid confirmation.",
      };
    }
    return {
      kind: "accepted",
      downloadId,
    };
  } catch (error) {
    if (error instanceof NativeHostError && error.outcomeUnknown) {
      return {
        kind: "unknown",
        message: "FetchX may have accepted the download, but confirmation was not received.",
      };
    }
    return {
      kind: "rejected",
      message: "FetchX could not be reached; the browser download will continue.",
    };
  }
}

function isRpcError(
  response: Record<string, unknown>,
): response is Record<string, unknown> & { error: { code: number } } {
  if (typeof response.error !== "object" || response.error === null) return false;
  return typeof (response.error as Record<string, unknown>).code === "number";
}

function isMatchingRpcResponse(
  response: Record<string, unknown>,
  requestId: string | number,
): boolean {
  return response.jsonrpc === "2.0" && response.id === requestId;
}

function extractRpcDownloadId(result: unknown): string | undefined {
  if (typeof result !== "object" || result === null) return undefined;
  const id = (result as Record<string, unknown>).id;
  return typeof id === "string" && id.length > 0 ? id : undefined;
}

function parseBatchDownloadRequests(value: unknown): ParsedBatchDownloadRequests {
  if (!Array.isArray(value)) return { downloads: [], invalidCount: 1 };
  const downloads: BatchDownloadRequest[] = [];
  let invalidCount = 0;
  for (const entry of value) {
    if (typeof entry !== "object" || entry === null) {
      invalidCount++;
      continue;
    }
    const request = entry as Record<string, unknown>;
    if (typeof request.url !== "string") {
      invalidCount++;
      continue;
    }
    const context = parseDownloadContext(request.context);
    downloads.push({ url: request.url, ...(context ? { context } : {}) });
  }
  return { downloads, invalidCount };
}

function parseDownloadContext(value: unknown): DownloadContext | undefined {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return undefined;
  const context = value as Record<string, unknown>;
  const safeValue = (candidate: unknown, maxLength: number): string | undefined =>
    typeof candidate === "string" &&
    candidate.length > 0 &&
    candidate.length <= maxLength &&
    !/[\u0000-\u001f\u007f]/.test(candidate)
      ? candidate
      : undefined;
  const referer = safeValue(context.referer, 2048);
  const userAgent = safeValue(context.userAgent, 2048);
  const cookies = safeValue(context.cookies, 8192);
  const result: DownloadContext = {
    ...(referer && isHttpUrl(referer) && !hasEmbeddedCredentials(referer) ? { referer } : {}),
    ...(userAgent ? { userAgent } : {}),
    ...(cookies ? { cookies } : {}),
  };
  return Object.keys(result).length > 0 ? result : undefined;
}

async function handleBatchDownload(
  downloads: BatchDownloadRequest[],
): Promise<{ added: number; failed: number }> {
  let added = 0;
  let failed = 0;
  for (const { url, context } of downloads) {
    const result = await handleAddDownload(url, context);
    result.ok ? added++ : failed++;
  }
  return { added, failed };
}

// ────────────────────────────────────────────────────────────
// Task cache refresh (asks desktop for latest download list)
// ────────────────────────────────────────────────────────────

async function refreshTasks(): Promise<boolean> {
  try {
    const target = await getSelectedTarget();
    const requestId = crypto.randomUUID();
    const response = await callTargetRpc(toRpcTarget(target), {
      jsonrpc: "2.0",
      id: requestId,
      method: "download.list",
    });
    const downloads = parseTaskListResponse(response, requestId);
    if (!downloads) return false;
    taskCache = downloads.slice(0, 20);
    return true;
  } catch {
    return false;
  }
}

function toRpcTarget(target: BrowserTarget): RpcTarget {
  if (target.kind === "local") return { kind: "local" };
  return {
    kind: "remote",
    endpoint: target.endpoint,
    credential_id: target.credential_id,
  };
}

function isBrowserTarget(value: unknown): value is BrowserTarget {
  if (typeof value !== "object" || value === null) return false;
  const target = value as Record<string, unknown>;
  return typeof target.id === "string"
    && typeof target.name === "string"
    && (target.kind === "local"
      || (target.kind === "remote"
        && typeof target.endpoint === "string"
        && typeof target.credential_id === "string"));
}

// ────────────────────────────────────────────────────────────
// Helpers
// ────────────────────────────────────────────────────────────

function isMsg(v: unknown): v is Msg {
  return typeof v === "object" && v !== null && typeof (v as Msg).type === "string";
}

function err(code: BrowserErrorCode, message: string): BrowserResponse {
  return { version: PROTOCOL_VERSION, ok: false, error: { code, message } };
}

function hostnameOf(url: string): string {
  try { return new URL(url).hostname; } catch { return url.slice(0, 40); }
}

function notify(title: string, message: string): void {
  try {
    void browserApi.notifications?.create({
      type: "basic",
      iconUrl: "icons/icon48.png",
      title,
      message,
    });
  } catch { /* cosmetic */ }
}
