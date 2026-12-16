use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::Duration,
};

use fetchx_models::ResourcePressure;
use serde_json::Value;
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    sync::{Semaphore, watch},
    time::{Instant, sleep},
};
use tracing::warn;
use uuid::Uuid;

const DEFAULT_PROCESS_TIMEOUT: Duration = Duration::from_secs(60 * 60 * 6);
const MAX_PROCESS_TIMEOUT: Duration = Duration::from_secs(60 * 60 * 24);
const DEFAULT_MAX_OUTPUT_BYTES: u64 = 100 * 1024 * 1024 * 1024;
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024 * 1024 * 1024;
const DEFAULT_MAX_CONCURRENT_PROCESSES: usize = 1;
const MAX_CONCURRENT_PROCESSES: usize = 2;
const MAX_PROBE_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_PROCESS_DIAGNOSTIC_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct FfmpegConfig {
    ffmpeg_executable: Option<PathBuf>,
    ffprobe_executable: Option<PathBuf>,
    library_directory: Option<PathBuf>,
    process_timeout: Duration,
    max_output_bytes: u64,
    max_concurrent_processes: usize,
}

impl Default for FfmpegConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl FfmpegConfig {
    pub fn new() -> Self {
        Self {
            ffmpeg_executable: None,
            ffprobe_executable: None,
            library_directory: None,
            process_timeout: DEFAULT_PROCESS_TIMEOUT,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_concurrent_processes: DEFAULT_MAX_CONCURRENT_PROCESSES,
        }
    }

    pub fn with_ffmpeg_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.ffmpeg_executable = Some(executable.into());
        self
    }

    pub fn with_ffprobe_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.ffprobe_executable = Some(executable.into());
        self
    }

    pub fn with_library_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.library_directory = Some(directory.into());
        self
    }

    pub fn with_process_timeout(mut self, timeout: Duration) -> Self {
        self.process_timeout = timeout;
        self
    }

    pub fn with_max_output_bytes(mut self, maximum: u64) -> Self {
        self.max_output_bytes = maximum;
        self
    }

    pub fn with_max_concurrent_processes(mut self, maximum: usize) -> Self {
        self.max_concurrent_processes = maximum;
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaContainer {
    Mp4,
    Matroska,
    WebM,
    WebVtt,
    SubRip,
    Mp3,
    Flac,
    Wav,
    Ogg,
    Avi,
    MpegTs,
    Yuv4mpegpipe,
}

impl MediaContainer {
    fn ffmpeg_muxer(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Matroska => "matroska",
            Self::WebM => "webm",
            Self::WebVtt => "webvtt",
            Self::SubRip => "srt",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Avi => "avi",
            Self::MpegTs => "mpegts",
            Self::Yuv4mpegpipe => "yuv4mpegpipe",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TranscodePreset {
    H264AacMp4,
    HevcAacMp4,
    Vp9OpusWebM,
    Mp3Audio,
    FlacAudio,
    WavAudio,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MediaOperation {
    Remux {
        container: MediaContainer,
    },
    Transcode {
        preset: TranscodePreset,
    },
    MuxSubtitle {
        container: MediaContainer,
        subtitle: PathBuf,
    },
    MuxSubtitles {
        container: MediaContainer,
        subtitles: Vec<PathBuf>,
    },
    RemoveSegments {
        container: MediaContainer,
        duration: Duration,
        segments: Vec<MediaTimeRange>,
        has_video: bool,
        has_audio: bool,
    },
    Trim {
        container: MediaContainer,
        start: Duration,
        end: Option<Duration>,
    },
    ExtractThumbnail {
        seek: Option<Duration>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MediaTimeRange {
    pub start: Duration,
    pub end: Duration,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetadataOverride {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaProcessRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub operation: MediaOperation,
    pub metadata: Option<MetadataOverride>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaStreamKind {
    Video,
    Audio,
    Subtitle,
    Data,
    Attachment,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaStream {
    pub kind: MediaStreamKind,
    pub codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<FrameRate>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub duration: Option<Duration>,
    pub format_name: Option<String>,
    pub size_bytes: Option<u64>,
    pub bit_rate_bits_per_second: Option<u64>,
    pub streams: Vec<MediaStream>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaProcessOutput {
    pub destination: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Error)]
pub enum FfmpegError {
    #[error("media processing configuration is invalid")]
    InvalidConfiguration,
    #[error("the requested media operation is not supported by FFmpeg")]
    UnsupportedOperation,
    #[error("{0} executable could not be found")]
    ExecutableNotFound(&'static str),
    #[error("could not start {tool}: {message}")]
    ProcessStart { tool: &'static str, message: String },
    #[error("{tool} exited with code {code:?}: {diagnostic}")]
    ProcessFailed {
        tool: &'static str,
        code: Option<i32>,
        diagnostic: String,
    },
    #[error("ffprobe returned invalid or incomplete media information")]
    InvalidProbeOutput,
    #[error("ffprobe output exceeded its configured limit")]
    ProbeOutputTooLarge,
    #[error("media processing task failed")]
    TaskFailed,
    #[error("media processing task timed out")]
    TaskTimeout,
    #[error("media output exceeded its configured size limit")]
    OutputTooLarge,
    #[error("input path is not an existing regular file")]
    InvalidInput,
    #[error("output path is invalid or its parent directory does not exist")]
    InvalidOutput,
    #[error("input and output resolve to the same path")]
    InputOutputCollision,
    #[error("output destination already exists")]
    DestinationExists,
    #[error("media operation was cancelled")]
    Cancelled,
}

struct ProcessOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stdout_truncated: bool,
    stderr: String,
}

struct ProcessOptions<'a> {
    stdout_limit: usize,
    library_directory: Option<&'a Path>,
    output_limit: Option<(&'a Path, u64)>,
}

pub struct FfmpegProcessor {
    ffmpeg_executable: PathBuf,
    ffprobe_executable: PathBuf,
    library_directory: Option<PathBuf>,
    process_timeout: Duration,
    max_output_bytes: u64,
    process_slots: Arc<Semaphore>,
    pressure_sender: watch::Sender<ResourcePressure>,
    pressure: watch::Receiver<ResourcePressure>,
}

impl FfmpegProcessor {
    pub async fn initialize(config: FfmpegConfig) -> Result<Self, FfmpegError> {
        if config.process_timeout.is_zero()
            || config.process_timeout > MAX_PROCESS_TIMEOUT
            || config.max_output_bytes == 0
            || config.max_output_bytes > MAX_OUTPUT_BYTES
            || config.max_concurrent_processes == 0
            || config.max_concurrent_processes > MAX_CONCURRENT_PROCESSES
        {
            return Err(FfmpegError::InvalidConfiguration);
        }

        let ffmpeg_executable = config
            .ffmpeg_executable
            .or_else(|| std::env::var_os("FETCHX_FFMPEG_PATH").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(default_executable_name("ffmpeg")));
        let ffprobe_executable = config
            .ffprobe_executable
            .or_else(|| std::env::var_os("FETCHX_FFPROBE_PATH").map(PathBuf::from))
            .or_else(|| sibling_probe_executable(&ffmpeg_executable))
            .unwrap_or_else(|| PathBuf::from(default_executable_name("ffprobe")));

        let (pressure_sender, pressure) = watch::channel(ResourcePressure::Normal);
        Ok(Self {
            ffmpeg_executable,
            ffprobe_executable,
            library_directory: config.library_directory,
            process_timeout: config.process_timeout,
            max_output_bytes: config.max_output_bytes,
            process_slots: Arc::new(Semaphore::new(config.max_concurrent_processes)),
            pressure_sender,
            pressure,
        })
    }

    pub fn set_resource_pressure(&self, pressure: ResourcePressure) {
        self.pressure_sender.send_replace(pressure);
    }

    pub async fn probe(
        &self,
        input: impl AsRef<Path>,
        cancellation: watch::Receiver<bool>,
    ) -> Result<MediaInfo, FfmpegError> {
        let _permit = self.acquire_slot(cancellation.clone()).await?;
        let input = canonical_input(input.as_ref()).await?;
        let args = vec![
            OsString::from("-v"),
            OsString::from("error"),
            OsString::from("-show_entries"),
            OsString::from(
                "format=duration,format_name,size,bit_rate:stream=codec_type,codec_name,width,height,avg_frame_rate,sample_rate,channels",
            ),
            OsString::from("-show_format"),
            OsString::from("-show_streams"),
            OsString::from("-of"),
            OsString::from("json"),
            input.as_os_str().to_os_string(),
        ];
        let output = run_process(
            &self.ffprobe_executable,
            "ffprobe",
            args,
            self.process_timeout,
            cancellation,
            ProcessOptions {
                stdout_limit: MAX_PROBE_OUTPUT_BYTES,
                library_directory: self.library_directory.as_deref(),
                output_limit: None,
            },
        )
        .await?;
        if !output.status.success() {
            return Err(process_failed("ffprobe", output));
        }
        if output.stdout_truncated {
            return Err(FfmpegError::ProbeOutputTooLarge);
        }
        media_info_from_probe(&output.stdout, &input).await
    }

    /// Combines the first video stream from one file with the first audio
    /// stream from another, copying both streams without re-encoding.
    pub async fn merge_audio_video(
        &self,
        video_input: impl AsRef<Path>,
        audio_input: impl AsRef<Path>,
        output: impl AsRef<Path>,
        cancellation: watch::Receiver<bool>,
    ) -> Result<MediaProcessOutput, FfmpegError> {
        let _permit = self.acquire_slot(cancellation.clone()).await?;
        let video = canonical_input(video_input.as_ref()).await?;
        let audio = canonical_input(audio_input.as_ref()).await?;
        let destination = resolve_destination(output.as_ref(), &video).await?;
        if same_path(&audio, &destination) {
            return Err(FfmpegError::InputOutputCollision);
        }
        let muxer = muxer_from_path(&destination).ok_or(FfmpegError::UnsupportedOperation)?;
        let temporary = temporary_output_path(&destination);
        let mut args = base_arguments();
        args.extend([
            OsString::from("-i"),
            video.as_os_str().to_os_string(),
            OsString::from("-i"),
            audio.as_os_str().to_os_string(),
            OsString::from("-map"),
            OsString::from("0:v:0"),
            OsString::from("-map"),
            OsString::from("1:a:0"),
            OsString::from("-c"),
            OsString::from("copy"),
            OsString::from("-f"),
            OsString::from(muxer),
            temporary.as_os_str().to_os_string(),
        ]);
        self.execute_to_destination(args, temporary, destination, cancellation)
            .await
    }

    pub async fn process(
        &self,
        request: MediaProcessRequest,
        cancellation: watch::Receiver<bool>,
    ) -> Result<MediaProcessOutput, FfmpegError> {
        let _permit = self.acquire_slot(cancellation.clone()).await?;
        let input = canonical_input(&request.input).await?;
        let destination = resolve_destination(&request.output, &input).await?;
        let operation = request.operation;
        let subtitles = match &operation {
            MediaOperation::MuxSubtitle { subtitle, .. } => {
                vec![canonical_input(subtitle).await?]
            }
            MediaOperation::MuxSubtitles { subtitles, .. } => {
                let mut canonical = Vec::with_capacity(subtitles.len());
                for subtitle in subtitles {
                    canonical.push(canonical_input(subtitle).await?);
                }
                canonical
            }
            _ => Vec::new(),
        };
        if subtitles.iter().any(|path| same_path(path, &destination)) {
            return Err(FfmpegError::InputOutputCollision);
        }
        let temporary = temporary_output_path(&destination);
        let args = build_process_arguments(
            &input,
            &temporary,
            &operation,
            &subtitles,
            request.metadata.as_ref(),
        )?;
        self.execute_to_destination(args, temporary, destination, cancellation)
            .await
    }

    async fn execute_to_destination(
        &self,
        args: Vec<OsString>,
        temporary: PathBuf,
        destination: PathBuf,
        cancellation: watch::Receiver<bool>,
    ) -> Result<MediaProcessOutput, FfmpegError> {
        let result = run_process(
            &self.ffmpeg_executable,
            "ffmpeg",
            args,
            self.process_timeout,
            cancellation,
            ProcessOptions {
                stdout_limit: 0,
                library_directory: self.library_directory.as_deref(),
                output_limit: Some((&temporary, self.max_output_bytes)),
            },
        )
        .await;
        let output = match result {
            Ok(output) if output.status.success() => output,
            Ok(output) => {
                let _ = tokio::fs::remove_file(&temporary).await;
                return Err(process_failed("ffmpeg", output));
            }
            Err(error) => {
                if let Err(cleanup_error) = tokio::fs::remove_file(&temporary).await
                    && cleanup_error.kind() != io::ErrorKind::NotFound
                {
                    return Err(FfmpegError::ProcessStart {
                        tool: "ffmpeg output cleanup",
                        message: cleanup_error.to_string(),
                    });
                }
                return Err(error);
            }
        };
        if !output.stderr.trim().is_empty() {
            warn!(diagnostic = %output.stderr.trim(), "FFmpeg completed with diagnostics");
        }
        let metadata = match tokio::fs::metadata(&temporary).await {
            Ok(metadata) => metadata,
            Err(error) => {
                let _ = tokio::fs::remove_file(&temporary).await;
                return Err(FfmpegError::ProcessStart {
                    tool: "ffmpeg output",
                    message: error.to_string(),
                });
            }
        };
        let size_bytes = metadata.len();
        if size_bytes == 0 {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(FfmpegError::ProcessFailed {
                tool: "ffmpeg",
                code: output.status.code(),
                diagnostic: "FFmpeg produced an empty output file".to_owned(),
            });
        }
        if size_bytes > self.max_output_bytes {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(FfmpegError::OutputTooLarge);
        }
        let hard_linked = match tokio::fs::hard_link(&temporary, &destination).await {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let _ = tokio::fs::remove_file(&temporary).await;
                return Err(FfmpegError::DestinationExists);
            }
            Err(error) => {
                if let Err(rename_error) = tokio::fs::rename(&temporary, &destination).await {
                    let _ = tokio::fs::remove_file(&temporary).await;
                    return Err(FfmpegError::ProcessStart {
                        tool: "ffmpeg output publication",
                        message: format!(
                            "hard link failed [{}]: {error}; rename failed [{}]: {rename_error}",
                            error.kind(),
                            rename_error.kind()
                        ),
                    });
                }
                false
            }
        };
        if hard_linked {
            tokio::fs::remove_file(&temporary).await.map_err(|error| {
                FfmpegError::ProcessStart {
                    tool: "ffmpeg temporary output cleanup",
                    message: error.to_string(),
                }
            })?;
        }
        Ok(MediaProcessOutput {
            destination,
            size_bytes,
        })
    }

    async fn acquire_slot(
        &self,
        mut cancellation: watch::Receiver<bool>,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, FfmpegError> {
        let mut pressure = self.pressure.clone();
        loop {
            if *cancellation.borrow_and_update() {
                return Err(FfmpegError::Cancelled);
            }
            if *pressure.borrow_and_update() == ResourcePressure::Critical {
                tokio::select! {
                    biased;
                    _ = cancellation.changed() => return Err(FfmpegError::Cancelled),
                    changed = pressure.changed() => {
                        if changed.is_err() {
                            return Err(FfmpegError::TaskFailed);
                        }
                    }
                }
                continue;
            }
            let permit = tokio::select! {
                biased;
                _ = cancellation.changed() => return Err(FfmpegError::Cancelled),
                changed = pressure.changed() => {
                    if changed.is_err() {
                        return Err(FfmpegError::TaskFailed);
                    }
                    continue;
                }
                permit = Arc::clone(&self.process_slots).acquire_owned() => {
                    permit.map_err(|_| FfmpegError::TaskFailed)?
                }
            };
            if *pressure.borrow_and_update() == ResourcePressure::Critical {
                drop(permit);
                continue;
            }
            return Ok(permit);
        }
    }
}

impl MediaProcessRequest {
    pub fn remux(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        container: MediaContainer,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::Remux { container },
            metadata: None,
        }
    }

    pub fn transcode(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        preset: TranscodePreset,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::Transcode { preset },
            metadata: None,
        }
    }

    pub fn mux_subtitle(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        container: MediaContainer,
        subtitle: impl Into<PathBuf>,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::MuxSubtitle {
                container,
                subtitle: subtitle.into(),
            },
            metadata: None,
        }
    }

    pub fn mux_subtitles(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        container: MediaContainer,
        subtitles: Vec<PathBuf>,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::MuxSubtitles {
                container,
                subtitles,
            },
            metadata: None,
        }
    }

    pub fn trim(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        container: MediaContainer,
        start: Duration,
        end: Option<Duration>,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::Trim {
                container,
                start,
                end,
            },
            metadata: None,
        }
    }

    pub fn extract_thumbnail(
        input: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
        seek: Option<Duration>,
    ) -> Self {
        Self {
            input: input.into(),
            output: output.into(),
            operation: MediaOperation::ExtractThumbnail { seek },
            metadata: None,
        }
    }

    pub fn with_metadata(mut self, metadata: MetadataOverride) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

pub fn write_metadata(path: &Path, metadata: &MetadataOverride) -> Result<(), FfmpegError> {
    if metadata.title.is_none()
        && metadata.artist.is_none()
        && metadata.album.is_none()
        && metadata.year.is_none()
        && metadata.comment.is_none()
    {
        return Ok(());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "mp3" => write_id3v2_tags(path, metadata),
        "m4a" | "aac" => {
            warn!(path = %path.display(), "iTunes atom metadata write is not supported; skipping");
            Ok(())
        }
        other => {
            warn!(path = %path.display(), ext = other, "metadata write skipped for unsupported format");
            Ok(())
        }
    }
}

fn write_id3v2_tags(path: &Path, metadata: &MetadataOverride) -> Result<(), FfmpegError> {
    use id3::{Tag, TagLike, Version};
    let mut tag = Tag::read_from_path(path).unwrap_or_default();
    if let Some(title) = &metadata.title {
        tag.set_title(title);
    }
    if let Some(artist) = &metadata.artist {
        tag.set_artist(artist);
    }
    if let Some(album) = &metadata.album {
        tag.set_album(album);
    }
    if let Some(year) = metadata.year {
        tag.set_year(year as i32);
    }
    if let Some(comment) = &metadata.comment {
        tag.add_frame(id3::frame::Comment {
            lang: "eng".to_owned(),
            description: String::new(),
            text: comment.clone(),
        });
    }
    tag.write_to_path(path, Version::Id3v24)
        .map_err(|error| FfmpegError::ProcessStart {
            tool: "ID3 metadata writer",
            message: error.to_string(),
        })
}

fn build_process_arguments(
    input: &Path,
    output: &Path,
    operation: &MediaOperation,
    subtitles: &[PathBuf],
    metadata: Option<&MetadataOverride>,
) -> Result<Vec<OsString>, FfmpegError> {
    let mut arguments = base_arguments();
    match operation {
        MediaOperation::Remux { container } => {
            arguments.push("-i".into());
            arguments.push(input.as_os_str().to_os_string());
            match container {
                MediaContainer::WebVtt | MediaContainer::SubRip => {
                    arguments.extend(["-map".into(), "0:s:0".into()]);
                    arguments.extend(["-c:s".into(), container.ffmpeg_muxer().into()]);
                }
                MediaContainer::Mp3
                | MediaContainer::Flac
                | MediaContainer::Wav
                | MediaContainer::Ogg => {
                    arguments.extend(["-map".into(), "0:a:0".into()]);
                    arguments.extend(["-c".into(), "copy".into()]);
                }
                MediaContainer::Yuv4mpegpipe => {
                    arguments.extend(["-map".into(), "0:v:0".into()]);
                    arguments.extend(["-c".into(), "copy".into()]);
                }
                _ => {
                    arguments.extend(["-map".into(), "0".into()]);
                    arguments.extend(["-c".into(), "copy".into()]);
                }
            }
            arguments.extend(["-f".into(), container.ffmpeg_muxer().into()]);
        }
        MediaOperation::Transcode { preset } => {
            arguments.push("-i".into());
            arguments.push(input.as_os_str().to_os_string());
            match preset {
                TranscodePreset::H264AacMp4 => {
                    let video_codec = if cfg!(target_os = "android") {
                        "h264_mediacodec"
                    } else {
                        "libopenh264"
                    };
                    arguments.extend(["-map".into(), "0:v:0?".into()]);
                    arguments.extend(["-map".into(), "0:a:0?".into()]);
                    arguments.extend(["-c:v".into(), video_codec.into()]);
                    arguments.extend(["-c:a".into(), "aac".into()]);
                    arguments.extend(["-b:a".into(), "128k".into()]);
                    arguments.extend(["-f".into(), "mp4".into()]);
                }
                TranscodePreset::HevcAacMp4 => {
                    let video_codec = if cfg!(target_os = "android") {
                        "hevc_mediacodec"
                    } else {
                        "libx265"
                    };
                    arguments.extend(["-map".into(), "0:v:0?".into()]);
                    arguments.extend(["-map".into(), "0:a:0?".into()]);
                    arguments.extend(["-c:v".into(), video_codec.into()]);
                    arguments.extend(["-c:a".into(), "aac".into()]);
                    arguments.extend(["-b:a".into(), "128k".into()]);
                    arguments.extend(["-f".into(), "mp4".into()]);
                }
                TranscodePreset::Vp9OpusWebM => {
                    arguments.extend(["-map".into(), "0:v:0?".into()]);
                    arguments.extend(["-map".into(), "0:a:0?".into()]);
                    arguments.extend(["-c:v".into(), "libvpx-vp9".into()]);
                    arguments.extend(["-b:v".into(), "0".into()]);
                    arguments.extend(["-crf".into(), "30".into()]);
                    arguments.extend(["-c:a".into(), "libopus".into()]);
                    arguments.extend(["-b:a".into(), "128k".into()]);
                    arguments.extend(["-f".into(), "webm".into()]);
                }
                TranscodePreset::Mp3Audio => {
                    arguments.extend(["-map".into(), "0:a:0".into()]);
                    arguments.push("-vn".into());
                    arguments.extend(["-c:a".into(), "libmp3lame".into()]);
                    arguments.extend(["-q:a".into(), "2".into()]);
                    arguments.extend(["-f".into(), "mp3".into()]);
                }
                TranscodePreset::FlacAudio => {
                    arguments.extend(["-map".into(), "0:a:0".into()]);
                    arguments.push("-vn".into());
                    arguments.extend(["-c:a".into(), "flac".into()]);
                    arguments.extend(["-f".into(), "flac".into()]);
                }
                TranscodePreset::WavAudio => {
                    arguments.extend(["-map".into(), "0:a:0".into()]);
                    arguments.push("-vn".into());
                    arguments.extend(["-c:a".into(), "pcm_s16le".into()]);
                    arguments.extend(["-f".into(), "wav".into()]);
                }
            }
        }
        MediaOperation::MuxSubtitle { container, .. } => {
            let subtitle = subtitles.first().ok_or(FfmpegError::InvalidInput)?;
            arguments.extend([
                "-i".into(),
                input.as_os_str().to_os_string(),
                "-i".into(),
                subtitle.as_os_str().to_os_string(),
                "-map".into(),
                "0".into(),
                "-map".into(),
                "1:s:0".into(),
                "-c".into(),
                "copy".into(),
            ]);
            if *container == MediaContainer::Mp4 {
                arguments.extend(["-c:s".into(), "mov_text".into()]);
            }
            arguments.extend(["-f".into(), container.ffmpeg_muxer().into()]);
        }
        MediaOperation::MuxSubtitles { container, .. } => {
            if subtitles.is_empty() || subtitles.len() > 32 {
                return Err(FfmpegError::InvalidConfiguration);
            }
            arguments.extend(["-i".into(), input.as_os_str().to_os_string()]);
            for subtitle in subtitles {
                arguments.extend(["-i".into(), subtitle.as_os_str().to_os_string()]);
            }
            arguments.extend(["-map".into(), "0".into()]);
            for index in 1..=subtitles.len() {
                arguments.extend(["-map".into(), format!("{index}:s:0").into()]);
            }
            arguments.extend(["-c".into(), "copy".into()]);
            if *container == MediaContainer::Mp4 {
                arguments.extend(["-c:s".into(), "mov_text".into()]);
            }
            arguments.extend(["-f".into(), container.ffmpeg_muxer().into()]);
        }
        MediaOperation::RemoveSegments {
            container,
            duration,
            segments,
            has_video,
            has_audio,
        } => {
            if !*has_video && !*has_audio {
                return Err(FfmpegError::InvalidInput);
            }
            let kept = kept_media_ranges(*duration, segments)?;
            let mut filters = Vec::new();
            let mut concat_inputs = Vec::new();
            for (index, range) in kept.iter().enumerate() {
                if *has_video {
                    filters.push(format!(
                        "[0:v:0]trim=start={}:end={},setpts=PTS-STARTPTS[v{index}]",
                        format_duration(range.start),
                        format_duration(range.end)
                    ));
                    concat_inputs.push(format!("[v{index}]"));
                }
                if *has_audio {
                    filters.push(format!(
                        "[0:a:0]atrim=start={}:end={},asetpts=PTS-STARTPTS[a{index}]",
                        format_duration(range.start),
                        format_duration(range.end)
                    ));
                    concat_inputs.push(format!("[a{index}]"));
                }
            }
            let video_streams = usize::from(*has_video);
            let audio_streams = usize::from(*has_audio);
            let outputs = match (*has_video, *has_audio) {
                (true, true) => "[vout][aout]",
                (true, false) => "[vout]",
                (false, true) => "[aout]",
                (false, false) => return Err(FfmpegError::InvalidInput),
            };
            filters.push(format!(
                "{}concat=n={}:v={video_streams}:a={audio_streams}{outputs}",
                concat_inputs.join(""),
                kept.len()
            ));
            arguments.extend([
                "-i".into(),
                input.as_os_str().to_os_string(),
                "-filter_complex".into(),
                filters.join(";").into(),
            ]);
            if *has_video {
                arguments.extend([
                    "-map".into(),
                    "[vout]".into(),
                    "-c:v".into(),
                    if cfg!(target_os = "android") {
                        "h264_mediacodec".into()
                    } else {
                        "libopenh264".into()
                    },
                ]);
            }
            if *has_audio {
                arguments.extend([
                    "-map".into(),
                    "[aout]".into(),
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "128k".into(),
                ]);
            }
            arguments.extend(["-f".into(), container.ffmpeg_muxer().into()]);
        }
        MediaOperation::Trim {
            container,
            start,
            end,
        } => {
            if end.is_some_and(|duration| duration.is_zero()) {
                return Err(FfmpegError::InvalidConfiguration);
            }
            arguments.extend(["-ss".into(), format_duration(*start).into()]);
            arguments.extend(["-i".into(), input.as_os_str().to_os_string()]);
            if let Some(duration) = end {
                arguments.extend(["-t".into(), format_duration(*duration).into()]);
            }
            arguments.extend(["-map".into(), "0".into()]);
            arguments.extend(["-c".into(), "copy".into()]);
            arguments.extend(["-f".into(), container.ffmpeg_muxer().into()]);
        }
        MediaOperation::ExtractThumbnail { seek } => {
            if let Some(seek) = seek {
                arguments.extend(["-ss".into(), format_duration(*seek).into()]);
            }
            arguments.extend([
                "-i".into(),
                input.as_os_str().to_os_string(),
                "-map".into(),
                "0:v:0".into(),
                "-frames:v".into(),
                "1".into(),
            ]);
        }
    }
    if let Some(metadata) = metadata {
        append_metadata_arguments(&mut arguments, metadata);
    }
    arguments.push(output.as_os_str().to_os_string());
    Ok(arguments)
}

fn kept_media_ranges(
    duration: Duration,
    segments: &[MediaTimeRange],
) -> Result<Vec<MediaTimeRange>, FfmpegError> {
    if duration.is_zero() || segments.is_empty() || segments.len() > 1_000 {
        return Err(FfmpegError::InvalidConfiguration);
    }
    let mut segments = segments.to_vec();
    segments.sort_by_key(|segment| segment.start);
    let mut kept = Vec::new();
    let mut cursor = Duration::ZERO;
    for segment in segments {
        if segment.start >= segment.end || segment.start >= duration {
            continue;
        }
        let start = segment.start.min(duration);
        let end = segment.end.min(duration);
        if start > cursor {
            kept.push(MediaTimeRange {
                start: cursor,
                end: start,
            });
        }
        cursor = cursor.max(end);
    }
    if cursor < duration {
        kept.push(MediaTimeRange {
            start: cursor,
            end: duration,
        });
    }
    if kept.is_empty() {
        return Err(FfmpegError::UnsupportedOperation);
    }
    Ok(kept)
}

fn base_arguments() -> Vec<OsString> {
    vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-loglevel".into(),
        "error".into(),
        "-n".into(),
    ]
}

fn append_metadata_arguments(arguments: &mut Vec<OsString>, metadata: &MetadataOverride) {
    let mut entries = Vec::new();
    if let Some(title) = &metadata.title {
        entries.push(("title", title.clone()));
    }
    if let Some(artist) = &metadata.artist {
        entries.push(("artist", artist.clone()));
    }
    if let Some(album) = &metadata.album {
        entries.push(("album", album.clone()));
    }
    if let Some(year) = metadata.year {
        entries.push(("date", year.to_string()));
    }
    if let Some(comment) = &metadata.comment {
        entries.push(("comment", comment.clone()));
    }
    for (key, value) in entries {
        arguments.extend(["-metadata".into(), format!("{key}={value}").into()]);
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let nanos = duration.subsec_nanos();
    if nanos == 0 {
        seconds.to_string()
    } else {
        format!("{seconds}.{nanos:09}")
            .trim_end_matches('0')
            .to_owned()
    }
}

fn muxer_from_path(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mp4" | "m4a" => Some("mp4"),
        "mkv" => Some("matroska"),
        _ => None,
    }
}

fn temporary_output_path(destination: &Path) -> PathBuf {
    let mut name = OsString::from(".fetchx-");
    name.push(Uuid::new_v4().to_string());
    if let Some(extension) = destination.extension() {
        name.push(".");
        name.push(extension);
    }
    destination
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(name)
}

fn default_executable_name(name: &str) -> &'static str {
    if cfg!(windows) {
        match name {
            "ffmpeg" => "ffmpeg.exe",
            _ => "ffprobe.exe",
        }
    } else {
        match name {
            "ffmpeg" => "ffmpeg",
            _ => "ffprobe",
        }
    }
}

fn sibling_probe_executable(ffmpeg: &Path) -> Option<PathBuf> {
    let parent = ffmpeg.parent()?;
    let extension = ffmpeg.extension();
    let is_ffmpeg_name = ffmpeg
        .file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("ffmpeg"));
    if !is_ffmpeg_name || parent.as_os_str().is_empty() {
        return None;
    }
    let probe_name = if extension.is_some() {
        OsString::from("ffprobe.exe")
    } else {
        OsString::from("ffprobe")
    };
    let candidate = parent.join(probe_name);
    candidate.is_file().then_some(candidate)
}

async fn run_process(
    executable: &Path,
    tool: &'static str,
    arguments: Vec<OsString>,
    process_timeout: Duration,
    mut cancellation: watch::Receiver<bool>,
    options: ProcessOptions<'_>,
) -> Result<ProcessOutput, FfmpegError> {
    if *cancellation.borrow_and_update() {
        return Err(FfmpegError::Cancelled);
    }

    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(if options.stdout_limit == 0 {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(library_directory) = options.library_directory {
        let variable = if cfg!(windows) {
            "PATH"
        } else if cfg!(target_os = "macos") {
            "DYLD_LIBRARY_PATH"
        } else {
            "LD_LIBRARY_PATH"
        };
        let mut paths = vec![library_directory.to_path_buf()];
        if let Some(existing) = std::env::var_os(variable) {
            paths.extend(std::env::split_paths(&existing));
        }
        let library_path =
            std::env::join_paths(paths).map_err(|error| FfmpegError::ProcessStart {
                tool,
                message: error.to_string(),
            })?;
        command.env(variable, library_path);
    }
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            FfmpegError::ExecutableNotFound(tool)
        } else {
            FfmpegError::ProcessStart {
                tool,
                message: error.to_string(),
            }
        }
    })?;
    let stdout_reader = child
        .stdout
        .take()
        .map(|stdout| tokio::spawn(read_capped(stdout, options.stdout_limit)));
    let stderr_reader = child
        .stderr
        .take()
        .map(|stderr| tokio::spawn(read_capped(stderr, MAX_PROCESS_DIAGNOSTIC_BYTES)));
    let deadline = Instant::now() + process_timeout;
    let mut cancellation_open = true;
    let status = loop {
        if let Some((path, maximum)) = options.output_limit {
            match tokio::fs::metadata(path).await {
                Ok(metadata) if metadata.len() > maximum => {
                    terminate_child(&mut child, tool).await?;
                    let _ = await_reader(stdout_reader).await?;
                    let _ = await_reader(stderr_reader).await?;
                    return Err(FfmpegError::OutputTooLarge);
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    terminate_child(&mut child, tool).await?;
                    return Err(FfmpegError::ProcessStart {
                        tool,
                        message: error.to_string(),
                    });
                }
            }
        }
        tokio::select! {
            status = child.wait() => {
                break status.map_err(|error| FfmpegError::ProcessStart {
                    tool,
                    message: error.to_string(),
                })?;
            }
            changed = cancellation.changed(), if cancellation_open => {
                match changed {
                    Ok(()) if *cancellation.borrow_and_update() => {
                        terminate_child(&mut child, tool).await?;
                        let _ = await_reader(stdout_reader).await?;
                        let _ = await_reader(stderr_reader).await?;
                        return Err(FfmpegError::Cancelled);
                    }
                    Ok(()) => {}
                    Err(_) => cancellation_open = false,
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                terminate_child(&mut child, tool).await?;
                let _ = await_reader(stdout_reader).await?;
                let _ = await_reader(stderr_reader).await?;
                return Err(FfmpegError::TaskTimeout);
            }
            _ = sleep(Duration::from_millis(100)) => {}
        }
    };
    let stdout = await_reader(stdout_reader).await?;
    let stderr = await_reader(stderr_reader).await?;
    Ok(ProcessOutput {
        status,
        stdout: stdout.bytes,
        stdout_truncated: stdout.truncated,
        stderr: String::from_utf8_lossy(&stderr.bytes).into_owned(),
    })
}

struct CappedBytes {
    bytes: Vec<u8>,
    truncated: bool,
}

async fn read_capped<R>(mut reader: R, maximum: usize) -> io::Result<CappedBytes>
where
    R: AsyncRead + Unpin,
{
    let mut bytes = Vec::with_capacity(maximum.min(8192));
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(bytes.len());
        let kept = read.min(remaining);
        bytes.extend_from_slice(&buffer[..kept]);
        truncated |= kept < read;
    }
    Ok(CappedBytes { bytes, truncated })
}

async fn await_reader(
    reader: Option<tokio::task::JoinHandle<io::Result<CappedBytes>>>,
) -> Result<CappedBytes, FfmpegError> {
    match reader {
        Some(reader) => reader
            .await
            .map_err(|_| FfmpegError::TaskFailed)?
            .map_err(|error| FfmpegError::ProcessStart {
                tool: "FFmpeg output reader",
                message: error.to_string(),
            }),
        None => Ok(CappedBytes {
            bytes: Vec::new(),
            truncated: false,
        }),
    }
}

async fn terminate_child(child: &mut Child, tool: &'static str) -> Result<(), FfmpegError> {
    if child
        .try_wait()
        .map_err(|error| FfmpegError::ProcessStart {
            tool,
            message: error.to_string(),
        })?
        .is_some()
    {
        return Ok(());
    }
    if let Err(error) = child.start_kill() {
        if child
            .try_wait()
            .map_err(|wait_error| FfmpegError::ProcessStart {
                tool,
                message: wait_error.to_string(),
            })?
            .is_some()
        {
            return Ok(());
        }
        return Err(FfmpegError::ProcessStart {
            tool,
            message: error.to_string(),
        });
    }
    child
        .wait()
        .await
        .map(|_| ())
        .map_err(|error| FfmpegError::ProcessStart {
            tool,
            message: error.to_string(),
        })
}

fn process_failed(tool: &'static str, output: ProcessOutput) -> FfmpegError {
    let mut diagnostic = output.stderr.trim().to_owned();
    if output.stdout_truncated {
        diagnostic.push_str(" [output truncated]");
    }
    if diagnostic.is_empty() {
        diagnostic.push_str("no diagnostic output");
    }
    FfmpegError::ProcessFailed {
        tool,
        code: output.status.code(),
        diagnostic,
    }
}

async fn media_info_from_probe(output: &[u8], input: &Path) -> Result<MediaInfo, FfmpegError> {
    let value: Value =
        serde_json::from_slice(output).map_err(|_| FfmpegError::InvalidProbeOutput)?;
    let format = value.get("format").unwrap_or(&Value::Null);
    let streams = value
        .get("streams")
        .and_then(Value::as_array)
        .ok_or(FfmpegError::InvalidProbeOutput)?
        .iter()
        .map(media_stream_from_probe)
        .collect();
    let file_size = tokio::fs::metadata(input)
        .await
        .map_err(|_| FfmpegError::InvalidInput)?
        .len();
    Ok(MediaInfo {
        duration: format
            .get("duration")
            .and_then(value_as_f64)
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()),
        format_name: format
            .get("format_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        size_bytes: format
            .get("size")
            .and_then(value_as_u64)
            .or(Some(file_size)),
        bit_rate_bits_per_second: format.get("bit_rate").and_then(value_as_u64),
        streams,
    })
}

fn media_stream_from_probe(stream: &Value) -> MediaStream {
    let kind = match stream.get("codec_type").and_then(Value::as_str) {
        Some("video") => MediaStreamKind::Video,
        Some("audio") => MediaStreamKind::Audio,
        Some("subtitle") => MediaStreamKind::Subtitle,
        Some("data") => MediaStreamKind::Data,
        Some("attachment") => MediaStreamKind::Attachment,
        _ => MediaStreamKind::Other,
    };
    MediaStream {
        kind,
        codec: stream
            .get("codec_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        width: stream
            .get("width")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        height: stream
            .get("height")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        frame_rate: stream
            .get("avg_frame_rate")
            .and_then(Value::as_str)
            .and_then(parse_frame_rate),
        sample_rate_hz: stream
            .get("sample_rate")
            .and_then(value_as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        channels: stream
            .get("channels")
            .and_then(Value::as_u64)
            .and_then(|value| u16::try_from(value).ok()),
    }
}

fn value_as_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|value| value.parse().ok()))
}

fn value_as_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|value| value.parse().ok()))
}

fn parse_frame_rate(value: &str) -> Option<FrameRate> {
    let (numerator, denominator) = value.split_once('/')?;
    let numerator = numerator.parse().ok()?;
    let denominator = denominator.parse().ok()?;
    (denominator > 0).then_some(FrameRate {
        numerator,
        denominator,
    })
}

async fn canonical_input(path: &Path) -> Result<PathBuf, FfmpegError> {
    let canonical = tokio::fs::canonicalize(path)
        .await
        .map_err(|_| FfmpegError::InvalidInput)?;
    let metadata = tokio::fs::metadata(&canonical)
        .await
        .map_err(|_| FfmpegError::InvalidInput)?;
    if !metadata.is_file() {
        return Err(FfmpegError::InvalidInput);
    }
    Ok(canonical)
}

async fn resolve_destination(path: &Path, input: &Path) -> Result<PathBuf, FfmpegError> {
    let file_name = path
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or(FfmpegError::InvalidOutput)?;
    if file_name == "." || file_name == ".." {
        return Err(FfmpegError::InvalidOutput);
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = match parent {
        Some(parent) => tokio::fs::canonicalize(parent)
            .await
            .map_err(|_| FfmpegError::InvalidOutput)?,
        None => tokio::fs::canonicalize(".")
            .await
            .map_err(|_| FfmpegError::InvalidOutput)?,
    };
    let destination = parent.join(file_name);
    if same_path(input, &destination) {
        return Err(FfmpegError::InputOutputCollision);
    }
    match tokio::fs::symlink_metadata(&destination).await {
        Ok(_) => return Err(FfmpegError::DestinationExists),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(FfmpegError::InvalidOutput),
    }
    Ok(destination)
}

#[cfg(windows)]
fn same_path(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(not(windows))]
fn same_path(left: &Path, right: &Path) -> bool {
    left == right
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use tempfile::tempdir;
    use tokio::sync::watch;

    use super::*;

    fn generate_fixture(arguments: &[&str]) {
        let ffmpeg = default_executable_name("ffmpeg");
        let Ok(output) = Command::new(ffmpeg).arg("-version").output() else {
            return;
        };
        if !output.status.success() {
            return;
        }
        let output = Command::new(ffmpeg)
            .args(arguments)
            .output()
            .expect("FFmpeg must be installed for media integration tests");
        assert!(
            output.status.success(),
            "fixture generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[tokio::test]
    async fn real_ffmpeg_merges_streams_and_enforces_output_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let ffmpeg = default_executable_name("ffmpeg");
        let ffprobe = default_executable_name("ffprobe");
        let ffmpeg_available = Command::new(ffmpeg)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success());
        let ffprobe_available = Command::new(ffprobe)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success());
        if !ffmpeg_available || !ffprobe_available {
            return Ok(());
        }
        let directory = tempdir()?;
        let video = directory.path().join("video.mp4");
        let audio = directory.path().join("audio.m4a");
        let output = directory.path().join("merged.mkv");
        generate_fixture(&[
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:r=10:d=0.4",
            "-an",
            "-c:v",
            "mpeg4",
            video.to_str().ok_or("non-UTF8 fixture path")?,
        ]);
        generate_fixture(&[
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=0.4",
            "-vn",
            "-c:a",
            "aac",
            audio.to_str().ok_or("non-UTF8 fixture path")?,
        ]);

        let processor = FfmpegProcessor::initialize(FfmpegConfig::new()).await?;
        let (_cancel_sender, cancellation) = watch::channel(false);
        let video_info = processor.probe(&video, cancellation.clone()).await?;
        assert!(
            video_info
                .streams
                .iter()
                .any(|stream| stream.kind == MediaStreamKind::Video)
        );
        let audio_info = processor.probe(&audio, cancellation.clone()).await?;
        assert!(
            audio_info
                .streams
                .iter()
                .any(|stream| stream.kind == MediaStreamKind::Audio)
        );

        let merged = processor
            .merge_audio_video(&video, &audio, &output, cancellation.clone())
            .await?;
        assert_eq!(merged.destination, output);
        assert!(merged.size_bytes > 0);
        let merged_info = processor.probe(&output, cancellation.clone()).await?;
        assert!(
            merged_info
                .streams
                .iter()
                .any(|stream| stream.kind == MediaStreamKind::Video)
        );
        assert!(
            merged_info
                .streams
                .iter()
                .any(|stream| stream.kind == MediaStreamKind::Audio)
        );

        let limited_output = directory.path().join("limited.mkv");
        let limited =
            FfmpegProcessor::initialize(FfmpegConfig::new().with_max_output_bytes(1)).await?;
        assert!(matches!(
            limited
                .merge_audio_video(&video, &audio, &limited_output, cancellation)
                .await,
            Err(FfmpegError::OutputTooLarge)
        ));
        assert!(!tokio::fs::try_exists(limited_output).await?);
        Ok(())
    }

    #[test]
    fn ffmpeg_arguments_keep_paths_as_individual_arguments() {
        let input = PathBuf::from("file with spaces.mp4");
        let output = PathBuf::from("output with spaces.mkv");
        let args = build_process_arguments(
            &input,
            &output,
            &MediaOperation::Remux {
                container: MediaContainer::Matroska,
            },
            &[],
            None,
        )
        .expect("arguments");
        assert!(args.contains(&input.into_os_string()));
        assert!(args.contains(&output.into_os_string()));
        assert!(!args.iter().any(|arg| arg.to_string_lossy().contains('"')));
    }

    #[test]
    fn subtitle_mux_preserves_multiple_tracks_and_metadata() {
        let subtitles = vec![
            PathBuf::from("captions en.srt"),
            PathBuf::from("captions fr.srt"),
        ];
        let args = build_process_arguments(
            Path::new("input.mp4"),
            Path::new("output.mp4"),
            &MediaOperation::MuxSubtitles {
                container: MediaContainer::Mp4,
                subtitles: subtitles.clone(),
            },
            &subtitles,
            Some(&MetadataOverride {
                title: Some("A video".to_owned()),
                ..MetadataOverride::default()
            }),
        )
        .expect("subtitle arguments");
        assert!(args.contains(&"1:s:0".into()));
        assert!(args.contains(&"2:s:0".into()));
        assert!(args.contains(&"title=A video".into()));
        assert!(args.contains(&"mov_text".into()));
    }

    #[test]
    fn sponsorblock_ranges_generate_a_bounded_media_concat_filter() {
        let args = build_process_arguments(
            Path::new("input.mp4"),
            Path::new("output.mp4"),
            &MediaOperation::RemoveSegments {
                container: MediaContainer::Mp4,
                duration: Duration::from_secs(12),
                segments: vec![MediaTimeRange {
                    start: Duration::from_secs(4),
                    end: Duration::from_secs(7),
                }],
                has_video: true,
                has_audio: true,
            },
            &[],
            None,
        )
        .expect("segment removal arguments");
        let filter = args
            .iter()
            .position(|argument| argument == "-filter_complex")
            .map(|index| args[index + 1].to_string_lossy())
            .expect("filter graph");
        assert!(filter.contains("trim=start=0:end=4"));
        assert!(filter.contains("trim=start=7:end=12"));
        assert!(filter.contains("concat=n=2:v=1:a=1"));
    }

    #[test]
    fn kept_ranges_merge_overlaps_and_reject_removing_all_media() {
        let kept = kept_media_ranges(
            Duration::from_secs(10),
            &[
                MediaTimeRange {
                    start: Duration::from_secs(2),
                    end: Duration::from_secs(5),
                },
                MediaTimeRange {
                    start: Duration::from_secs(4),
                    end: Duration::from_secs(7),
                },
            ],
        )
        .expect("remaining media");
        assert_eq!(
            kept,
            [
                MediaTimeRange {
                    start: Duration::ZERO,
                    end: Duration::from_secs(2),
                },
                MediaTimeRange {
                    start: Duration::from_secs(7),
                    end: Duration::from_secs(10),
                }
            ]
        );
        assert!(matches!(
            kept_media_ranges(
                Duration::from_secs(10),
                &[MediaTimeRange {
                    start: Duration::ZERO,
                    end: Duration::from_secs(10),
                }]
            ),
            Err(FfmpegError::UnsupportedOperation)
        ));
    }

    #[test]
    fn h264_and_hevc_presets_request_actual_video_encoding() {
        for (preset, expected_codec) in [
            (
                TranscodePreset::H264AacMp4,
                if cfg!(target_os = "android") {
                    "h264_mediacodec"
                } else {
                    "libopenh264"
                },
            ),
            (
                TranscodePreset::HevcAacMp4,
                if cfg!(target_os = "android") {
                    "hevc_mediacodec"
                } else {
                    "libx265"
                },
            ),
        ] {
            let args = build_process_arguments(
                Path::new("input.mp4"),
                Path::new("output.mp4"),
                &MediaOperation::Transcode { preset },
                &[],
                None,
            )
            .expect("transcode arguments");
            let codec_index = args
                .iter()
                .position(|argument| argument == "-c:v")
                .expect("video codec option");
            assert_eq!(args[codec_index + 1], expected_codec);
            assert!(!args.iter().any(|argument| argument == "copy"));
        }
    }
}
