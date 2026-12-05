import type { BrowserResponse } from "../types/protocol";

export interface CachedDownload {
  id: string;
  filename: string;
  status: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percentage_basis_points: number | null;
  speed_bytes_per_second: number | null;
}

export function parseTaskListResponse(
  response: BrowserResponse,
  requestId: string,
): CachedDownload[] | null {
  if (!response.ok || !("rpc_response" in response)) return null;

  const rpcResponse = response.rpc_response;
  if (rpcResponse.jsonrpc !== "2.0" || rpcResponse.id !== requestId || "error" in rpcResponse) {
    return null;
  }

  const result = rpcResponse.result;
  if (typeof result !== "object" || result === null || Array.isArray(result)) return null;
  const downloads = (result as Record<string, unknown>).downloads;
  if (!Array.isArray(downloads)) return null;

  const parsed: CachedDownload[] = [];
  for (const value of downloads) {
    if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
    const record = value as Record<string, unknown>;
    const totalBytes = optionalNonNegativeNumber(record.total_bytes);
    const speed = optionalNonNegativeNumber(record.speed_bytes_per_second);
    const percentage = optionalNonNegativeNumber(
      record.percentage_basis_points ?? record.progress_basis_points,
    );

    if (
      typeof record.id !== "string"
      || typeof record.filename !== "string"
      || typeof record.status !== "string"
      || !isNonNegativeNumber(record.downloaded_bytes)
      || totalBytes === undefined
      || speed === undefined
      || percentage === undefined
      || (percentage !== null && percentage > 10_000)
    ) {
      return null;
    }

    parsed.push({
      id: record.id,
      filename: record.filename,
      status: record.status,
      downloaded_bytes: record.downloaded_bytes,
      total_bytes: totalBytes,
      percentage_basis_points: percentage,
      speed_bytes_per_second: speed,
    });
  }

  return parsed;
}

function isNonNegativeNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function optionalNonNegativeNumber(value: unknown): number | null | undefined {
  if (value === undefined || value === null) return null;
  return isNonNegativeNumber(value) ? value : undefined;
}
