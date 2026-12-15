/**
 * Typed Native Messaging client.
 *
 * Keeps one Native Messaging port open and serializes requests over it. The
 * background context opens the connection on startup; popup calls can also
 * establish it on demand.
 *
 * Security:
 * - The host is identified by the registered native messaging host name.
 * - The extension only sends structured, validated requests.
 * - Responses are validated for shape; no data is eval()'d.
 * - The host name must match the registered manifest exactly.
 */

import type {
  BrowserRequest,
  BrowserResponse,
  RpcRequest,
  RpcTarget,
} from "../types/protocol";
import { PROTOCOL_VERSION } from "../types/protocol";
import { connectNative, type NativePort } from "./browser-api";
import { isNativeHostUnavailableError } from "./native-host-error";

export { hasEmbeddedCredentials, isHttpUrl } from "./url-validation";

/** The registered native messaging host name.
 *  Must match the `name` field in the native host manifest JSON file. */
export const NATIVE_HOST_NAME = "com.fetchx.native_host";

/** Maximum time to wait for a response from the native host (milliseconds). */
const RESPONSE_TIMEOUT_MS = 70_000;
const RECONNECT_BASE_DELAY_MS = 1_000;
const RECONNECT_MAX_DELAY_MS = 30_000;
const HOST_UNAVAILABLE_RECONNECT_MAX_DELAY_MS = 15_000;
const MAX_HOST_UNAVAILABLE_RETRIES = 6;

interface PendingRequest {
  request: BrowserRequest;
  resolve: (response: BrowserResponse) => void;
  reject: (error: NativeHostError) => void;
  timeoutId?: ReturnType<typeof setTimeout>;
}

let nativePort: NativePort | null = null;
let activeRequest: PendingRequest | null = null;
const pendingRequests: PendingRequest[] = [];
let keepConnectionOpen = false;
let reconnectAttempt = 0;
let hostUnavailableRetryAttempt = 0;
let reconnectTimer: ReturnType<typeof setTimeout> | undefined;

export class NativeHostError extends Error {
  constructor(
    message: string,
    public readonly cause?: unknown,
    public readonly outcomeUnknown = false,
  ) {
    super(message);
    this.name = "NativeHostError";
  }
}

/**
 * Sends a request through the persistent native host connection. Requests are
 * serialized because the native-messaging protocol does not attach request IDs
 * to every response.
 *
 * Never uses eval() or executes any data received from the host.
 */
export async function sendToNativeHost(request: BrowserRequest): Promise<BrowserResponse> {
  if (!nativePort && reconnectTimer === undefined) {
    reconnectAttempt = 0;
    hostUnavailableRetryAttempt = 0;
  }
  return new Promise<BrowserResponse>((resolve, reject) => {
    pendingRequests.push({ request, resolve, reject });
    processNextRequest();
  });
}

/**
 * Opens the persistent connection when the extension background starts.
 * Native Messaging itself is initiated by the extension; the host cannot
 * attach to a browser extension without this call.
 */
export function startNativeHostConnection(): void {
  keepConnectionOpen = true;
  if (nativePort || reconnectTimer !== undefined) return;
  reconnectAttempt = 0;
  hostUnavailableRetryAttempt = 0;
  try {
    getNativePort();
  } catch (error) {
    console.warn("Could not connect to FetchX native host.", error);
    scheduleReconnect(isKnownNativeHostUnavailableError(error));
  }
}

function getNativePort(): NativePort {
  if (nativePort) return nativePort;
  if (reconnectTimer !== undefined) {
    clearTimeout(reconnectTimer);
    reconnectTimer = undefined;
  }

  const port = connectNative(NATIVE_HOST_NAME);
  nativePort = port;
  port.onMessage.addListener((message: unknown) => {
    handleNativeMessage(port, message);
  });
  port.onDisconnect.addListener(() => {
    handleNativeDisconnect(port);
  });
  return port;
}

function processNextRequest(): void {
  if (activeRequest || pendingRequests.length === 0) return;

  let port: NativePort;
  try {
    port = getNativePort();
  } catch (error) {
    rejectPendingRequests(new NativeHostError("Could not connect to FetchX native host.", error));
    if (keepConnectionOpen) scheduleReconnect(isKnownNativeHostUnavailableError(error));
    return;
  }

  const pending = pendingRequests.shift();
  if (!pending) return;
  activeRequest = pending;
  pending.timeoutId = setTimeout(() => {
    if (activeRequest !== pending) return;
    activeRequest = null;
    pending.reject(new NativeHostError("Native host did not respond in time.", undefined, true));
    retirePort(port);
    if (keepConnectionOpen || pendingRequests.length > 0) scheduleReconnect();
  }, RESPONSE_TIMEOUT_MS);

  try {
    port.postMessage(pending.request);
  } catch (error) {
    clearTimeout(pending.timeoutId);
    activeRequest = null;
    pending.reject(new NativeHostError("Could not send the request to the native host.", error, true));
    retirePort(port);
    if (keepConnectionOpen || pendingRequests.length > 0) scheduleReconnect();
  }
}

function handleNativeMessage(port: NativePort, message: unknown): void {
  if (nativePort !== port) return;
  const pending = activeRequest;
  if (!pending) {
    console.error("FetchX native host sent a response without a pending request.");
    retirePort(port);
    if (keepConnectionOpen) scheduleReconnect();
    return;
  }

  clearTimeout(pending.timeoutId);
  activeRequest = null;
  reconnectAttempt = 0;
  hostUnavailableRetryAttempt = 0;
  if (!isValidResponse(message)) {
    pending.reject(
      new NativeHostError("Native host returned an unexpected response shape.", undefined, true),
    );
  } else {
    pending.resolve(message);
  }
  processNextRequest();
}

function handleNativeDisconnect(port: NativePort): void {
  if (nativePort !== port) return;
  nativePort = null;

  const firefoxError = "error" in port ? port.error : undefined;
  const runtimeError = typeof browser === "undefined" ? chrome.runtime.lastError : undefined;
  const errorMessage = firefoxError?.message ?? runtimeError?.message;
  const hostUnavailable = isNativeHostUnavailableError(errorMessage);
  const error = new NativeHostError(
    errorMessage
      ?? "FetchX's native host stopped before replying. Make sure FetchX is running, repair the native host in Settings → Browser extensions, then restart your browser.",
    undefined,
    !hostUnavailable,
  );

  if (activeRequest) {
    clearTimeout(activeRequest.timeoutId);
    activeRequest.reject(error);
    activeRequest = null;
  }

  if (hostUnavailable) {
    rejectPendingRequests(error);
    if (keepConnectionOpen) scheduleReconnect(true);
    return;
  }
  if (keepConnectionOpen || pendingRequests.length > 0) scheduleReconnect();
}

function retirePort(port: NativePort): void {
  if (nativePort === port) nativePort = null;
  try {
    port.disconnect();
  } catch {
    // The browser may already have disconnected the port.
  }
}

function rejectPendingRequests(error: NativeHostError): void {
  for (const pending of pendingRequests.splice(0)) pending.reject(error);
}

function isKnownNativeHostUnavailableError(error: unknown): boolean {
  return error instanceof Error && isNativeHostUnavailableError(error.message);
}

function scheduleReconnect(hostUnavailable = false): void {
  if ((!keepConnectionOpen && pendingRequests.length === 0) || reconnectTimer !== undefined) {
    return;
  }
  if (hostUnavailable && hostUnavailableRetryAttempt >= MAX_HOST_UNAVAILABLE_RETRIES) {
    console.warn(
      "FetchX native host is still unavailable; automatic retries will resume on the next browser startup or request.",
    );
    return;
  }
  const maxDelay = hostUnavailable
    ? HOST_UNAVAILABLE_RECONNECT_MAX_DELAY_MS
    : RECONNECT_MAX_DELAY_MS;
  const delay = Math.min(RECONNECT_BASE_DELAY_MS * (2 ** reconnectAttempt), maxDelay);
  reconnectAttempt += 1;
  if (hostUnavailable) hostUnavailableRetryAttempt += 1;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = undefined;
    try {
      getNativePort();
      processNextRequest();
    } catch (error) {
      console.warn("Could not reconnect to FetchX native host.", error);
      scheduleReconnect(isKnownNativeHostUnavailableError(error));
    }
  }, delay);
}

export async function callTargetRpc(
  target: RpcTarget,
  request: RpcRequest,
): Promise<BrowserResponse> {
  return sendToNativeHost({
    version: PROTOCOL_VERSION,
    type: "rpc",
    target,
    request,
  });
}

export async function storeTargetCredential(
  credentialId: string,
  endpoint: string,
  token: string,
): Promise<BrowserResponse> {
  return sendToNativeHost({
    version: PROTOCOL_VERSION,
    type: "store_credential",
    credential_id: credentialId,
    endpoint,
    token,
  });
}

export async function deleteTargetCredential(
  credentialId: string,
  endpoint: string,
): Promise<BrowserResponse> {
  return sendToNativeHost({
    version: PROTOCOL_VERSION,
    type: "delete_credential",
    credential_id: credentialId,
    endpoint,
  });
}

/** Runtime shape guard — never trust data from the native host blindly. */
function isValidResponse(value: unknown): value is BrowserResponse {
  if (typeof value !== "object" || value === null) return false;
  const obj = value as Record<string, unknown>;
  return (
    obj.version === PROTOCOL_VERSION &&
    typeof obj.ok === "boolean"
  );
}
