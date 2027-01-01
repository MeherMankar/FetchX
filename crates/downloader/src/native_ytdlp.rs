use std::{
    ffi::OsString,
    fs,
    ops::ControlFlow,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use fetchx_models::YtDlpAudioFormat;
use serde::Deserialize;
use tokio::sync::{mpsc, watch};
use yt_dlp_rs::{
    CookieJar, DownloadControl, DownloadOptions, Error as NativeYtDlpError, ExtractResult,
    ExtractionOptions, HttpOptions, Interrupt, RequestScope, SubtitleConversion, SubtitleOptions,
    VideoInfo, YoutubeDl, YoutubeOptions, subtitle_paths,
};

use crate::{
    FfmpegConfig, FfmpegError, FfmpegProcessor, MediaProcessRequest, TranscodePreset, YtDlpError,
    YtDlpFormat, YtDlpProcessExit, YtDlpProcessRunner, YtDlpRunnerEvent, YtDlpRunnerFuture,
};

const NATIVE_VERSION: &str = "yt-dlp-rs 1.0.0-rc.2 (yt-dlp 2026.10.26)";
const MAX_DISCOVERED_FORMATS: usize = 100;
const PROGRESS_PREFIX: &str = "FETCHX_PROGRESS|";
const MAX_EXPIRED_URL_REFRESHES: usize = 1;

#[derive(Clone, Debug)]
struct NativeYtDlpRequest {
    url: String,
    workspace: PathBuf,
    format: Option<String>,
    rate_limit: Option<u64>,
    audio_format: Option<YtDlpAudioFormat>,
    write_subtitles: bool,
    write_auto_subtitles: bool,
    subtitle_languages: Option<String>,
    subtitle_conversion: Option<String>,
    embed_metadata: bool,
    embed_subtitles: bool,
    sponsorblock_remove: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, serde::Serialize)]
struct NativeExtractedMetadata {
    video_id: String,
    title: String,
    description: Option<String>,
    extractor_key: String,
}

#[derive(Clone, Debug)]
pub struct NativeYtDlpProcessRunner {
    ffmpeg_config: FfmpegConfig,
}

impl Default for NativeYtDlpProcessRunner {
    fn default() -> Self {
        Self::new(FfmpegConfig::new())
    }
}

impl NativeYtDlpProcessRunner {
    pub fn new(ffmpeg_config: FfmpegConfig) -> Self {
        Self { ffmpeg_config }
    }
}

impl YtDlpProcessRunner for NativeYtDlpProcessRunner {
    fn uses_native_postprocessing(&self) -> bool {
        true
    }

    fn validate_version<'a>(
        &'a self,
        _executable: &'a Path,
        _timeout: Duration,
    ) -> YtDlpRunnerFuture<'a, Result<String, YtDlpError>> {
        Box::pin(async { Ok(NATIVE_VERSION.to_owned()) })
    }

    fn run<'a>(
        &'a self,
        _executable: &'a Path,
        arguments: &'a [OsString],
        mut stop: watch::Receiver<bool>,
        events: mpsc::Sender<YtDlpRunnerEvent>,
    ) -> YtDlpRunnerFuture<'a, Result<YtDlpProcessExit, YtDlpError>> {
        let request = match parse_request(arguments) {
            Ok(request) => request,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let ffmpeg_config = self.ffmpeg_config.clone();
        Box::pin(async move {
            let interrupt = Interrupt::new();
            let worker_interrupt = interrupt.clone();
            let worker =
                tokio::task::spawn_blocking(move || run_request(request, worker_interrupt, events));
            tokio::pin!(worker);

            if *stop.borrow_and_update() {
                interrupt.cancel();
            }
            let audio_conversion = loop {
                tokio::select! {
                    result = &mut worker => {
                        match result {
                            Ok(Ok(conversion)) => break conversion,
                            Ok(Err(_)) if interrupt.is_requested() => {
                                return Ok(YtDlpProcessExit { success: false, code: Some(130) });
                            }
                            Ok(Err(error)) => return Err(error),
                            Err(_) => return Err(YtDlpError::RuntimeFailure(
                                "native yt-dlp worker terminated unexpectedly".into(),
                            )),
                        }
                    }
                    changed = stop.changed() => {
                        if changed.is_err() || *stop.borrow_and_update() {
                            interrupt.cancel();
                            return match worker.await {
                                Ok(Err(_)) | Ok(Ok(_)) => {
                                    Ok(YtDlpProcessExit { success: false, code: Some(130) })
                                }
                                Err(_) => Err(YtDlpError::RuntimeFailure(
                                    "native yt-dlp worker terminated unexpectedly during cancellation".into(),
                                )),
                            };
                        }
                    }
                }
            };
            if let Some((source, destination)) = audio_conversion {
                let processor = FfmpegProcessor::initialize(ffmpeg_config)
                    .await
                    .map_err(map_ffmpeg_error)?;
                let request = MediaProcessRequest::transcode(
                    &source,
                    &destination,
                    TranscodePreset::Mp3Audio,
                );
                processor
                    .process(request, stop.clone())
                    .await
                    .map_err(map_audio_conversion_error)?;
                tokio::fs::remove_file(source).await.map_err(|error| {
                    crate::ytdlp::staged_runtime_failure("audio_conversion", error.to_string())
                })?;
            }
            Ok(YtDlpProcessExit {
                success: true,
                code: Some(0),
            })
        })
    }

    fn discover_formats<'a>(
        &'a self,
        _executable: &'a Path,
        url: &'a str,
        command_timeout: Duration,
    ) -> YtDlpRunnerFuture<'a, Result<Vec<YtDlpFormat>, YtDlpError>> {
        let url = url.to_owned();
        Box::pin(discover_formats_async(
            url,
            command_timeout,
            None,
            Vec::new(),
        ))
    }

    fn discover_formats_with_options<'a>(
        &'a self,
        _executable: &'a Path,
        url: &'a str,
        command_timeout: Duration,
        options: &'a fetchx_media_extractor::ytdlp::RunnerOptions<'a>,
    ) -> YtDlpRunnerFuture<'a, Result<Vec<YtDlpFormat>, YtDlpError>> {
        Box::pin(discover_formats_async(
            url.to_owned(),
            command_timeout,
            options.cookie_file.map(PathBuf::from),
            options.extra_headers.to_vec(),
        ))
    }
}

async fn discover_formats_async(
    url: String,
    command_timeout: Duration,
    cookie_file: Option<PathBuf>,
    extra_headers: Vec<(String, String)>,
) -> Result<Vec<YtDlpFormat>, YtDlpError> {
    fetchx_media_extractor::is_safe_media_url(&url).map_err(|_| YtDlpError::InvalidUrl)?;
    let interrupt = Interrupt::new();
    let worker_interrupt = interrupt.clone();
    let mut worker = tokio::task::spawn_blocking(move || {
        discover_formats(&url, worker_interrupt, cookie_file, extra_headers)
    });
    tokio::select! {
        result = &mut worker => match result {
            Ok(result) => result,
            Err(_) => Err(YtDlpError::RuntimeFailure(
                "native yt-dlp format discovery worker terminated unexpectedly".into(),
            )),
        },
        _ = tokio::time::sleep(command_timeout) => {
            interrupt.cancel();
            let _ = worker.await;
            Err(YtDlpError::FormatDiscoveryTimeout)
        }
    }
}

fn parse_request(arguments: &[OsString]) -> Result<NativeYtDlpRequest, YtDlpError> {
    let mut format = None;
    let mut rate_limit = None;
    let mut audio_format = None;
    let mut write_subtitles = false;
    let mut write_auto_subtitles = false;
    let mut subtitle_languages = None;
    let mut subtitle_conversion = None;
    let mut embed_metadata = false;
    let mut embed_subtitles = false;
    let mut sponsorblock_remove = None;
    let mut workspace = None;
    let mut url = None;
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].to_string_lossy();
        match argument.as_ref() {
            "--" => {
                url = arguments
                    .get(index + 1)
                    .map(|value| value.to_string_lossy().into_owned());
                break;
            }
            "--format" => {
                format = arguments
                    .get(index + 1)
                    .map(|value| value.to_string_lossy().into_owned());
                index += 1;
            }
            "--paths" => {
                let path = arguments
                    .get(index + 1)
                    .ok_or(YtDlpError::WorkspaceUnavailable)?
                    .to_string_lossy();
                workspace = path
                    .strip_prefix("home:")
                    .map(PathBuf::from)
                    .filter(|path| !path.as_os_str().is_empty());
                index += 1;
            }
            "--limit-rate" => {
                rate_limit = Some(
                    arguments
                        .get(index + 1)
                        .ok_or_else(|| {
                            YtDlpError::RuntimeFailure(
                                "native yt-dlp received a limit-rate option without a value".into(),
                            )
                        })?
                        .to_string_lossy()
                        .parse()
                        .map_err(|_| {
                            YtDlpError::RuntimeFailure(
                                "native yt-dlp received an invalid limit-rate value".into(),
                            )
                        })?,
                );
                index += 1;
            }
            "--audio-format" => {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| {
                        YtDlpError::RuntimeFailure(
                            "native yt-dlp received an audio-format option without a value".into(),
                        )
                    })?
                    .to_string_lossy();
                audio_format = Some(
                    YtDlpAudioFormat::try_from(value.as_ref())
                        .map_err(|_| YtDlpError::NativePostprocessingUnsupported)?,
                );
                index += 1;
            }
            "--write-subs" | "--write-sub" => write_subtitles = true,
            "--write-auto-subs" | "--write-auto-sub" => write_auto_subtitles = true,
            "--sub-langs" => {
                subtitle_languages = Some(
                    arguments
                        .get(index + 1)
                        .ok_or_else(|| {
                            YtDlpError::RuntimeFailure(
                                "native yt-dlp received a subtitle-language option without a value"
                                    .into(),
                            )
                        })?
                        .to_string_lossy()
                        .into_owned(),
                );
                index += 1;
            }
            "--convert-subs" => {
                subtitle_conversion = Some(
                    arguments
                        .get(index + 1)
                        .ok_or_else(|| {
                            YtDlpError::RuntimeFailure(
                                "native yt-dlp received a subtitle-conversion option without a value"
                                    .into(),
                            )
                        })?
                        .to_string_lossy()
                        .into_owned(),
                );
                index += 1;
            }
            "--embed-metadata" => embed_metadata = true,
            "--embed-subs" => embed_subtitles = true,
            "--sponsorblock-remove" => {
                let value = arguments
                    .get(index + 1)
                    .ok_or(YtDlpError::InvalidSponsorBlockCategories)?
                    .to_string_lossy()
                    .into_owned();
                crate::ytdlp::parse_sponsorblock_categories(&value)?;
                sponsorblock_remove = Some(value);
                index += 1;
            }
            _ => {}
        }
        index += 1;
    }

    let url = url.ok_or(YtDlpError::InvalidUrl)?;
    fetchx_media_extractor::is_safe_media_url(&url).map_err(|_| YtDlpError::InvalidUrl)?;
    let workspace = workspace.ok_or(YtDlpError::WorkspaceUnavailable)?;
    let metadata =
        fs::symlink_metadata(&workspace).map_err(|_| YtDlpError::WorkspaceUnavailable)?;
    if !metadata.file_type().is_dir() {
        return Err(YtDlpError::WorkspaceUnavailable);
    }
    Ok(NativeYtDlpRequest {
        url,
        workspace,
        format,
        rate_limit,
        audio_format,
        write_subtitles,
        write_auto_subtitles,
        subtitle_languages,
        subtitle_conversion,
        embed_metadata,
        embed_subtitles,
        sponsorblock_remove,
    })
}

fn run_request(
    mut request: NativeYtDlpRequest,
    interrupt: Interrupt,
    events: mpsc::Sender<YtDlpRunnerEvent>,
) -> Result<Option<(PathBuf, PathBuf)>, YtDlpError> {
    let client = native_client(None)
        .map_err(|error| crate::ytdlp::staged_runtime_failure("extraction", error.to_string()))?;
    let selectors = selectors_for_request(request.format.as_deref(), request.audio_format);
    let extraction = extract_unselected(&client, &request.url, &interrupt)?;
    if request.embed_metadata || request.sponsorblock_remove.is_some() {
        let info = extraction
            .clone()
            .into_entries()
            .into_iter()
            .next()
            .ok_or(YtDlpError::InvalidFormatOutput)?;
        write_extracted_metadata(&request.workspace, &info)?;
    }
    let mut streams = select_streams(&client, &extraction, &selectors, &interrupt)?;

    if request.audio_format == Some(YtDlpAudioFormat::M4a)
        && !streams[0].ext.eq_ignore_ascii_case("m4a")
    {
        return Err(YtDlpError::NativePostprocessingUnsupported);
    }

    let mut downloaded = 0_u64;
    let mut expected_sizes = streams.iter().map(expected_stream_size).collect::<Vec<_>>();
    for index in 0..streams.len() {
        if interrupt.is_requested() {
            return Err(YtDlpError::ProcessFailure { code: Some(130) });
        }
        let mut info = streams[index].clone();
        let mut refresh_attempts = 0;
        let mut stream_high_water = 0_u64;

        let size = loop {
            if interrupt.is_requested() {
                return Err(YtDlpError::ProcessFailure { code: Some(130) });
            }
            let extension = safe_extension(&info.ext);
            let path = request
                .workspace
                .join(format!("native-stream-{index}.{extension}"));
            let mut options = DownloadOptions::default();
            options.rate_limit = request.rate_limit;
            options.overwrite = true;
            let mut control = DownloadControl::default();
            control.interrupt = Some(interrupt.clone());
            let event_sender = events.clone();
            let future_stream_sizes = expected_sizes[index + 1..]
                .iter()
                .try_fold(0_u64, |total, size| total.checked_add((*size)?));
            let mut last_sample = (0_u64, Instant::now());
            let progress =
                client.download_with_control(&info, &path, options, &control, |progress| {
                    stream_high_water = stream_high_water.max(progress.downloaded_bytes);
                    let cumulative = downloaded.saturating_add(stream_high_water);
                    let current_total = progress
                        .total_bytes
                        .or(progress.total_bytes_estimate)
                        .or(expected_sizes[index]);
                    let total = current_total
                        .zip(future_stream_sizes)
                        .and_then(|(current, future)| {
                            downloaded.checked_add(current)?.checked_add(future)
                        })
                        .map(|total| total.max(cumulative));
                    let now = Instant::now();
                    let elapsed_seconds = now.duration_since(last_sample.1).as_secs_f64();
                    let delta = progress.downloaded_bytes.saturating_sub(last_sample.0);
                    let speed = (elapsed_seconds > 0.0 && delta > 0)
                        .then(|| (delta as f64 / elapsed_seconds).min(u64::MAX as f64) as u64);
                    last_sample = (progress.downloaded_bytes, now);
                    let line = native_progress_line(cumulative, total, speed);
                    if event_sender
                        .blocking_send(YtDlpRunnerEvent::ProgressLine(line))
                        .is_err()
                    {
                        return ControlFlow::Break(());
                    }
                    ControlFlow::Continue(())
                });

            match progress {
                Ok(size) => break size,
                Err(error)
                    if refresh_attempts < MAX_EXPIRED_URL_REFRESHES
                        && is_expired_media_url_error(&error) =>
                {
                    refresh_attempts += 1;
                    let fresh_extraction = extract_unselected(&client, &request.url, &interrupt)?;
                    let fresh_streams =
                        select_streams(&client, &fresh_extraction, &selectors, &interrupt)?;
                    if fresh_streams.len() != expected_sizes.len()
                        || (request.audio_format == Some(YtDlpAudioFormat::M4a)
                            && !fresh_streams[0].ext.eq_ignore_ascii_case("m4a"))
                    {
                        return Err(crate::ytdlp::staged_runtime_failure(
                            "format_selection",
                            "refreshed media extraction changed the selected tracks".to_owned(),
                        ));
                    }
                    streams = fresh_streams;
                    expected_sizes = streams.iter().map(expected_stream_size).collect();
                    info = streams[index].clone();
                }
                Err(error) => return Err(map_native_error(error, &interrupt, "transfer")),
            }
        };
        downloaded = downloaded.saturating_add(size);
    }

    if request.embed_subtitles {
        request.write_subtitles = true;
        request.write_auto_subtitles = true;
    }
    if request.write_subtitles || request.write_auto_subtitles {
        download_subtitles(
            &client,
            extraction.into_entries(),
            &request.workspace,
            request.rate_limit,
            request.write_subtitles,
            request.write_auto_subtitles,
            request.subtitle_languages.as_deref(),
            request.subtitle_conversion.as_deref(),
            &interrupt,
            &events,
            &mut downloaded,
        )?;
    }

    fn write_extracted_metadata(workspace: &Path, info: &VideoInfo) -> Result<(), YtDlpError> {
        let metadata = NativeExtractedMetadata {
            video_id: info.id.clone(),
            title: info.title.chars().take(4096).collect(),
            description: info
                .metadata
                .description
                .as_ref()
                .map(|description| description.chars().take(4096).collect()),
            extractor_key: info.extractor_key.chars().take(256).collect(),
        };
        let path = workspace.join("fetchx-ytdlp-metadata.json");
        match fs::symlink_metadata(&path) {
            Ok(existing) if existing.file_type().is_file() && existing.len() <= 256 * 1024 => {
                let existing: NativeExtractedMetadata = serde_json::from_slice(
                    &fs::read(&path).map_err(|_| YtDlpError::WorkspaceUnavailable)?,
                )
                .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                if existing.video_id == metadata.video_id {
                    return Ok(());
                }
                Err(YtDlpError::WorkspaceUnavailable)
            }
            Ok(_) => Err(YtDlpError::WorkspaceUnavailable),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let serialized = serde_json::to_vec(&metadata).map_err(|_| {
                    crate::ytdlp::staged_runtime_failure(
                        "metadata",
                        "could not serialize extracted metadata".to_owned(),
                    )
                })?;
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                use std::io::Write;
                file.write_all(&serialized).map_err(|error| {
                    crate::ytdlp::staged_runtime_failure("metadata", error.to_string())
                })
            }
            Err(_) => Err(YtDlpError::WorkspaceUnavailable),
        }
    }

    let audio_conversion = if let Some(YtDlpAudioFormat::Mp3) = request.audio_format {
        let source = request.workspace.join(format!(
            "native-stream-0.{}",
            safe_extension(&streams[0].ext)
        ));
        let destination = request.workspace.join("native-audio.mp3");
        Some((source, destination))
    } else {
        None
    };
    Ok(audio_conversion)
}

#[allow(clippy::too_many_arguments)]
fn download_subtitles(
    client: &YoutubeDl,
    entries: Vec<VideoInfo>,
    workspace: &Path,
    rate_limit: Option<u64>,
    write_normal: bool,
    write_automatic: bool,
    languages: Option<&str>,
    conversion: Option<&str>,
    interrupt: &Interrupt,
    events: &mpsc::Sender<YtDlpRunnerEvent>,
    downloaded: &mut u64,
) -> Result<(), YtDlpError> {
    let selection_options = SubtitleOptions::new(languages, "best")
        .map_err(|error| crate::ytdlp::staged_runtime_failure("subtitle", error.to_string()))?;
    let conversion = conversion
        .map(SubtitleConversion::new)
        .transpose()
        .map_err(|error| crate::ytdlp::staged_runtime_failure("subtitle", error.to_string()))?;

    for (entry_index, mut info) in entries.into_iter().enumerate() {
        if interrupt.is_requested() {
            return Err(YtDlpError::ProcessFailure { code: Some(130) });
        }
        let selection = selection_options
            .select_sources(
                &info.subtitles,
                &info.automatic_captions,
                write_normal,
                write_automatic,
            )
            .map_err(|error| crate::ytdlp::staged_runtime_failure("subtitle", error.to_string()))?;
        if selection.requested.is_empty() {
            continue;
        }
        info.requested_subtitles = Some(selection.requested);
        let media_stub = workspace.join(format!("native-subtitle-{entry_index}.{}", info.ext));
        let paths = subtitle_paths(&info, &media_stub)
            .map_err(|error| crate::ytdlp::staged_runtime_failure("subtitle", error.to_string()))?;

        for (_, subtitle, path) in paths {
            if interrupt.is_requested() {
                return Err(YtDlpError::ProcessFailure { code: Some(130) });
            }
            let mut options = DownloadOptions::default();
            options.rate_limit = rate_limit;
            options.overwrite = true;
            let event_sender = events.clone();
            let previous_downloaded = *downloaded;
            client
                .download_subtitle_with_progress(&info, &subtitle, &path, options, |progress| {
                    if interrupt.is_requested() {
                        return ControlFlow::Break(());
                    }
                    let cumulative = previous_downloaded.saturating_add(progress.downloaded_bytes);
                    let total = progress
                        .total_bytes
                        .map(|total| previous_downloaded.saturating_add(total));
                    if event_sender
                        .blocking_send(YtDlpRunnerEvent::ProgressLine(native_progress_line(
                            cumulative, total, None,
                        )))
                        .is_err()
                    {
                        return ControlFlow::Break(());
                    }
                    ControlFlow::Continue(())
                })
                .map_err(|error| map_native_error(error, interrupt, "subtitle"))?;

            let output_path = if let Some(conversion) = &conversion {
                client
                    .convert_subtitle_with_options(&path, &subtitle.ext, conversion)
                    .map_err(|error| map_native_error(error, interrupt, "subtitle"))?
                    .path
            } else {
                path
            };
            let output_size = fs::symlink_metadata(output_path)
                .map_err(|error| {
                    crate::ytdlp::staged_runtime_failure("subtitle", error.to_string())
                })?
                .len();
            *downloaded = (*downloaded).saturating_add(output_size);
        }
    }
    Ok(())
}

fn extract_unselected(
    client: &YoutubeDl,
    url: &str,
    interrupt: &Interrupt,
) -> Result<ExtractResult, YtDlpError> {
    let mut options = ExtractionOptions::default();
    options.interrupt = Some(interrupt.clone());
    client
        .extract_result_unselected_with_options(url, options)
        .map_err(|error| map_native_error(error, interrupt, "extraction"))
}

fn select_streams(
    client: &YoutubeDl,
    extraction: &ExtractResult,
    selectors: &[Option<String>],
    interrupt: &Interrupt,
) -> Result<Vec<VideoInfo>, YtDlpError> {
    let mut selected = Vec::new();
    for selector in selectors {
        let mut result = extraction.clone();
        client
            .select_result(&mut result, selector.as_deref())
            .map_err(|error| map_native_error(error, interrupt, "format_selection"))?;
        selected.extend(result.into_entries());
    }
    if selected.is_empty() || selected.len() > 2 {
        return Err(YtDlpError::NativePostprocessingUnsupported);
    }
    let mut streams = Vec::new();
    for mut info in selected {
        if info.requested_formats.is_empty() {
            streams.push(info);
        } else {
            let requested_formats = std::mem::take(&mut info.requested_formats);
            for format in requested_formats {
                let mut stream = info.clone();
                stream.formats = vec![format];
                stream.requested_formats.clear();
                stream
                    .select_format(Some("best"))
                    .map_err(|error| map_native_error(error, interrupt, "format_selection"))?;
                streams.push(stream);
            }
        }
    }
    if !(1..=2).contains(&streams.len()) {
        return Err(YtDlpError::NativePostprocessingUnsupported);
    }
    Ok(streams)
}

fn expected_stream_size(info: &VideoInfo) -> Option<u64> {
    info.formats.iter().find_map(|format| {
        format.filesize.or_else(|| {
            format
                .extra
                .get("filesize_approx")
                .and_then(serde_json::Value::as_u64)
        })
    })
}

fn is_expired_media_url_error(error: &NativeYtDlpError) -> bool {
    match error {
        NativeYtDlpError::HttpStatus { status, .. } => matches!(*status, 401 | 403 | 404 | 410),
        NativeYtDlpError::RetriesExhausted { source, .. }
        | NativeYtDlpError::FragmentUnavailable { source, .. }
        | NativeYtDlpError::ExtractorRequest { source, .. }
        | NativeYtDlpError::Webpage { source, .. } => is_expired_media_url_error(source),
        _ => false,
    }
}

fn native_progress_line(
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    speed_bytes_per_second: Option<u64>,
) -> String {
    let percentage = total_bytes
        .filter(|total| *total > 0)
        .map(|total| {
            format!(
                "{:.1}%",
                (downloaded_bytes.min(total) as f64 * 100.0) / total as f64
            )
        })
        .unwrap_or_else(|| "NA".to_owned());
    let total = total_bytes
        .map(|total| total.to_string())
        .unwrap_or_else(|| "NA".to_owned());
    let speed = speed_bytes_per_second
        .filter(|speed| *speed > 0)
        .map(|speed| speed.to_string())
        .unwrap_or_else(|| "NA".to_owned());
    let eta = total_bytes
        .zip(speed_bytes_per_second)
        .filter(|(total, speed)| *speed > 0 && *total > downloaded_bytes)
        .map(|(total, speed)| {
            let remaining = total - downloaded_bytes;
            remaining.div_ceil(speed).to_string()
        })
        .unwrap_or_else(|| "NA".to_owned());
    format!("{PROGRESS_PREFIX}{percentage}|{downloaded_bytes}|{total}|NA|{speed}|{eta}")
}

fn selectors_for_request(
    requested: Option<&str>,
    audio_format: Option<YtDlpAudioFormat>,
) -> Vec<Option<String>> {
    if audio_format == Some(YtDlpAudioFormat::Mp3) {
        return vec![Some("bestaudio/best".into())];
    }
    if audio_format == Some(YtDlpAudioFormat::M4a) {
        return vec![Some("bestaudio[ext=m4a]/best[ext=m4a]".into())];
    }
    let requested = match requested {
        None => AUTO_FORMAT_SELECTOR,
        Some(requested) if requested == AUTO_FORMAT_SELECTOR => AUTO_FORMAT_SELECTOR,
        Some(requested) => requested,
    };
    split_selectors(requested)
        .into_iter()
        .map(|selector| Some(selector.to_owned()))
        .collect()
}

const AUTO_FORMAT_SELECTOR: &str = "bestvideo[ext=mp4][vcodec^=avc1]/bestvideo[ext=webm],bestaudio[ext=m4a][acodec^=mp4a]/bestaudio[ext=webm]";

fn split_selectors(expression: &str) -> Vec<&str> {
    let mut selectors = Vec::new();
    let mut start = 0;
    let mut depth = 0_u32;
    for (index, byte) in expression.bytes().enumerate() {
        match byte {
            b'[' | b'(' => depth = depth.saturating_add(1),
            b']' | b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                let selector = expression[start..index].trim();
                if !selector.is_empty() {
                    selectors.push(selector);
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    let selector = expression[start..].trim();
    if !selector.is_empty() {
        selectors.push(selector);
    }
    selectors
}

fn discover_formats(
    url: &str,
    interrupt: Interrupt,
    cookie_file: Option<PathBuf>,
    extra_headers: Vec<(String, String)>,
) -> Result<Vec<YtDlpFormat>, YtDlpError> {
    let client = native_client(cookie_file).map_err(|error| {
        crate::ytdlp::staged_runtime_failure("format_discovery", error.to_string())
    })?;
    let mut options = ExtractionOptions::default();
    options.interrupt = Some(interrupt.clone());
    if !extra_headers.is_empty() {
        let parsed_url = reqwest::Url::parse(url).map_err(|error| {
            crate::ytdlp::staged_runtime_failure("format_discovery", error.to_string())
        })?;
        let mut scope = RequestScope::new(&parsed_url).map_err(|error| {
            crate::ytdlp::staged_runtime_failure("format_discovery", error.to_string())
        })?;
        for (name, value) in extra_headers {
            scope = scope.header(&name, &value).map_err(|error| {
                crate::ytdlp::staged_runtime_failure("format_discovery", error.to_string())
            })?;
        }
        options.scope = Some(scope);
    }
    let result = client
        .extract_result_unselected_with_options(url, options)
        .map_err(|error| map_native_error(error, &interrupt, "format_discovery"))?;
    let mut formats = Vec::new();
    for info in result.into_entries() {
        for format in info.formats {
            let format_id = if format.acodec.as_deref() == Some("none") {
                format!("{}+bestaudio/{}", format.format_id, format.format_id)
            } else {
                format.format_id.clone()
            };
            let extension = Some(format.ext.clone());
            let mut label = format
                .resolution
                .as_deref()
                .or(format.format_note.as_deref())
                .unwrap_or(if format.vcodec.as_deref() == Some("none") {
                    "Audio only"
                } else {
                    "Video"
                })
                .to_owned();
            if format.acodec.as_deref() == Some("none") {
                label.push_str(" + audio");
            }
            label.push_str(" - ");
            label.push_str(&format.ext);
            formats.push(YtDlpFormat {
                format_id,
                label,
                extension,
                file_size_bytes: format.filesize.or_else(|| {
                    format
                        .extra
                        .get("filesize_approx")
                        .and_then(serde_json::Value::as_u64)
                }),
                title: Some(info.title.clone()),
                platform: Some(info.extractor_key.clone()),
                video_codec: format.vcodec.clone(),
                audio_codec: format.acodec.clone(),
                width: format.width,
                height: format.height,
                fps: format.fps.map(|fps| fps.as_f64()),
                bitrate: format.tbr.and_then(bits_per_second),
                duration: info.metadata.duration.map(|duration| duration.as_f64()),
            });
            if formats.len() == MAX_DISCOVERED_FORMATS {
                return Ok(formats);
            }
        }
    }
    if formats.is_empty() {
        return Err(YtDlpError::InvalidFormatOutput);
    }
    Ok(formats)
}

fn native_client(cookie_file: Option<PathBuf>) -> Result<YoutubeDl, YtDlpError> {
    let mut options = YoutubeOptions::default();
    options.no_playlist = true;
    let cookies = cookie_file
        .map(CookieJar::load)
        .transpose()
        .map_err(|error| YtDlpError::RuntimeFailure(error.to_string()))?
        .map(std::sync::Arc::new);
    let mut http = HttpOptions::default();
    http.cookies = cookies;
    YoutubeDl::with_options(options, http)
        .map(|client| client.with_concurrent_fragments(16))
        .map_err(|error| YtDlpError::RuntimeFailure(error.to_string()))
}

fn bits_per_second(kilobits_per_second: f64) -> Option<u64> {
    if !kilobits_per_second.is_finite() || kilobits_per_second < 0.0 {
        return None;
    }
    let bits_per_second = kilobits_per_second * 1_000.0;
    (bits_per_second <= u64::MAX as f64).then(|| bits_per_second.round() as u64)
}

fn safe_extension(extension: &str) -> &str {
    if (1..=10).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        extension
    } else {
        "media"
    }
}

fn map_native_error(
    error: NativeYtDlpError,
    interrupt: &Interrupt,
    stage: &'static str,
) -> YtDlpError {
    if interrupt.is_requested() {
        return YtDlpError::ProcessFailure { code: Some(130) };
    }
    crate::ytdlp::staged_runtime_failure(stage, error.to_string())
}

fn map_ffmpeg_error(error: FfmpegError) -> YtDlpError {
    match error {
        FfmpegError::Cancelled => YtDlpError::ProcessFailure { code: Some(130) },
        FfmpegError::ExecutableNotFound(_) => YtDlpError::NativeProcessorInitialization,
        other => crate::ytdlp::staged_runtime_failure("audio_conversion", other.to_string()),
    }
}

fn map_audio_conversion_error(error: FfmpegError) -> YtDlpError {
    match error {
        FfmpegError::Cancelled => YtDlpError::ProcessFailure { code: Some(130) },
        other => crate::ytdlp::staged_runtime_failure("audio_conversion", other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_status(status: u16) -> NativeYtDlpError {
        NativeYtDlpError::HttpStatus {
            status,
            reason: "fixture".to_owned(),
            redirect_loop: false,
        }
    }

    #[test]
    fn refreshes_media_urls_for_expiration_statuses_in_wrapped_errors() {
        for status in [401, 403, 404, 410] {
            assert!(is_expired_media_url_error(&http_status(status)));
        }

        let wrapped = NativeYtDlpError::RetriesExhausted {
            text: "request failed".to_owned(),
            retries: 3,
            source: Box::new(NativeYtDlpError::FragmentUnavailable {
                index: 4,
                source: Box::new(http_status(403)),
            }),
        };
        assert!(is_expired_media_url_error(&wrapped));
    }

    #[test]
    fn does_not_refresh_media_urls_for_other_transfer_failures() {
        for status in [400, 408, 429, 500, 503] {
            assert!(!is_expired_media_url_error(&http_status(status)));
        }
        assert!(!is_expired_media_url_error(&NativeYtDlpError::Reported(
            "network request failed".to_owned()
        )));
    }

    #[test]
    fn splits_only_top_level_format_alternatives() {
        assert_eq!(
            split_selectors("bv[height<=1080]+ba/best,18"),
            ["bv[height<=1080]+ba/best", "18"]
        );
    }

    #[test]
    fn maps_adaptive_format_ids_to_separate_native_stream_selections() {
        assert_eq!(
            selectors_for_request(Some("137,bestaudio"), None),
            [Some("137".to_owned()), Some("bestaudio".to_owned())]
        );
    }

    #[test]
    fn automatic_selection_uses_best_video_and_audio_selectors() {
        let expected = [
            Some("bestvideo[ext=mp4][vcodec^=avc1]/bestvideo[ext=webm]".to_owned()),
            Some("bestaudio[ext=m4a][acodec^=mp4a]/bestaudio[ext=webm]".to_owned()),
        ];

        assert_eq!(selectors_for_request(None, None), expected);
        assert_eq!(
            selectors_for_request(Some(AUTO_FORMAT_SELECTOR), None),
            expected
        );
    }

    #[test]
    fn m4a_extraction_selects_only_native_m4a_sources() {
        assert_eq!(
            selectors_for_request(None, Some(YtDlpAudioFormat::M4a)),
            [Some("bestaudio[ext=m4a]/best[ext=m4a]".to_owned())]
        );
    }

    #[test]
    fn native_progress_includes_total_speed_and_remaining_time_when_known() {
        let line = native_progress_line(250, Some(1_000), Some(25));
        let progress = crate::ytdlp::parse_progress_line(&line).expect("well-formed progress");

        assert_eq!(progress.percentage_basis_points, Some(2_500));
        assert_eq!(progress.downloaded_bytes, Some(250));
        assert_eq!(progress.total_bytes, Some(1_000));
        assert_eq!(progress.speed_bytes_per_second, Some(25));
        assert_eq!(progress.estimated_remaining_seconds, Some(30));
    }

    #[test]
    fn native_progress_keeps_unknown_totals_and_speed_indeterminate() {
        let line = native_progress_line(250, None, None);
        let progress = crate::ytdlp::parse_progress_line(&line).expect("well-formed progress");

        assert_eq!(progress.percentage_basis_points, None);
        assert_eq!(progress.downloaded_bytes, Some(250));
        assert_eq!(progress.total_bytes, None);
        assert_eq!(progress.speed_bytes_per_second, None);
        assert_eq!(progress.estimated_remaining_seconds, None);
    }

    #[test]
    fn rejects_missing_or_unsafe_request_paths() {
        assert!(parse_request(&[]).is_err());
        let args = [
            OsString::from("--paths"),
            OsString::from("home:missing"),
            OsString::from("--"),
            OsString::from("https://example.com/video"),
        ];
        assert!(matches!(
            parse_request(&args),
            Err(YtDlpError::WorkspaceUnavailable)
        ));
    }

    #[test]
    fn accepts_supported_metadata_subtitle_and_sponsorblock_options() {
        let args = [
            OsString::from("--embed-metadata"),
            OsString::from("--embed-subs"),
            OsString::from("--sponsorblock-remove"),
            OsString::from("sponsor,intro"),
            OsString::from("--paths"),
            OsString::from(format!("home:{}", std::env::temp_dir().display())),
            OsString::from("--"),
            OsString::from("https://example.com/video"),
        ];
        let request = parse_request(&args).expect("supported post-processing options parse");
        assert!(request.embed_metadata);
        assert!(request.embed_subtitles);
        assert_eq!(
            request.sponsorblock_remove.as_deref(),
            Some("sponsor,intro")
        );
    }
}
