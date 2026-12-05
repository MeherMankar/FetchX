import { afterEach, describe, expect, it, vi } from "vitest";

describe("sendToNativeHost", () => {
  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("reuses one native port for sequential requests", async () => {
    const response = { version: 1, ok: true, pong: true, app_version: "test" };
    const port = createMockPort((sendResponse) => sendResponse(response));
    const connectNative = vi.fn(() => port);
    vi.stubGlobal("chrome", {
      runtime: {
        connectNative,
        lastError: undefined,
      },
    });

    const { sendToNativeHost } = await import("./native");
    await expect(sendToNativeHost({ version: 1, type: "ping" })).resolves.toEqual(response);
    await expect(sendToNativeHost({ version: 1, type: "ping" })).resolves.toEqual(response);
    expect(connectNative).toHaveBeenCalledTimes(1);
    expect(port.postMessage).toHaveBeenCalledTimes(2);
  });

  it("connects automatically when the extension background starts", async () => {
    const port = createMockPort(() => undefined);
    const connectNative = vi.fn(() => port);
    vi.stubGlobal("chrome", {
      runtime: { connectNative, lastError: undefined },
    });

    const { startNativeHostConnection } = await import("./native");
    startNativeHostConnection();
    expect(connectNative).toHaveBeenCalledTimes(1);
  });

  it("reconnects after an unexpected host disconnect", async () => {
    vi.useFakeTimers();
    const firstPort = createMockPort(() => undefined);
    const secondPort = createMockPort(() => undefined);
    const connectNative = vi.fn()
      .mockReturnValueOnce(firstPort)
      .mockReturnValueOnce(secondPort);
    vi.stubGlobal("chrome", {
      runtime: { connectNative, lastError: undefined },
    });

    const { startNativeHostConnection } = await import("./native");
    startNativeHostConnection();
    firstPort.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);

    expect(connectNative).toHaveBeenCalledTimes(2);
  });
});

function createMockPort(
  onPostMessage: (sendResponse: (response: unknown) => void) => void,
) {
  const messageListeners: Array<(message: unknown) => void> = [];
  const disconnectListeners: Array<() => void> = [];
  return {
    onMessage: {
      addListener: (listener: (message: unknown) => void) => messageListeners.push(listener),
    },
    onDisconnect: {
      addListener: (listener: () => void) => disconnectListeners.push(listener),
    },
    postMessage: vi.fn(() => {
      onPostMessage((response) => messageListeners.forEach((listener) => listener(response)));
    }),
    disconnect: () => disconnectListeners.forEach((listener) => listener()),
  };
}
