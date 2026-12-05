export interface PageVideoFormatOption {
  format_id: string;
  quality_label: string;
  details: string;
}

export type PageMediaMessage =
  | { type: "open_page_video_picker" }
  | { type: "get_page_video_formats" }
  | { type: "add_page_video_formats"; format_ids: string[] };

export type PageVideoPickerResponse =
  | { ok: true }
  | { ok: false; error: string };

export type PageVideoFormatsResponse =
  | { ok: true; title: string; formats: PageVideoFormatOption[] }
  | { ok: false; error: string };

export type PageVideoDownloadResponse =
  | { ok: true; added: number; failed: number; error?: string }
  | { ok: false; error: string };
