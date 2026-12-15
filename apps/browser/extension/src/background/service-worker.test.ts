import { afterEach, describe, expect, it, vi } from "vitest";

describe("native host browser startup", () => {
  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
    vi.resetModules();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("retries the native host connection when the browser starts", async () => {
    vi.useFakeTimers();
    const event = () => ({ addListener: vi.fn() });
    const onStartup = event();
    const port = {
      onMessage: event(),
      onDisconnect: event(),
      postMessage: vi.fn(),
      disconnect: vi.fn(),
    };
    const connectNative = vi.fn()
      .mockImplementationOnce(() => {
        throw new Error("Specified native messaging host not found");
      })
      .mockReturnValueOnce(port);

    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.stubGlobal("chrome", {
      runtime: {
        connectNative,
        onInstalled: event(),
        onMessage: event(),
        onStartup,
        lastError: undefined,
      },
      tabs: {
        onUpdated: event(),
        onRemoved: event(),
      },
      contextMenus: {
        onClicked: event(),
      },
      downloads: {
        onCreated: event(),
      },
    });

    await import("./service-worker");
    const onBrowserStartup = onStartup.addListener.mock.calls[0]?.[0];
    expect(onBrowserStartup).toBeTypeOf("function");

    onBrowserStartup?.();
    expect(connectNative).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(1_000);
    expect(connectNative).toHaveBeenCalledTimes(2);
  });
});
