ALTER TABLE downloads
ADD COLUMN download_subtitles INTEGER
CHECK (
    download_subtitles IS NULL
    OR (download_subtitles IN (0, 1) AND engine_kind = 'yt_dlp')
);

ALTER TABLE downloads
ADD COLUMN subtitle_langs TEXT
CHECK (
    subtitle_langs IS NULL
    OR (length(subtitle_langs) <= 256 AND engine_kind = 'yt_dlp')
);
