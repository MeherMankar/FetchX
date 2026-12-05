import { describe, expect, it } from "vitest";

import type { BrowserResponse } from "../types/protocol";
import { parseTaskListResponse } from "./task-list";

function successResponse(
  result: Record<string, unknown>,
  id = "task-list",
): BrowserResponse {
  return {
    ok: true,
    version: 1,
    rpc_response: { jsonrpc: "2.0", id, result },
  };
}

describe("task list response parsing", () => {
  it("normalizes the remote server progress field", () => {
    const response = successResponse({
      downloads: [{
        id: "download-1",
        filename: "archive.zip",
        status: "downloading",
        downloaded_bytes: 50,
        total_bytes: 100,
        speed_bytes_per_second: 10,
        progress_basis_points: 5_000,
      }],
    });

    expect(parseTaskListResponse(response, "task-list")).toEqual([{
      id: "download-1",
      filename: "archive.zip",
      status: "downloading",
      downloaded_bytes: 50,
      total_bytes: 100,
      percentage_basis_points: 5_000,
      speed_bytes_per_second: 10,
    }]);
  });

  it("accepts the legacy percentage field and nullable progress values", () => {
    const response = successResponse({
      downloads: [{
        id: "download-2",
        filename: "audio.mp3",
        status: "queued",
        downloaded_bytes: 0,
        total_bytes: null,
        speed_bytes_per_second: null,
        percentage_basis_points: null,
      }],
    });

    expect(parseTaskListResponse(response, "task-list")?.[0]?.percentage_basis_points).toBeNull();
  });

  it("rejects mismatched RPC IDs and malformed task records", () => {
    const response = successResponse({ downloads: [] }, "different-request");
    const malformed = successResponse({ downloads: [{ id: "incomplete" }] });

    expect(parseTaskListResponse(response, "task-list")).toBeNull();
    expect(parseTaskListResponse(malformed, "task-list")).toBeNull();
  });

  it("rejects RPC errors and missing task arrays", () => {
    const rpcError: BrowserResponse = {
      ok: true,
      version: 1,
      rpc_response: {
        jsonrpc: "2.0",
        id: "task-list",
        error: { code: -1, message: "unavailable" },
      },
    };
    const missingDownloads = successResponse({});

    expect(parseTaskListResponse(rpcError, "task-list")).toBeNull();
    expect(parseTaskListResponse(missingDownloads, "task-list")).toBeNull();
  });
});
