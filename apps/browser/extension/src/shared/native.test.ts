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

  it("retries with backoff when the host is initially unavailable", async () => {
    vi.useFakeTimers();
    const port = createMockPort(() => undefined);
    const connectNative = vi.fn()
      .mockImplementationOnce(() => {
        throw new Error("Specified native messaging host not found");
      })
      .mockReturnValueOnce(port);
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.stubGlobal("chrome", {
      runtime: { connectNative, lastError: undefined },
    });

    const { startNativeHostConnection } = await import("./native");
    startNativeHostConnection();
    await vi.advanceTimersByTimeAsync(999);
    expect(connectNative).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(1);
    expect(connectNative).toHaveBeenCalledTimes(2);
  });

  it("retries when Chrome reports an unavailable host on disconnect", async () => {
    vi.useFakeTimers();
    const firstPort = createMockPort(() => undefined);
    const secondPort = createMockPort(() => undefined);
    const connectNative = vi.fn()
      .mockReturnValueOnce(firstPort)
      .mockReturnValueOnce(secondPort);
    const runtime = { connectNative, lastError: undefined as { message: string } | undefined };
    vi.stubGlobal("chrome", { runtime });

    const { startNativeHostConnection } = await import("./native");
    startNativeHostConnection();
    runtime.lastError = { message: "Specified native messaging host not found" };
    firstPort.disconnect();
    runtime.lastError = undefined;

    await vi.advanceTimersByTimeAsync(1_000);
    expect(connectNative).toHaveBeenCalledTimes(2);
  });

  it("bounds retries while the host remains unavailable and allows a new startup attempt", async () => {
    vi.useFakeTimers();
    const connectNative = vi.fn(() => {
      throw new Error("No such native application com.fetchx.native_host");
    });
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.stubGlobal("chrome", {
      runtime: { connectNative, lastError: undefined },
    });

    const { startNativeHostConnection } = await import("./native");
    startNativeHostConnection();
    for (const delay of [1_000, 2_000, 4_000, 8_000, 15_000, 15_000]) {
      await vi.advanceTimersByTimeAsync(delay);
    }

    expect(connectNative).toHaveBeenCalledTimes(7);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(connectNative).toHaveBeenCalledTimes(7);

    startNativeHostConnection();
    expect(connectNative).toHaveBeenCalledTimes(8);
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
