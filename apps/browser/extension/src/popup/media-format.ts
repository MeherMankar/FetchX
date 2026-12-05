export interface MediaFormat {
  format_id: string;
  label: string;
  ext: string;
  video_codec?: string | null;
  audio_codec?: string | null;
}

export function qualityLabelForFormat(format: MediaFormat): string {
  const label = format.label.trim();
  if (/^audio\s+only\b/i.test(label)) return "Audio only";
  const namedQuality = label.match(/\b(2|4|8)k\b/i);

  const dimensions = label.match(/\b\d{3,5}\s*[x×]\s*(\d{3,5})\b/i);
  const scanLabel = label.match(/\b(\d{3,5})([pi])\b/i);
  const bareHeight = label.match(/^\d{3,5}$/);
  const height = Number(dimensions?.[1] ?? scanLabel?.[1] ?? bareHeight?.[0]);
  if (!Number.isSafeInteger(height) || height <= 0) {
    return namedQuality ? `${namedQuality[1]}K` : label || format.ext.toUpperCase();
  }

  const scanType = scanLabel?.[2]?.toLowerCase() ?? "p";
  const suffix: Record<number, string> = {
    4320: "8K",
    2160: "4K",
    1440: "2K",
    1080: "HD",
    720: "HD",
    576: "SD",
    480: "SD",
  };
  const badge = suffix[height];
  return `${height}${scanType}${badge ? ` ${badge}` : ""}`;
}

export function isVideoOnlyFormat(format: MediaFormat): boolean {
  return typeof format.video_codec === "string"
    && format.video_codec.length > 0
    && !format.audio_codec;
}

export function formatIdForDownload(format: MediaFormat): string {
  return isVideoOnlyFormat(format)
    ? `${format.format_id}+bestaudio/${format.format_id}`
    : format.format_id;
}
