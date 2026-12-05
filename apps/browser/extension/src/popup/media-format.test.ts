import { describe, expect, it } from "vitest";

import {
  formatIdForDownload,
  isVideoOnlyFormat,
  parseMediaInfo,
  qualityLabelForFormat,
} from "../shared/media-format";

describe("media format quality labels", () => {
  it("turns source resolutions into familiar quality names", () => {
    const format = (label: string) => ({
      format_id: "format",
      label,
      ext: "mp4",
    });

    expect(qualityLabelForFormat(format("1920x1080"))).toBe("1080p HD");
    expect(qualityLabelForFormat(format("1280x720"))).toBe("720p HD");
    expect(qualityLabelForFormat(format("2560×1440"))).toBe("1440p 2K");
    expect(qualityLabelForFormat(format("3840x2160"))).toBe("2160p 4K");
    expect(qualityLabelForFormat(format("4320p"))).toBe("4320p 8K");
    expect(qualityLabelForFormat(format("4k"))).toBe("4K");
  });

  it("keeps audio-only and unrecognized format labels understandable", () => {
    expect(qualityLabelForFormat({
      format_id: "audio",
      label: "Audio only · 128 kbps",
      ext: "m4a",
    })).toBe("Audio only");
    expect(qualityLabelForFormat({
      format_id: "unknown",
      label: "Source preferred",
      ext: "mkv",
    })).toBe("Source preferred");
  });
});

describe("media format response parsing", () => {
  it("keeps valid formats and ignores malformed entries", () => {
    expect(parseMediaInfo({
      title: "Test video",
      formats: [
        { format_id: "137", label: "1920x1080", ext: "mp4", video_codec: "avc1" },
        { format_id: 140, label: "audio", ext: "m4a" },
      ],
    })).toEqual({
      title: "Test video",
      formats: [
        { format_id: "137", label: "1920x1080", ext: "mp4", video_codec: "avc1" },
      ],
    });
  });

  it("rejects malformed video metadata", () => {
    expect(() => parseMediaInfo(null)).toThrow("FetchX returned invalid video qualities.");
    expect(() => parseMediaInfo({ title: "Test video", formats: null }))
      .toThrow("FetchX returned invalid video qualities.");
  });
});

describe("media format download selector", () => {
  it("adds best audio to video-only formats with a fallback to video", () => {
    const format = {
      format_id: "137",
      label: "1920x1080",
      ext: "mp4",
      video_codec: "avc1.640028",
      audio_codec: null,
    };

    expect(isVideoOnlyFormat(format)).toBe(true);
    expect(formatIdForDownload(format)).toBe("137+bestaudio/137");
  });

  it("keeps formats with audio or unknown codecs unchanged", () => {
    expect(formatIdForDownload({
      format_id: "18",
      label: "360p",
      ext: "mp4",
      video_codec: "avc1",
      audio_codec: "mp4a",
    })).toBe("18");

    expect(formatIdForDownload({
      format_id: "140",
      label: "audio only",
      ext: "m4a",
      audio_codec: "mp4a",
    })).toBe("140");

    expect(formatIdForDownload({
      format_id: "unknown",
      label: "unknown",
      ext: "mp4",
    })).toBe("unknown");
  });
});
