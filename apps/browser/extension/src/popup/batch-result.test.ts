import { describe, expect, it } from "vitest";

import { parseBatchResult } from "./batch-result";

describe("batch result parsing", () => {
  it("accepts success and partial-failure counts that cover the submitted batch", () => {
    expect(parseBatchResult({ added: 2, failed: 0 }, 2)).toEqual({ added: 2, failed: 0 });
    expect(parseBatchResult({ added: 1, failed: 2 }, 3)).toEqual({ added: 1, failed: 2 });
  });

  it("rejects malformed or incomplete counts", () => {
    expect(parseBatchResult({ added: 1, failed: 0 }, 2)).toBeNull();
    expect(parseBatchResult({ added: -1, failed: 2 }, 1)).toBeNull();
    expect(parseBatchResult({ added: "1", failed: 0 }, 1)).toBeNull();
    expect(parseBatchResult(null, 0)).toBeNull();
  });
});
