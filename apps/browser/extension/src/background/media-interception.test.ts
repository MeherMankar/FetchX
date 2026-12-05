import { describe, expect, it } from "vitest";

import {
  downloadContextForStream,
  registerMediaInterception,
  type DetectedStream,
} from "./media-interception";

interface RequestHeadersDetails {
  requestId: string;
  tabId: number;
  url: string;
  requestHeaders?: { name: string; value?: string }[];
}

interface MediaResponseDetails {
  requestId: string;
  tabId: number;
  url: string;
  statusCode: number;
  responseHeaders?: { name: string; value?: string }[];
}

function mediaInterceptionHarness() {
  let onSendHeaders: ((details: RequestHeadersDetails) => void) | undefined;
  const responseListeners: Array<(details: MediaResponseDetails) => void> = [];
  const streams: DetectedStream[] = [];

  registerMediaInterception(
    {
      onSendHeaders: {
        addListener: (callback) => {
          onSendHeaders = callback;
        },
      },
      onResponseStarted: {
        addListener: (callback) => {
          responseListeners.push(callback);
        },
      },
    },
    (stream) => streams.push(stream),
  );

  return {
    sendHeaders(details: RequestHeadersDetails) {
      onSendHeaders?.(details);
    },
    respond(details: MediaResponseDetails) {
      responseListeners[0]?.(details);
    },
    streams,
  };
}

describe("media request interception", () => {
  it("uses request context once and excludes non-forwardable headers", () => {
    const harness = mediaInterceptionHarness();
    harness.sendHeaders({
      requestId: "media-request",
      tabId: 31,
      url: "https://cdn.example.test/first.m3u8",
      requestHeaders: [
        { name: "cookie", value: "session=local-only" },
        { name: "Referer", value: "https://site.example.test/watch" },
        { name: "User-Agent", value: "FetchX test browser" },
        { name: "Authorization", value: "must-not-be-forwarded" },
      ],
    });

    harness.respond({
      requestId: "media-request",
      tabId: 31,
      url: "https://cdn.example.test/first.m3u8",
      statusCode: 200,
    });
    harness.respond({
      requestId: "media-request",
      tabId: 31,
      url: "https://cdn.example.test/second.m3u8",
      statusCode: 200,
    });

    expect(harness.streams[0]?.headers).toEqual({
      Cookie: "session=local-only",
      Referer: "https://site.example.test/watch",
      "User-Agent": "FetchX test browser",
    });
    expect(harness.streams[1]?.headers).toEqual({});
    expect(downloadContextForStream(harness.streams[0]!, "https://page.example.test/watch"))
      .toEqual({
        referer: "https://site.example.test/watch",
        userAgent: "FetchX test browser",
        cookies: "session=local-only",
      });
    expect(downloadContextForStream(harness.streams[1]!, "https://page.example.test/watch"))
      .toEqual({ referer: "https://page.example.test/watch" });
  });

  it("keeps the request-header cache bounded and evicts the oldest request", () => {
    const harness = mediaInterceptionHarness();
    for (let index = 0; index < 513; index++) {
      harness.sendHeaders({
        requestId: `request-${index}`,
        tabId: 32,
        url: `https://cdn.example.test/${index}.m3u8`,
        requestHeaders: [{ name: "Cookie", value: `session=${index}` }],
      });
    }

    harness.respond({
      requestId: "request-0",
      tabId: 32,
      url: "https://cdn.example.test/oldest.m3u8",
      statusCode: 200,
    });
    harness.respond({
      requestId: "request-512",
      tabId: 32,
      url: "https://cdn.example.test/newest.m3u8",
      statusCode: 200,
    });

    expect(harness.streams[0]?.headers).toEqual({});
    expect(harness.streams[1]?.headers).toEqual({ Cookie: "session=512" });
  });
});
