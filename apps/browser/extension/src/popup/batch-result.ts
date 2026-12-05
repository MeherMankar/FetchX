export interface BatchResult {
  added: number;
  failed: number;
}

export function parseBatchResult(value: unknown, expectedCount: number): BatchResult | null {
  if (typeof value !== "object" || value === null) return null;
  const result = value as Record<string, unknown>;
  if (
    typeof result.added !== "number"
    || !Number.isInteger(result.added)
    || result.added < 0
    || typeof result.failed !== "number"
    || !Number.isInteger(result.failed)
    || result.failed < 0
    || result.added + result.failed !== expectedCount
  ) {
    return null;
  }

  return { added: result.added, failed: result.failed };
}
