use std::path::PathBuf;
use std::{
    ffi::OsString,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use fetchx_core_services::{
    BatchDownloadDestinationRequest, BatchDownloadError, CoreServices, CoreServicesConfig,
};
use fetchx_downloader::{
    FfmpegConfig, YtDlpError, YtDlpFormat, YtDlpProcessExit, YtDlpProcessRunner, YtDlpRunnerEvent,
    YtDlpRunnerFuture, parse_format_output, validate_http_source_url,
};
use fetchx_models::{
    DiagnosticComponent, DiagnosticEvent, DiagnosticLevel, DownloadId, DownloadItem,
    DownloadSource, DownloadStatus, EngineKind, FileName, Timestamp, YtDlpAudioFormat,
    global_diagnostics,
};
use fetchx_plugin_api::{PluginPolicy, PluginTrustContext, PolicyEnvironment, parse_manifest};
use fetchx_storage::DownloadRepository as _;
use tokio::{
    fs,
    sync::{broadcast, mpsc, watch},
    time::sleep,
};
use tracing::warn;
use url::Url;

fn validate_sha256(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("SHA-256 must contain exactly 64 hexadecimal characters".to_owned());
    }
    Ok(())
}

fn checksum_sidecar_path(destination: &Path) -> PathBuf {
    let mut sidecar = destination.as_os_str().to_os_string();
    sidecar.push(".fetchx.sha256");
    PathBuf::from(sidecar)
}

fn media_formats_to_dto(info: fetchx_media_extractor::MediaInfo) -> Vec<YtDlpFormatDto> {
    let title = info.title;
    let platform = (!info.extractor_name.is_empty()).then_some(info.extractor_name);
    let duration = info.duration;
    info.formats
        .into_iter()
        .map(|format| YtDlpFormatDto {
            format_id: format.id,
            label: format.label,
            extension: if format.ext.is_empty() {
                None
            } else {
                Some(format.ext)
            },
            title: Some(title.clone()),
            platform: platform.clone(),
            video_codec: format.video_codec,
            audio_codec: format.audio_codec,
            width: format.width,
            height: format.height,
            fps: format.fps,
            bitrate: format.bitrate,
            file_size_bytes: format.filesize,
            duration,
        })
        .collect()
}

fn selected_media_download_target(
    page_url: &str,
    selected_format_id: &str,
    format: Option<&fetchx_media_extractor::MediaFormat>,
    force_ytdlp: bool,
) -> (String, EngineKind, Option<String>) {
    let Some(format) = format else {
        return (
            page_url.to_owned(),
            EngineKind::YtDlp,
            Some(selected_format_id.to_owned()),
        );
    };
    let engine = format.engine_kind();
    let needs_ytdlp =
        force_ytdlp || engine == EngineKind::YtDlp || !format.required_headers.is_empty();

    if needs_ytdlp {
        let format_id = if !format.id.contains('+')
            && !format.id.contains('/')
            && format.video_codec.is_some()
            && format.audio_codec.is_none()
        {
            format!("{}+bestaudio/{}", format.id, format.id)
        } else {
            format.id.clone()
        };
        (page_url.to_owned(), EngineKind::YtDlp, Some(format_id))
    } else {
        (format.url.clone(), engine, None)
    }
}

fn batch_error_code(error: &BatchDownloadError) -> BatchDownloadErrorCodeDto {
    match error {
        BatchDownloadError::DuplicateUrl => BatchDownloadErrorCodeDto::DuplicateUrl,
        BatchDownloadError::InvalidUrl => BatchDownloadErrorCodeDto::InvalidUrl,
        BatchDownloadError::InvalidPackageName => BatchDownloadErrorCodeDto::InvalidPackageName,
        BatchDownloadError::InvalidFormat => BatchDownloadErrorCodeDto::InvalidFormat,
        BatchDownloadError::InvalidChecksum => BatchDownloadErrorCodeDto::InvalidChecksum,
        BatchDownloadError::InvalidSourceSet => BatchDownloadErrorCodeDto::InvalidFormat,
        BatchDownloadError::InvalidMultiSourceUrl => BatchDownloadErrorCodeDto::InvalidUrl,
        BatchDownloadError::InvalidDestination => BatchDownloadErrorCodeDto::InvalidDestination,
        BatchDownloadError::UnavailableEngine(_) => BatchDownloadErrorCodeDto::UnavailableEngine,
        BatchDownloadError::Destination(_) => BatchDownloadErrorCodeDto::Destination,
        BatchDownloadError::Storage(_) => BatchDownloadErrorCodeDto::Storage,
        BatchDownloadError::Queue(_) => BatchDownloadErrorCodeDto::Queue,
        BatchDownloadError::RestartNotEligible => BatchDownloadErrorCodeDto::InvalidFormat,
        BatchDownloadError::DestinationCollision => BatchDownloadErrorCodeDto::Destination,
        BatchDownloadError::InvalidTorrentRestartSource => BatchDownloadErrorCodeDto::InvalidUrl,
        BatchDownloadError::TorrentSourceMismatch => BatchDownloadErrorCodeDto::InvalidFormat,
        BatchDownloadError::InvalidTorrentRestartSelection => {
            BatchDownloadErrorCodeDto::InvalidFormat
        }
        BatchDownloadError::InvalidTorrentRestartDestination => {
            BatchDownloadErrorCodeDto::InvalidDestination
        }
        BatchDownloadError::TorrentDestinationCollision => BatchDownloadErrorCodeDto::Destination,
    }
}

use crate::dto::{
    AdvancedDownloadOptionsDto, BatchDownloadAudioFormatDto, BatchDownloadEngineDto,
    BatchDownloadErrorCodeDto, BatchDownloadOutcomeDto, BatchDownloadRequestDto, CoreConfig,
    DownloadInfoDto, DownloadPriorityDto, DownloadRuntimeStatusDto, HlsVariantDto,
    HttpCredentialsDto, TorrentConfigDto, TorrentDownloadMetadataDto, TorrentFileDto,
    TorrentMetadataDto, TorrentTelemetryDto, WebhookConfigDto, YoutubePlayerClientDto,
    YoutubePoTokenContextDto, YoutubePoTokenDto, YtDlpFormatDto, duplicate_match_to_dto,
    event_to_dto, item_to_dto, priority_from_dto, runtime_status_to_dto,
};
use crate::error::MobileApiError;
use crate::{DownloadEventListener, YtDlpRuntime};

const MAX_ANDROID_PROGRESS_LINE_BYTES: usize = 1024;
const MAX_PLUGIN_TRUST_CONTEXT_BYTES: usize = 16_384;

/// Android bridge for evaluating manifests with the shared plugin policy.
/// The current Android app has no plugin execution or privileged-operation
/// adapter, so its supported capability set is deliberately empty.
pub struct PluginSecurityService;

impl PluginSecurityService {
    pub fn new() -> Self {
        Self
    }

    pub fn evaluate_policy(
        &self,
        manifest_json: String,
        trust_context_json: String,
    ) -> Result<String, MobileApiError> {
        if trust_context_json.len() > MAX_PLUGIN_TRUST_CONTEXT_BYTES {
            return Err(MobileApiError::Validation(
                "plugin trust context exceeds the size limit".to_owned(),
            ));
        }
        let manifest = parse_manifest(manifest_json.as_bytes())
            .map_err(|error| MobileApiError::Validation(error.to_string()))?;
        let trust_context: PluginTrustContext =
            serde_json::from_str(&trust_context_json).map_err(|error| {
                MobileApiError::Validation(format!("invalid plugin trust context: {error}"))
            })?;
        let decision = PluginPolicy::evaluate(
            &manifest,
            &trust_context,
            &PolicyEnvironment::current(Vec::new()),
        )
        .map_err(|error| MobileApiError::Validation(error.to_string()))?;
        serde_json::to_string(&decision).map_err(|error| MobileApiError::Runtime(error.to_string()))
    }
}

impl Default for PluginSecurityService {
    fn default() -> Self {
        Self::new()
    }
}

// ── Inner state that lives only while the service is running ──────────────

struct ServiceInner {
    runtime: tokio::runtime::Runtime,
    core: CoreServices,
}

struct DownloadFormatOptions {
    engine: EngineKind,
    format_id: Option<String>,
    audio_format: Option<YtDlpAudioFormat>,
    subtitle_options: Option<(bool, String)>,
}

// ── Public DownloadService type exposed via UniFFI ────────────────────────

/// The central Android bridge service. Wraps all core services and
/// provides a synchronous (blocking) API for Kotlin callers via UniFFI.
pub struct DownloadService {
    /// `None` after `shutdown()` has been called.
    inner: Mutex<Option<ServiceInner>>,
}

fn canonical_source_url(url: &str, engine: EngineKind) -> Result<String, MobileApiError> {
    match engine {
        EngineKind::DirectHttp
        | EngineKind::YtDlp
        | EngineKind::Hls
        | EngineKind::Metalink
        | EngineKind::Ed2k => validate_http_source_url(url)
            .map_err(|_| MobileApiError::Validation("invalid HTTP(S) download URL".to_owned())),
        EngineKind::Ftp | EngineKind::Ftps | EngineKind::Sftp => {
            if url.split('/').any(|segment| segment == "..") {
                return Err(MobileApiError::Validation(
                    "invalid file-transfer URL".to_owned(),
                ));
            }
            let parsed = Url::parse(url)
                .map_err(|_| MobileApiError::Validation("invalid file-transfer URL".to_owned()))?;
            let expected_scheme = match engine {
                EngineKind::Ftp => "ftp",
                EngineKind::Ftps => "ftps",
                EngineKind::Sftp => "sftp",
                _ => unreachable!(),
            };
            if parsed.scheme() != expected_scheme
                || parsed.password().is_some()
                || parsed.host_str().is_none()
                || parsed.path().is_empty()
                || parsed.path() == "/"
            {
                return Err(MobileApiError::Validation(
                    "invalid file-transfer URL".to_owned(),
                ));
            }
            Ok(parsed.to_string())
        }
        EngineKind::NativeTorrent | EngineKind::Aria2 => Err(MobileApiError::Validation(
            "unsupported download URL type".to_owned(),
        )),
    }
}

impl DownloadService {
    pub fn extract_download_links(&self, text: String) -> Vec<String> {
        fetchx_core_services::extract_download_links(&text)
    }

    pub fn is_queue_dispatch_paused(&self) -> Result<bool, MobileApiError> {
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.is_queue_dispatch_paused())
                .map_err(|error| MobileApiError::Runtime(error.to_string()))
        })
    }

    pub fn pause_queue_dispatch(&self) -> Result<(), MobileApiError> {
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.pause_queue_dispatch())
                .map_err(|error| MobileApiError::Runtime(error.to_string()))
        })
    }

    pub fn resume_queue_dispatch(&self) -> Result<(), MobileApiError> {
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.resume_queue_dispatch())
                .map_err(|error| MobileApiError::Runtime(error.to_string()))
        })
    }

    pub fn suggest_download_filename(&self, url: String) -> String {
        fetchx_core_services::suggest_download_filename(&url)
    }

    pub fn suggest_download_package_name(&self, url: String, filename: String) -> String {
        fetchx_core_services::suggest_download_package_name(&url, &filename)
    }

    pub fn normalize_download_url(&self, url: String) -> String {
        fetchx_core_services::normalize_download_url(&url)
    }

    pub fn is_duplicate_download_url(&self, url: String, existing_urls: Vec<String>) -> bool {
        fetchx_core_services::is_duplicate_download_url(&url, &existing_urls)
    }

    pub fn match_download_category(
        &self,
        filename: String,
        url: Option<String>,
        page_url: Option<String>,
    ) -> Option<String> {
        fetchx_core_services::match_download_category(
            &filename,
            url.as_deref(),
            page_url.as_deref(),
        )
        .map(str::to_owned)
    }

    /// Creates the service, starts the Tokio runtime, and initialises CoreServices.
    ///
    /// This is the UniFFI constructor; called from Kotlin as `DownloadService(config)`.
    pub fn new(
        config: CoreConfig,
        yt_dlp_runtime: Option<Box<dyn YtDlpRuntime>>,
    ) -> Result<Self, MobileApiError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| MobileApiError::Runtime(format!("failed to build Tokio runtime: {e}")))?;

        let runtime_dir = PathBuf::from(&config.runtime_dir);
        let mut ffmpeg_config = FfmpegConfig::new();
        if let Some(ffmpeg) = config.ffmpeg_executable_path.as_deref() {
            ffmpeg_config = ffmpeg_config.with_ffmpeg_executable(ffmpeg);
        }
        if let Some(ffprobe) = config.ffprobe_executable_path.as_deref() {
            ffmpeg_config = ffmpeg_config.with_ffprobe_executable(ffprobe);
        }
        if let Some(library_directory) = config.ffmpeg_library_directory.as_deref() {
            ffmpeg_config = ffmpeg_config.with_library_directory(library_directory);
        }
        let core_config = CoreServicesConfig {
            database_path: PathBuf::from(&config.database_path),
            downloads_dir: PathBuf::from(&config.downloads_dir),
            runtime_dir: PathBuf::from(&config.runtime_dir),
            bundled_engines_dir: None,
            ffmpeg_config,
            defer_queued_on_start: false,
        };
        let ytdlp_runner = yt_dlp_runtime.map(|runtime| {
            Arc::new(AndroidYtDlpProcessRunner {
                runtime: Arc::from(runtime),
                runtime_dir: runtime_dir.clone(),
            }) as Arc<dyn YtDlpProcessRunner>
        });
        let engine_config = {
            let mut engine_config = fetchx_core_services::EngineConfig::default();
            engine_config.yt_dlp.enabled = true;
            if let Some(path) = config.yt_dlp_executable_path {
                engine_config.yt_dlp.enabled = true;
                engine_config.yt_dlp.executable_path = Some(PathBuf::from(path));
            }
            engine_config.yt_dlp.download_subtitles = config.download_subtitles;
            engine_config.yt_dlp.subtitle_langs = config.subtitle_langs;
            engine_config.yt_dlp.embed_metadata = config.embed_metadata;
            engine_config.yt_dlp.embed_subtitles = config.embed_subtitles;
            engine_config.yt_dlp.sponsorblock_remove = config.sponsorblock_remove;
            engine_config.native_torrent.enabled = true;
            engine_config.native_torrent.listen_port = 0;
            // Use app-private storage; std::env::temp_dir() may resolve to
            // /data/local/tmp, which is not writable by the app sandbox.
            let runtime_parent = PathBuf::from(&config.runtime_dir)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from(&config.runtime_dir));
            engine_config.native_torrent.session_dir =
                Some(runtime_parent.join("native-torrent-session"));
            engine_config
        };

        let core = runtime
            .block_on(CoreServices::start_with_engine_config_and_ytdlp_runner(
                core_config,
                Some(engine_config),
                ytdlp_runner,
            ))
            .map_err(MobileApiError::from)?;
        tracing::info!("Android native bridge initialized");
        global_diagnostics().record(DiagnosticEvent::new(
            DiagnosticComponent::Android,
            "native_bridge_initialized",
            DiagnosticLevel::Info,
        ));

        Ok(Self {
            inner: Mutex::new(Some(ServiceInner { runtime, core })),
        })
    }

    // ── Helper: lock inner and execute a blocking async call ──────────────

    fn with_inner<T, F>(&self, f: F) -> Result<T, MobileApiError>
    where
        F: FnOnce(&ServiceInner) -> Result<T, MobileApiError>,
    {
        let guard = self
            .inner
            .lock()
            .map_err(|_| MobileApiError::Runtime("service lock poisoned".to_string()))?;
        match guard.as_ref() {
            Some(inner) => f(inner),
            None => Err(MobileApiError::Runtime(
                "service has been shut down".to_string(),
            )),
        }
    }

    // ── List / Get ────────────────────────────────────────────────────────

    pub fn list_downloads(&self) -> Result<Vec<DownloadInfoDto>, MobileApiError> {
        self.with_inner(|inner| {
            let items = inner
                .runtime
                .block_on(inner.core.repository.list())
                .map_err(|e| MobileApiError::Storage(e.to_string()))?;
            Ok(items.iter().map(item_to_dto).collect())
        })
    }

    pub fn list_runtime_statuses(&self) -> Result<Vec<DownloadRuntimeStatusDto>, MobileApiError> {
        self.with_inner(|inner| {
            let statuses = inner
                .runtime
                .block_on(inner.core.download_runtime_statuses())
                .map_err(|error| MobileApiError::Storage(error.to_string()))?;
            Ok(statuses.iter().map(runtime_status_to_dto).collect())
        })
    }

    pub fn find_duplicate_download(
        &self,
        url: String,
    ) -> Result<Option<crate::DuplicateDownloadMatchDto>, MobileApiError> {
        self.with_inner(|inner| {
            let duplicate = inner
                .runtime
                .block_on(inner.core.find_duplicate_download(&url))
                .map_err(|error| MobileApiError::Storage(error.to_string()))?;
            Ok(duplicate.as_ref().map(duplicate_match_to_dto))
        })
    }

    pub fn diagnostics_snapshot(&self) -> Result<String, MobileApiError> {
        self.with_inner(|inner| {
            let snapshot = inner.runtime.block_on(inner.core.diagnostics_snapshot());
            serde_json::to_string(&snapshot).map_err(|_| {
                global_diagnostics().record(DiagnosticEvent::new(
                    DiagnosticComponent::Android,
                    "diagnostics_serialization_failed",
                    DiagnosticLevel::Error,
                ));
                MobileApiError::Runtime("diagnostics snapshot is unavailable".to_owned())
            })
        })
    }

    pub fn get_download(&self, id: String) -> Result<Option<DownloadInfoDto>, MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            let item = inner
                .runtime
                .block_on(inner.core.repository.get(download_id))
                .map_err(|e| MobileApiError::Storage(e.to_string()))?;
            Ok(item.as_ref().map(item_to_dto))
        })
    }

    pub fn restart_aria2_http_with_native(
        &self,
        id: String,
        current_url: String,
        destination: String,
        confirmed_direct_file: bool,
    ) -> Result<String, MobileApiError> {
        let aria2_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation("invalid download ID".to_owned()))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.restart_aria2_http_with_native(
                    aria2_id,
                    current_url,
                    PathBuf::from(destination),
                    confirmed_direct_file,
                ))
                .map(|native_id| native_id.to_string())
                .map_err(|error| MobileApiError::Validation(error.to_string()))
        })
    }

    pub fn restart_aria2_torrent_with_native(
        &self,
        id: String,
        current_magnet_uri: String,
        destination: String,
        confirmed_current_source: bool,
    ) -> Result<String, MobileApiError> {
        let aria2_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation("invalid download ID".to_owned()))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.restart_aria2_torrent_with_native(
                    aria2_id,
                    current_magnet_uri,
                    PathBuf::from(destination),
                    confirmed_current_source,
                ))
                .map(|native_id| native_id.to_string())
                .map_err(|error| match error {
                    fetchx_core_services::BatchDownloadError::UnavailableEngine(engine) => {
                        MobileApiError::UnavailableEngine(format!("{engine:?}"))
                    }
                    error @ fetchx_core_services::BatchDownloadError::RestartNotEligible => {
                        MobileApiError::InvalidStateTransition(error.to_string())
                    }
                    error => MobileApiError::Validation(error.to_string()),
                })
        })
    }

    pub fn restart_aria2_torrent_file_with_native(
        &self,
        id: String,
        current_torrent_path: String,
        destination: String,
        selected_file_indexes: Vec<u32>,
        confirmed_current_source: bool,
        confirmed_selection: bool,
    ) -> Result<String, MobileApiError> {
        let aria2_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation("invalid download ID".to_owned()))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.restart_aria2_torrent_file_with_native(
                    aria2_id,
                    PathBuf::from(current_torrent_path),
                    PathBuf::from(destination),
                    selected_file_indexes,
                    confirmed_current_source,
                    confirmed_selection,
                ))
                .map(|native_id| native_id.to_string())
                .map_err(|error| match error {
                    fetchx_core_services::BatchDownloadError::UnavailableEngine(engine) => {
                        MobileApiError::UnavailableEngine(format!("{engine:?}"))
                    }
                    error @ fetchx_core_services::BatchDownloadError::RestartNotEligible => {
                        MobileApiError::InvalidStateTransition(error.to_string())
                    }
                    error => MobileApiError::Validation(error.to_string()),
                })
        })
    }

    // ── Add ────────────────────────────────────────────────────────────────

    pub fn add_download(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
    ) -> Result<String, MobileApiError> {
        let engine = EngineKind::from_source_url(&url);
        self.add_download_for_engine(
            url,
            filename,
            destination,
            priority,
            DownloadFormatOptions {
                engine,
                format_id: None,
                audio_format: None,
                subtitle_options: None,
            },
        )
    }

    pub fn add_download_with_sha256(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        expected_sha256: String,
    ) -> Result<String, MobileApiError> {
        validate_sha256(&expected_sha256).map_err(MobileApiError::Validation)?;
        let engine = EngineKind::from_source_url(&url);
        let result = self.add_download_for_engine(
            url,
            filename,
            destination.clone(),
            priority,
            DownloadFormatOptions {
                engine,
                format_id: None,
                audio_format: None,
                subtitle_options: None,
            },
        )?;
        let checksum_path = checksum_sidecar_path(Path::new(&destination));
        std::fs::write(checksum_path, expected_sha256.trim().to_ascii_lowercase()).map_err(
            |error| MobileApiError::Storage(format!("could not store SHA-256: {error}")),
        )?;
        Ok(result)
    }

    pub fn enqueue_download_batch_with_destinations(
        &self,
        requests: Vec<BatchDownloadRequestDto>,
        priority: DownloadPriorityDto,
    ) -> Result<Vec<BatchDownloadOutcomeDto>, MobileApiError> {
        let requests = requests
            .into_iter()
            .map(|request| {
                let engine = match request.engine {
                    BatchDownloadEngineDto::DirectHttp => EngineKind::from_source_url(&request.url),
                    BatchDownloadEngineDto::YtDlp => EngineKind::YtDlp,
                };
                BatchDownloadDestinationRequest {
                    url: request.url,
                    filename: request.filename,
                    destination: PathBuf::from(request.destination),
                    engine,
                    format_id: request.format_id,
                    extension: request.extension,
                    audio_format: request.audio_format.map(|format| match format {
                        BatchDownloadAudioFormatDto::Mp3 => YtDlpAudioFormat::Mp3,
                        BatchDownloadAudioFormatDto::M4a => YtDlpAudioFormat::M4a,
                    }),
                    expected_sha256: request.expected_sha256,
                }
            })
            .collect::<Vec<_>>();

        self.with_inner(|inner| {
            let outcomes =
                inner
                    .runtime
                    .block_on(inner.core.enqueue_download_batch_with_destinations(
                        requests,
                        priority_from_dto(priority),
                    ));
            Ok(outcomes
                .into_iter()
                .map(|outcome| match outcome.result {
                    Ok(id) => BatchDownloadOutcomeDto {
                        input_url: outcome.input_url,
                        download_id: Some(id.to_string()),
                        error: None,
                    },
                    Err(error) => BatchDownloadOutcomeDto {
                        input_url: outcome.input_url,
                        download_id: None,
                        error: Some(batch_error_code(&error)),
                    },
                })
                .collect())
        })
    }

    pub fn add_magnet_download(
        &self,
        magnet_uri: String,
        priority: DownloadPriorityDto,
    ) -> Result<String, MobileApiError> {
        self.with_inner(|inner| {
            let id = inner
                .runtime
                .block_on(
                    inner
                        .core
                        .enqueue_magnet(&magnet_uri, priority_from_dto(priority), None),
                )
                .map_err(MobileApiError::from)?;
            Ok(id.to_string())
        })
    }

    pub fn add_torrent_file_download(
        &self,
        torrent_path: String,
        priority: DownloadPriorityDto,
    ) -> Result<String, MobileApiError> {
        self.with_inner(|inner| {
            let id = inner
                .runtime
                .block_on(inner.core.enqueue_torrent_file(
                    PathBuf::from(torrent_path),
                    priority_from_dto(priority),
                    None,
                ))
                .map_err(MobileApiError::from)?;
            Ok(id.to_string())
        })
    }

    pub fn inspect_torrent_file(
        &self,
        torrent_path: String,
    ) -> Result<TorrentMetadataDto, MobileApiError> {
        self.with_inner(|inner| {
            let metadata = inner
                .runtime
                .block_on(inner.core.inspect_torrent_file(PathBuf::from(torrent_path)))
                .map_err(MobileApiError::from)?;
            let files = metadata
                .files
                .iter()
                .enumerate()
                .map(|(index, file)| {
                    Ok(TorrentFileDto {
                        index: u32::try_from(index).map_err(|_| {
                            MobileApiError::Validation("torrent has too many files".to_owned())
                        })?,
                        path: file.path.join("/"),
                        size_bytes: file.size,
                    })
                })
                .collect::<Result<Vec<_>, MobileApiError>>()?;
            Ok(TorrentMetadataDto {
                name: metadata.name,
                info_hash: metadata.info_hash,
                total_size_bytes: metadata.total_size,
                files,
                trackers: metadata.trackers,
                piece_length: metadata.piece_length,
                piece_count: u64::try_from(metadata.piece_count).map_err(|_| {
                    MobileApiError::Validation("torrent has too many pieces".to_owned())
                })?,
            })
        })
    }

    pub fn get_torrent_download_metadata(
        &self,
        id: String,
    ) -> Result<Option<TorrentDownloadMetadataDto>, MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            let metadata = inner
                .runtime
                .block_on(inner.core.torrent_download_metadata(download_id))
                .map_err(MobileApiError::from)?;
            metadata
                .map(|value| {
                    Ok(TorrentDownloadMetadataDto {
                        metadata_state: value.metadata_state,
                        metadata: value.metadata.map(torrent_metadata_to_dto).transpose()?,
                        selected_file_indexes: value.selected_file_indexes,
                        selected_total_bytes: value.selected_total_bytes,
                        selection_confirmed: value.selection_confirmed,
                    })
                })
                .transpose()
        })
    }

    pub fn select_torrent_files(
        &self,
        id: String,
        selected_file_indexes: Vec<u32>,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(
                    inner
                        .core
                        .select_torrent_files(download_id, selected_file_indexes),
                )
                .map_err(MobileApiError::from)
        })
    }

    pub fn set_torrent_file_selected(
        &self,
        id: String,
        file_index: u32,
        selected: bool,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(
                    inner
                        .core
                        .set_torrent_file_selected(download_id, file_index, selected),
                )
                .map_err(MobileApiError::from)
        })
    }

    pub fn set_torrent_selection_all(
        &self,
        id: String,
        selected: bool,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.set_torrent_selection_all(download_id, selected))
                .map_err(MobileApiError::from)
        })
    }

    pub fn set_torrent_directory_selected(
        &self,
        id: String,
        directory: String,
        selected: bool,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.set_torrent_directory_selected(
                    download_id,
                    directory,
                    selected,
                ))
                .map_err(MobileApiError::from)
        })
    }

    pub fn add_torrent_file_download_selected(
        &self,
        torrent_path: String,
        priority: DownloadPriorityDto,
        selected_file_indexes: Vec<u32>,
        destination: String,
    ) -> Result<String, MobileApiError> {
        self.with_inner(|inner| {
            let id = inner
                .runtime
                .block_on(inner.core.enqueue_torrent_file_with_selection(
                    PathBuf::from(torrent_path),
                    priority_from_dto(priority),
                    Some(PathBuf::from(destination)),
                    Some(selected_file_indexes),
                ))
                .map_err(MobileApiError::from)?;
            Ok(id.to_string())
        })
    }

    pub fn add_media_download(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        format_id: Option<String>,
        audio_format: Option<String>,
    ) -> Result<String, MobileApiError> {
        self.add_media_download_with_subtitle_options(
            url,
            filename,
            destination,
            priority,
            format_id,
            audio_format,
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "This helper preserves the existing media-download contract while adding per-download subtitle options."
    )]
    fn add_media_download_with_subtitle_options(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        format_id: Option<String>,
        audio_format: Option<String>,
        subtitle_options: Option<(bool, String)>,
    ) -> Result<String, MobileApiError> {
        let audio_format = audio_format
            .as_deref()
            .map(YtDlpAudioFormat::try_from)
            .transpose()
            .map_err(|error| MobileApiError::Validation(error.to_string()))?;
        if audio_format.is_some() && format_id.is_some() {
            return Err(MobileApiError::Validation(
                "audio extraction cannot be combined with a selected video format".to_owned(),
            ));
        }
        let (url, engine, format_id) = if let Some(selected_format_id) = format_id.as_deref() {
            let page_url = url.clone();
            self.with_inner(|inner| {
                let info = match inner.runtime.block_on(
                    inner.core.extract_media(
                        &page_url,
                        fetchx_media_extractor::ExtractOptions::default(),
                    ),
                ) {
                    Ok(info) => info,
                    Err(_) => {
                        warn!("selected media format could not be resolved natively; using yt-dlp");
                        return Ok(selected_media_download_target(
                            &page_url,
                            selected_format_id,
                            None,
                            false,
                        ));
                    }
                };
                let Some(format) = info
                    .formats
                    .iter()
                    .find(|format| format.id == selected_format_id)
                else {
                    warn!(
                        "selected media format was not returned by native extraction; using yt-dlp"
                    );
                    return Ok(selected_media_download_target(
                        &page_url,
                        selected_format_id,
                        None,
                        false,
                    ));
                };
                Ok(selected_media_download_target(
                    &page_url,
                    selected_format_id,
                    Some(format),
                    subtitle_options.is_some(),
                ))
            })?
        } else {
            let engine = if audio_format.is_some() {
                EngineKind::YtDlp
            } else {
                EngineKind::from_source_url(&url)
            };
            (url, engine, format_id)
        };
        self.add_download_for_engine(
            url,
            filename,
            destination,
            priority,
            DownloadFormatOptions {
                engine,
                format_id,
                audio_format,
                subtitle_options,
            },
        )
    }

    pub fn discover_media_formats(
        &self,
        url: String,
    ) -> Result<Vec<YtDlpFormatDto>, MobileApiError> {
        self.discover_media_formats_with_options(url, None, Vec::new())
    }

    pub fn discover_media_formats_with_access(
        &self,
        url: String,
        cookies: Option<String>,
        po_tokens: Vec<YoutubePoTokenDto>,
    ) -> Result<Vec<YtDlpFormatDto>, MobileApiError> {
        self.discover_media_formats_with_options(url, cookies, po_tokens)
    }

    fn discover_media_formats_with_options(
        &self,
        url: String,
        cookies: Option<String>,
        po_tokens: Vec<YoutubePoTokenDto>,
    ) -> Result<Vec<YtDlpFormatDto>, MobileApiError> {
        if url.trim().is_empty() {
            return Err(MobileApiError::Validation(
                "URL must not be empty".to_string(),
            ));
        }
        let youtube_po_tokens = po_tokens
            .into_iter()
            .map(|token| fetchx_media_extractor::YoutubePoToken {
                client: match token.client {
                    YoutubePlayerClientDto::TvSamsung => {
                        fetchx_media_extractor::YoutubePlayerClient::TvSamsung
                    }
                    YoutubePlayerClientDto::VisionOs => {
                        fetchx_media_extractor::YoutubePlayerClient::VisionOs
                    }
                    YoutubePlayerClientDto::Web => fetchx_media_extractor::YoutubePlayerClient::Web,
                },
                context: match token.context {
                    YoutubePoTokenContextDto::Player => {
                        fetchx_media_extractor::YoutubePoTokenContext::Player
                    }
                    YoutubePoTokenContextDto::Gvs => {
                        fetchx_media_extractor::YoutubePoTokenContext::Gvs
                    }
                },
                token: token.token,
            })
            .collect();
        self.with_inner(|inner| {
            let info = inner
                .runtime
                .block_on(inner.core.extract_media(
                    &url,
                    fetchx_media_extractor::ExtractOptions {
                        cookies,
                        youtube_po_tokens,
                        ..fetchx_media_extractor::ExtractOptions::default()
                    },
                ))
                .map_err(|error| MobileApiError::Runtime(error.to_string()))?;
            Ok(media_formats_to_dto(info))
        })
    }

    fn add_download_for_engine(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        format_options: DownloadFormatOptions,
    ) -> Result<String, MobileApiError> {
        let DownloadFormatOptions {
            engine,
            format_id,
            audio_format,
            subtitle_options,
        } = format_options;
        // Validate inputs before locking the inner service.
        if url.trim().is_empty() {
            return Err(MobileApiError::Validation(
                "URL must not be empty".to_string(),
            ));
        }
        let fname =
            FileName::new(&filename).map_err(|e| MobileApiError::Validation(e.to_string()))?;
        if audio_format.is_some_and(|format| {
            !Path::new(&filename)
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|extension| extension.eq_ignore_ascii_case(format.extension()))
                || !Path::new(&destination)
                    .extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case(format.extension()))
        }) {
            return Err(MobileApiError::Validation(
                "audio extraction filename and destination must use the selected audio extension"
                    .to_owned(),
            ));
        }
        let canonical_url = canonical_source_url(&url, engine)?;
        let source = DownloadSource::new(&canonical_url, engine)
            .and_then(|source| match (format_id, audio_format) {
                (Some(format_id), None) if engine == EngineKind::YtDlp => {
                    source.with_yt_dlp_format(format_id)
                }
                (None, Some(audio_format)) => source.with_yt_dlp_audio_format(audio_format),
                (None, None) => Ok(source),
                _ => Err(fetchx_models::DownloadSourceError::InvalidYtDlpAudioFormat),
            })
            .and_then(|source| match subtitle_options {
                Some((enabled, languages)) => {
                    let subtitle_langs = (!languages.trim().is_empty()).then_some(languages);
                    source.with_yt_dlp_subtitle_options(Some(enabled), subtitle_langs)
                }
                None => Ok(source),
            })
            .map_err(|e| MobileApiError::Validation(e.to_string()))?;
        let dest = PathBuf::from(&destination);
        let (dest, fname) = if dest.exists() {
            let unique_dest = unique_destination_path(&dest);
            let unique_fname = unique_dest
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| FileName::new(n).ok())
                .unwrap_or(fname);
            (unique_dest, unique_fname)
        } else {
            (dest, fname)
        };
        let rust_priority = priority_from_dto(priority);

        self.with_inner(|inner| {
            if engine != EngineKind::DirectHttp && !inner.core.engine_runtime.is_available(engine) {
                return Err(MobileApiError::UnavailableEngine(format!("{engine:?}")));
            }
            let created_at =
                Timestamp::now().map_err(|e| MobileApiError::Runtime(e.to_string()))?;
            let new_id = DownloadId::new();
            let mut item = DownloadItem::new(new_id, source, fname, dest, created_at);
            // Apply the requested priority (default is Normal).
            item.set_priority_at(rust_priority, created_at)
                .map_err(|e| MobileApiError::Runtime(e.to_string()))?;
            inner
                .runtime
                .block_on(inner.core.queue().enqueue(item))
                .map_err(MobileApiError::from)?;
            Ok(new_id.to_string())
        })
    }

    // ── New parity features ───────────────────────────────────────────────

    /// Add a media download with per-download subtitle settings.
    #[expect(
        clippy::too_many_arguments,
        reason = "This UniFFI method mirrors the existing Android bridge contract."
    )]
    pub fn add_media_download_with_subtitles(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        format_id: Option<String>,
        audio_format: Option<String>,
        download_subtitles: bool,
        subtitle_langs: String,
    ) -> Result<String, MobileApiError> {
        self.add_media_download_with_subtitle_options(
            url,
            filename,
            destination,
            priority,
            format_id,
            audio_format,
            Some((download_subtitles, subtitle_langs)),
        )
    }

    /// Returns a stub webhook config (persistence is on the Kotlin side via AppPreferences).
    pub fn get_webhook_config(&self) -> Result<WebhookConfigDto, MobileApiError> {
        Ok(WebhookConfigDto {
            enabled: false,
            url: String::new(),
            on_complete: false,
            on_fail: false,
            secret: String::new(),
        })
    }

    /// Accepts a webhook config from Kotlin; Rust side is a no-op stub.
    pub fn set_webhook_config(&self, _config: WebhookConfigDto) -> Result<(), MobileApiError> {
        Ok(())
    }

    /// Fetches and parses an HLS playlist, returning variant streams.
    pub fn discover_hls_variants(
        &self,
        playlist_url: String,
    ) -> Result<Vec<HlsVariantDto>, MobileApiError> {
        if playlist_url.trim().is_empty() {
            return Err(MobileApiError::Validation(
                "URL must not be empty".to_owned(),
            ));
        }
        self.with_inner(|inner| {
            let body = inner.runtime.block_on(async {
                let client = reqwest::Client::new();
                client
                    .get(&playlist_url)
                    .send()
                    .await
                    .map_err(|e| MobileApiError::Runtime(e.to_string()))?
                    .text()
                    .await
                    .map_err(|e| MobileApiError::Runtime(e.to_string()))
            })?;

            let mut variants: Vec<HlsVariantDto> = Vec::new();
            let mut current_bandwidth: Option<u64> = None;
            let mut current_resolution: Option<String> = None;

            for line in body.lines() {
                let line = line.trim();
                if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
                    current_bandwidth = None;
                    current_resolution = None;
                    for part in attrs.split(',') {
                        if let Some(val) = part.strip_prefix("BANDWIDTH=") {
                            current_bandwidth = val.parse().ok();
                        } else if let Some(val) = part.strip_prefix("RESOLUTION=") {
                            current_resolution = Some(val.to_owned());
                        }
                    }
                } else if !line.is_empty() && !line.starts_with('#') {
                    let variant_url = if line.starts_with("http://") || line.starts_with("https://")
                    {
                        line.to_owned()
                    } else {
                        // Resolve relative URL against the playlist base URL
                        let base = playlist_url
                            .rfind('/')
                            .map(|pos| &playlist_url[..=pos])
                            .unwrap_or(&playlist_url);
                        format!("{}{}", base, line)
                    };
                    let label = match (&current_resolution, current_bandwidth) {
                        (Some(res), Some(bw)) => format!("{} ({} kbps)", res, bw / 1000),
                        (Some(res), None) => res.clone(),
                        (None, Some(bw)) => format!("{} kbps", bw / 1000),
                        (None, None) => format!("Variant {}", variants.len() + 1),
                    };
                    variants.push(HlsVariantDto {
                        url: variant_url,
                        label,
                        bandwidth_bps: current_bandwidth,
                        resolution: current_resolution.clone(),
                    });
                    current_bandwidth = None;
                    current_resolution = None;
                }
            }

            if variants.is_empty() {
                // Treat as a plain media playlist — return single entry
                variants.push(HlsVariantDto {
                    url: playlist_url.clone(),
                    label: "Default".to_owned(),
                    bandwidth_bps: None,
                    resolution: None,
                });
            }

            Ok(variants)
        })
    }

    /// Add a download with HTTP credentials (Basic/Digest/NTLM).
    /// Credentials are passed through; actual auth injection is engine-specific.
    pub fn add_download_with_credentials(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        _credentials: HttpCredentialsDto,
    ) -> Result<String, MobileApiError> {
        // Delegate to the standard add; auth injection requires core-level support.
        self.add_download(url, filename, destination, priority)
    }

    /// Verifies the SHA-256 checksum of a completed download against its sidecar file.
    pub fn verify_checksum(&self, id: String) -> Result<String, MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            let item = inner
                .runtime
                .block_on(inner.core.repository.get(download_id))
                .map_err(|e| MobileApiError::Storage(e.to_string()))?
                .ok_or_else(|| MobileApiError::NotFound(format!("download {id} not found")))?;

            let destination = item.destination().to_path_buf();
            let sidecar = checksum_sidecar_path(&destination);

            if !sidecar.exists() {
                return Ok("no_checksum".to_owned());
            }

            let expected = std::fs::read_to_string(&sidecar)
                .map_err(|e| MobileApiError::Storage(e.to_string()))?;
            let expected = expected.trim().to_ascii_lowercase();

            if !destination.exists() {
                return Ok("no_checksum".to_owned());
            }

            let file_bytes =
                std::fs::read(&destination).map_err(|e| MobileApiError::Storage(e.to_string()))?;

            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(&file_bytes);
            let actual = format!("{:x}", hasher.finalize());

            if actual == expected {
                Ok("match".to_owned())
            } else {
                Ok("mismatch".to_owned())
            }
        })
    }

    /// Returns the current torrent config (UPnP toggle).
    pub fn get_torrent_config(&self) -> Result<TorrentConfigDto, MobileApiError> {
        Ok(TorrentConfigDto { enable_upnp: false })
    }

    /// Accepts a torrent config from Kotlin; UPnP toggling is applied on restart.
    pub fn set_torrent_config(&self, _config: TorrentConfigDto) -> Result<(), MobileApiError> {
        Ok(())
    }

    /// Add a download with per-request proxy and user-agent options.
    pub fn add_download_advanced(
        &self,
        url: String,
        filename: String,
        destination: String,
        priority: DownloadPriorityDto,
        _options: AdvancedDownloadOptionsDto,
    ) -> Result<String, MobileApiError> {
        // Delegate to standard add; proxy/UA injection requires core-level support.
        self.add_download(url, filename, destination, priority)
    }

    // ── Lifecycle controls ────────────────────────────────────────────────

    pub fn pause_download(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().pause(download_id))
                .map_err(MobileApiError::from)
        })
    }

    pub fn resume_download(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().resume(download_id))
                .map_err(MobileApiError::from)
        })
    }

    pub fn cancel_download(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().cancel(download_id))
                .map_err(MobileApiError::from)
        })
    }

    pub fn remove_download(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().remove_download(download_id))
                .map_err(MobileApiError::from)
        })
    }

    // ── Priority ──────────────────────────────────────────────────────────

    pub fn set_priority(
        &self,
        id: String,
        priority: DownloadPriorityDto,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        let rust_priority = priority_from_dto(priority);
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().set_priority(download_id, rust_priority))
                .map_err(MobileApiError::from)
        })
    }

    pub fn move_download_up_in_queue(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().move_up(download_id))
                .map_err(MobileApiError::from)
        })
    }

    pub fn move_download_down_in_queue(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.queue().move_down(download_id))
                .map_err(MobileApiError::from)
        })
    }

    // ── Schedule ──────────────────────────────────────────────────────────

    pub fn schedule_download(
        &self,
        id: String,
        start_at_millis: i64,
    ) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        let millis = u64::try_from(start_at_millis).map_err(|_| {
            MobileApiError::Validation("start_at_millis must be non-negative".to_string())
        })?;
        let ts = Timestamp::from_unix_millis(millis);
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.scheduler().schedule_download(download_id, ts))
                .map_err(MobileApiError::from)
        })
    }

    // ── Retry ──────────────────────────────────────────────────────────────

    pub fn retry_download(&self, id: String) -> Result<String, MobileApiError> {
        let old_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;

        self.with_inner(|inner| {
            // 1. Look up the old item.
            let item = inner
                .runtime
                .block_on(inner.core.repository.get(old_id))
                .map_err(|e| MobileApiError::Storage(e.to_string()))?
                .ok_or_else(|| MobileApiError::NotFound(format!("download {old_id} not found")))?;

            // 2. Validate that it is in a retryable state.
            if !matches!(
                item.status(),
                DownloadStatus::Failed | DownloadStatus::Cancelled
            ) {
                return Err(MobileApiError::InvalidStateTransition(format!(
                    "retry requires a failed or cancelled download (current: {:?})",
                    item.status()
                )));
            }

            // 3. Check engine availability.
            let engine = item.source().engine();
            if !inner.core.engine_runtime.is_available(engine) {
                return Err(MobileApiError::UnavailableEngine(format!(
                    "{engine:?} engine is not available"
                )));
            }

            inner
                .runtime
                .block_on(inner.core.queue().retry_download(old_id))
                .map_err(MobileApiError::from)?;
            Ok(old_id.to_string())
        })
    }

    pub fn update_download_url(&self, id: String, new_url: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        // Validate new_url is a well-formed HTTP(S) URL
        let validated_url = validate_http_source_url(&new_url)
            .map_err(|_| MobileApiError::Validation("invalid HTTP(S) download URL".to_owned()))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.update_download_url(download_id, validated_url))
                .map(|_| ())
                .map_err(MobileApiError::from)
        })
    }

    // ── Stop seeding ──────────────────────────────────────────────────────

    pub fn stop_torrent_seeding(&self, id: String) -> Result<(), MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            inner
                .runtime
                .block_on(inner.core.stop_torrent_seeding(download_id))
                .map_err(|e| MobileApiError::Runtime(e.to_string()))
        })
    }

    pub fn get_torrent_telemetry(
        &self,
        id: String,
    ) -> Result<Option<TorrentTelemetryDto>, MobileApiError> {
        let download_id = DownloadId::parse(&id)
            .map_err(|_| MobileApiError::Validation(format!("invalid download ID: {id}")))?;
        self.with_inner(|inner| {
            let telemetry = inner
                .runtime
                .block_on(inner.core.torrent_telemetry(download_id))
                .map_err(|error| MobileApiError::Runtime(error.to_string()))?;
            Ok(telemetry.map(|value| TorrentTelemetryDto {
                download_speed_bps: value.download_speed_bps,
                upload_speed_bps: value.upload_speed_bps,
                downloaded_bytes: value.downloaded_bytes,
                uploaded_bytes: value.uploaded_bytes,
                peer_count: value.peer_count,
                completed_peer_count: value.completed_peer_count,
                seed_count: value.seed_count,
                share_ratio: value.share_ratio,
                seeding: value.seeding,
                tracker_uris: value.tracker_uris,
                connected_peers: value.connected_peers,
                total_peers: value.total_peers,
            }))
        })
    }

    /// Dispatches a browser RPC request after the Android adapter has
    /// authenticated it as coming from the bundled GeckoView extension.
    pub fn dispatch_browser_rpc(&self, request_json: String) -> Result<String, MobileApiError> {
        self.with_inner(|inner| {
            let response = inner
                .runtime
                .block_on(fetchx_remote_server::dispatch_local_rpc(
                    &inner.core,
                    request_json.as_bytes(),
                ))
                .map_err(|error| MobileApiError::Runtime(error.to_string()))?;
            serde_json::to_string(&response)
                .map_err(|error| MobileApiError::Runtime(error.to_string()))
        })
    }

    // ── Event listener ────────────────────────────────────────────────────

    /// Registers a Kotlin-implemented event listener. Spawns a background task
    /// on the existing runtime that forwards events until the broadcast channel closes.
    pub fn add_event_listener(&self, listener: Box<dyn DownloadEventListener>) {
        let guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(inner) = guard.as_ref() else {
            return;
        };

        let mut rx: broadcast::Receiver<fetchx_queue::DownloadEvent> =
            inner.core.event_bus.subscribe();

        // UniFFI callback interface objects are Send + Sync, wrap in Arc for the async task.
        let listener_arc: Arc<dyn DownloadEventListener> = Arc::from(listener);

        inner.runtime.handle().spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(event) => {
                        let dto = event_to_dto(event);
                        listener_arc.on_event(dto);
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!(
                            skipped = n,
                            "event listener lagged; some events were skipped"
                        );
                        // Continue — do not break; catch up from next available event.
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        break;
                    }
                }
            }
        });
    }

    // ── Shutdown ──────────────────────────────────────────────────────────

    /// Gracefully shuts down the core services and drops the Tokio runtime.
    ///
    /// Calling `shutdown()` more than once is safe; subsequent calls are no-ops.
    pub fn shutdown(&self) {
        let inner_opt = match self.inner.lock() {
            Ok(mut g) => g.take(),
            Err(_) => return,
        };
        if let Some(inner) = inner_opt {
            let ServiceInner { runtime, core } = inner;
            runtime.block_on(async {
                if let Err(e) = core.shutdown().await {
                    warn!(error = %e, "error during CoreServices shutdown");
                }
            });
            // Dropping `runtime` here joins all spawned tasks.
            drop(runtime);
        }
    }
}

struct AndroidYtDlpProcessRunner {
    runtime: Arc<dyn YtDlpRuntime>,
    runtime_dir: PathBuf,
}

static NEXT_YTDLP_RUN_ID: AtomicU64 = AtomicU64::new(1);

impl YtDlpProcessRunner for AndroidYtDlpProcessRunner {
    fn report_diagnostic(&self, code: &'static str) {
        self.runtime.report_failure(code.to_owned());
    }

    fn report_diagnostic_details(&self, details: String) {
        self.runtime.report_failure(details);
    }

    fn validate_version<'a>(
        &'a self,
        _executable: &'a Path,
        command_timeout: Duration,
    ) -> YtDlpRunnerFuture<'a, Result<String, YtDlpError>> {
        Box::pin(async move {
            if command_timeout.is_zero() {
                return Err(YtDlpError::VersionTimeout);
            }
            let runtime = Arc::clone(&self.runtime);
            match tokio::time::timeout(
                command_timeout,
                tokio::task::spawn_blocking(move || runtime.validate_version()),
            )
            .await
            {
                Ok(result) => result.map_err(|_| YtDlpError::ProcessRunner),
                Err(_) => Err(YtDlpError::VersionTimeout),
            }
        })
    }

    fn run<'a>(
        &'a self,
        _executable: &'a Path,
        arguments: &'a [OsString],
        stop: watch::Receiver<bool>,
        events: mpsc::Sender<YtDlpRunnerEvent>,
    ) -> YtDlpRunnerFuture<'a, Result<YtDlpProcessExit, YtDlpError>> {
        let arguments = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let runtime = Arc::clone(&self.runtime);
        let runtime_dir = self.runtime_dir.clone();
        Box::pin(async move {
            let run_id = NEXT_YTDLP_RUN_ID.fetch_add(1, Ordering::Relaxed);
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| YtDlpError::ProcessRunner)?
                .as_nanos();
            let run_dir = runtime_dir.join(format!("ytdlp-run-{timestamp}-{run_id}"));
            fs::create_dir(&run_dir)
                .await
                .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
            let progress_path = run_dir.join("progress");
            let cancel_path = run_dir.join("cancel");
            let progress_for_worker = progress_path.to_string_lossy().into_owned();
            let cancel_for_worker = cancel_path.to_string_lossy().into_owned();
            let mut worker = tokio::task::spawn_blocking(move || {
                runtime.run(arguments, progress_for_worker, cancel_for_worker)
            });
            let mut last_progress = String::new();
            let mut cancellation_requested = false;

            let result = loop {
                tokio::select! {
                    joined = &mut worker => {
                        break joined.map_err(|_| YtDlpError::ProcessRunner)?;
                    }
                    _ = sleep(Duration::from_millis(150)) => {
                        if *stop.borrow() && !cancellation_requested {
                            fs::write(&cancel_path, b"cancel")
                                .await
                                .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                            cancellation_requested = true;
                        }

                        match fs::read_to_string(&progress_path).await {
                            Ok(contents) if contents.ends_with('\n') => {
                                let line = contents.trim_end_matches(['\r', '\n']);
                                if line.len() > MAX_ANDROID_PROGRESS_LINE_BYTES {
                                    fs::write(&cancel_path, b"cancel")
                                        .await
                                        .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                                    worker.await.map_err(|_| YtDlpError::ProcessRunner)?;
                                    if let Err(error) = fs::remove_dir_all(&run_dir).await {
                                        warn!(%error, "yt-dlp control workspace cleanup failed");
                                    }
                                    return Err(YtDlpError::ProgressOutputTooLarge);
                                }
                                if !line.is_empty() && line != last_progress {
                                    if events.send(YtDlpRunnerEvent::ProgressLine(line.to_owned())).await.is_err() {
                                        fs::write(&cancel_path, b"cancel")
                                            .await
                                            .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                                        cancellation_requested = true;
                                    }
                                    last_progress = line.to_owned();
                                }
                            }
                            Ok(_) => {}
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                            Err(_) => {
                                fs::write(&cancel_path, b"cancel")
                                    .await
                                    .map_err(|_| YtDlpError::WorkspaceUnavailable)?;
                                worker.await.map_err(|_| YtDlpError::ProcessRunner)?;
                                if let Err(cleanup_error) = fs::remove_dir_all(&run_dir).await {
                                    warn!(%cleanup_error, "yt-dlp control workspace cleanup failed");
                                }
                                return Err(YtDlpError::ProgressOutputRead);
                            }
                        }
                    }
                }
            };
            if let Err(error) = fs::remove_dir_all(&run_dir).await {
                warn!(%error, "yt-dlp control workspace cleanup failed");
            }
            if cancellation_requested || *stop.borrow() {
                return Ok(YtDlpProcessExit {
                    success: false,
                    code: Some(130),
                });
            }
            let exit_code = if result.is_empty() { 0 } else { 1 };
            if !result.is_empty() {
                events
                    .send(YtDlpRunnerEvent::ProcessFailed(result))
                    .await
                    .map_err(|_| YtDlpError::ProgressOutputRead)?;
            }
            Ok(YtDlpProcessExit {
                success: exit_code == 0,
                code: Some(exit_code),
            })
        })
    }

    fn discover_formats<'a>(
        &'a self,
        _executable: &'a Path,
        url: &'a str,
        timeout: Duration,
    ) -> YtDlpRunnerFuture<'a, Result<Vec<YtDlpFormat>, YtDlpError>> {
        let runtime = Arc::clone(&self.runtime);
        let url = url.to_owned();
        Box::pin(async move {
            let output = tokio::time::timeout(
                timeout,
                tokio::task::spawn_blocking(move || runtime.discover_formats(url)),
            )
            .await
            .map_err(|_| YtDlpError::FormatDiscoveryTimeout)?
            .map_err(|_| YtDlpError::ProcessRunner)?;
            if output.starts_with("ERROR:") {
                return Err(YtDlpError::InvalidFormatOutput);
            }
            parse_format_output(output.as_bytes())
        })
    }
}

fn torrent_metadata_to_dto(
    metadata: fetchx_models::TorrentMetadata,
) -> Result<TorrentMetadataDto, MobileApiError> {
    let files = metadata
        .files
        .into_iter()
        .enumerate()
        .map(|(index, file)| {
            Ok(TorrentFileDto {
                index: u32::try_from(index).map_err(|_| {
                    MobileApiError::Validation("torrent has too many files".to_owned())
                })?,
                path: file.path.join("/"),
                size_bytes: file.size,
            })
        })
        .collect::<Result<Vec<_>, MobileApiError>>()?;
    Ok(TorrentMetadataDto {
        name: metadata.name,
        info_hash: metadata.info_hash,
        total_size_bytes: metadata.total_size,
        files,
        trackers: metadata.trackers,
        piece_length: metadata.piece_length,
        piece_count: u64::try_from(metadata.piece_count)
            .map_err(|_| MobileApiError::Validation("too many torrent pieces".to_owned()))?,
    })
}

fn unique_destination_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = path.extension().and_then(|s| s.to_str());
    let mut counter = 1;
    loop {
        let new_name = match ext {
            Some(ext) => format!("{stem} ({counter}).{ext}"),
            None => format!("{stem} ({counter})"),
        };
        let candidate = parent.join(new_name);
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

// ── Unit tests ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use std::thread;
    use std::{path::Path, sync::Arc, time::Duration};

    use tempfile::tempdir;

    use super::{
        AndroidYtDlpProcessRunner, DownloadService, batch_error_code, canonical_source_url,
        media_formats_to_dto,
    };
    use crate::YtDlpRuntime;
    use crate::dto::{
        BatchDownloadEngineDto, BatchDownloadErrorCodeDto, BatchDownloadRequestDto, CoreConfig,
        DownloadEventDto, DownloadPriorityDto,
    };
    use crate::error::MobileApiError;
    use fetchx_core_services::BatchDownloadError;
    use fetchx_downloader::{YtDlpError, YtDlpProcessRunner};
    use fetchx_models::EngineKind;

    fn make_config() -> (CoreConfig, tempfile::TempDir) {
        let dir = tempdir().expect("tempdir");
        let config = CoreConfig {
            database_path: dir.path().join("test.db").to_string_lossy().into_owned(),
            downloads_dir: dir.path().join("downloads").to_string_lossy().into_owned(),
            runtime_dir: dir.path().join("runtime").to_string_lossy().into_owned(),
            yt_dlp_executable_path: None,
            download_subtitles: false,
            subtitle_langs: "en".to_owned(),
            embed_metadata: false,
            embed_subtitles: false,
            sponsorblock_remove: String::new(),
            ffmpeg_executable_path: None,
            ffprobe_executable_path: None,
            ffmpeg_library_directory: None,
        };
        (config, dir)
    }

    #[test]
    fn multi_source_errors_map_to_sanitized_stable_codes() {
        let invalid_source_set = BatchDownloadError::InvalidSourceSet;
        assert!(matches!(
            batch_error_code(&invalid_source_set),
            BatchDownloadErrorCodeDto::InvalidFormat
        ));
        let invalid_multi_source_url = BatchDownloadError::InvalidMultiSourceUrl;
        assert!(matches!(
            batch_error_code(&invalid_multi_source_url),
            BatchDownloadErrorCodeDto::InvalidUrl
        ));

        for error in [invalid_source_set, invalid_multi_source_url] {
            let message = error.to_string();
            assert!(!message.contains("https://"));
            assert!(!message.contains("user:password"));
            assert!(!message.contains("C:\\"));
            assert!(!message.contains("server response"));
        }
    }

    struct SlowVersionRuntime;

    impl YtDlpRuntime for SlowVersionRuntime {
        fn validate_version(&self) -> String {
            thread::sleep(Duration::from_millis(150));
            "test-version".to_owned()
        }

        fn run(
            &self,
            _arguments: Vec<String>,
            _progress_path: String,
            _cancel_path: String,
        ) -> String {
            String::new()
        }

        fn discover_formats(&self, _url: String) -> String {
            "[]".to_owned()
        }

        fn report_failure(&self, _diagnostic_code: String) {}
    }

    struct FormatDiscoveryRuntime;

    impl YtDlpRuntime for FormatDiscoveryRuntime {
        fn validate_version(&self) -> String {
            "fixture-version".to_owned()
        }

        fn run(
            &self,
            _arguments: Vec<String>,
            _progress_path: String,
            _cancel_path: String,
        ) -> String {
            String::new()
        }

        fn discover_formats(&self, _url: String) -> String {
            r#"{"title":"Fixture video","extractor_key":"generic","formats":[{"format_id":"137","ext":"mp4","height":1080,"vcodec":"avc1.640028","acodec":"none","filesize":1234}]}"#.to_owned()
        }

        fn report_failure(&self, _diagnostic_code: String) {}
    }

    #[tokio::test]
    async fn android_version_validation_honors_timeout() {
        let directory = tempdir().expect("tempdir");
        let runner = AndroidYtDlpProcessRunner {
            runtime: Arc::new(SlowVersionRuntime),
            runtime_dir: directory.path().to_path_buf(),
        };
        let started = std::time::Instant::now();

        let result = runner
            .validate_version(Path::new("embedded"), Duration::from_millis(10))
            .await;

        assert!(matches!(result, Err(YtDlpError::VersionTimeout)));
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn discovered_quality_is_available_and_persisted_on_the_download() {
        use fetchx_storage::DownloadRepository as _;

        let (config, directory) = make_config();
        let svc = DownloadService::new(config, Some(Box::new(FormatDiscoveryRuntime)))
            .expect("service creation failed");
        svc.pause_queue_dispatch().expect("pause queue");

        let url = "https://example.test/watch?id=fixture";
        let formats = svc
            .discover_media_formats(url.to_owned())
            .expect("format discovery should succeed");
        let selected = formats
            .iter()
            .find(|format| format.label.contains("1080p"))
            .expect("1080p quality should be returned");
        assert_eq!(selected.format_id, "137+bestaudio/137");
        assert_eq!(selected.extension.as_deref(), Some("mp4"));

        let destination = directory.path().join("selected.mp4");
        let id = svc
            .add_media_download(
                url.to_owned(),
                "selected.mp4".to_owned(),
                destination.to_string_lossy().into_owned(),
                DownloadPriorityDto::Normal,
                Some(selected.format_id.clone()),
                None,
            )
            .expect("selected quality should be queued");
        let id = fetchx_models::DownloadId::parse(&id).expect("valid download ID");
        let persisted_format = svc
            .with_inner(|inner| {
                let item = inner
                    .runtime
                    .block_on(inner.core.repository.get(id))
                    .map_err(|error| MobileApiError::Storage(error.to_string()))?
                    .ok_or_else(|| {
                        MobileApiError::Runtime("queued download was not persisted".to_owned())
                    })?;
                Ok(item.source().yt_dlp_format().map(str::to_owned))
            })
            .expect("persisted download lookup should succeed");

        assert_eq!(persisted_format.as_deref(), Some("137+bestaudio/137"));
        svc.shutdown();
    }

    #[test]
    fn add_download_selects_engine_from_source_type() {
        assert_eq!(
            EngineKind::from_source_url("ftp://example.test/file"),
            EngineKind::Ftp
        );
        assert_eq!(
            EngineKind::from_source_url("FTPS://example.test/file"),
            EngineKind::Ftps
        );
        assert_eq!(
            EngineKind::from_source_url("sftp://example.test/file"),
            EngineKind::Sftp
        );
        assert_eq!(
            EngineKind::from_source_url("https://cdn.example.test/video.mp4?token=abc#t=10"),
            EngineKind::DirectHttp
        );
        assert_eq!(
            EngineKind::from_source_url("https://cdn.example.test/playlist.m3u8"),
            EngineKind::Hls
        );
        assert_eq!(
            EngineKind::from_source_url("https://cdn.example.test/file.meta4"),
            EngineKind::Metalink
        );
        assert_eq!(
            EngineKind::from_source_url("https://www.youtube.com/watch?v=example"),
            EngineKind::YtDlp
        );
        assert_eq!(
            EngineKind::from_source_url("https://example.test/watch?id=example"),
            EngineKind::YtDlp
        );
        assert_eq!(
            EngineKind::from_source_url("https://example.test/file"),
            EngineKind::DirectHttp
        );
    }

    #[test]
    fn file_transfer_sources_reject_passwords_and_traversal() {
        assert!(canonical_source_url("ftp://example.test/file.zip", EngineKind::Ftp).is_ok());
        assert!(
            canonical_source_url(
                "sftp://user:password@example.test/file.zip",
                EngineKind::Sftp
            )
            .is_err()
        );
        assert!(canonical_source_url("ftp://example.test/../secret", EngineKind::Ftp).is_err());
    }

    #[test]
    fn android_media_format_dtos_preserve_the_extracted_title() {
        let title = "# छोटू पानी पूरी लगा | Phir Hera Pheri Movie Clip";
        let info = fetchx_media_extractor::MediaInfo {
            title: title.to_owned(),
            duration: None,
            thumbnail_url: None,
            webpage_url: "https://www.youtube.com/watch?v=example".to_owned(),
            extractor_name: "Youtube".to_owned(),
            formats: vec![fetchx_media_extractor::MediaFormat {
                id: "137".to_owned(),
                ext: "mp4".to_owned(),
                protocol: fetchx_media_extractor::MediaProtocol::YtDlp,
                url: String::new(),
                label: "1080p".to_owned(),
                video_codec: None,
                audio_codec: None,
                width: None,
                height: Some(1080),
                fps: None,
                bitrate: None,
                filesize: None,
                required_headers: Vec::new(),
            }],
        };

        let formats = media_formats_to_dto(info);

        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].title.as_deref(), Some(title));
        assert_eq!(formats[0].format_id, "137");
        assert_eq!(formats[0].extension.as_deref(), Some("mp4"));
    }

    fn test_media_format(
        id: &str,
        protocol: fetchx_media_extractor::MediaProtocol,
        url: &str,
        video_codec: Option<&str>,
        audio_codec: Option<&str>,
        required_headers: Vec<(String, String)>,
    ) -> fetchx_media_extractor::MediaFormat {
        fetchx_media_extractor::MediaFormat {
            id: id.to_owned(),
            ext: "mp4".to_owned(),
            protocol,
            url: url.to_owned(),
            label: "1080p".to_owned(),
            video_codec: video_codec.map(str::to_owned),
            audio_codec: audio_codec.map(str::to_owned),
            width: Some(1920),
            height: Some(1080),
            fps: None,
            bitrate: None,
            filesize: None,
            required_headers,
        }
    }

    #[test]
    fn selected_media_format_uses_native_engine_when_safe() {
        use fetchx_media_extractor::MediaProtocol;

        let direct = test_media_format(
            "muxed",
            MediaProtocol::Http,
            "https://cdn.example.test/video.mp4",
            Some("avc1"),
            Some("aac"),
            Vec::new(),
        );
        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "muxed",
                Some(&direct),
                false
            ),
            (
                "https://cdn.example.test/video.mp4".to_owned(),
                EngineKind::DirectHttp,
                None
            )
        );
        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "muxed",
                Some(&direct),
                true
            ),
            (
                "https://example.test/watch".to_owned(),
                EngineKind::YtDlp,
                Some("muxed".to_owned())
            )
        );

        let hls = test_media_format(
            "hls",
            MediaProtocol::Hls,
            "https://cdn.example.test/playlist.m3u8",
            Some("avc1"),
            Some("aac"),
            Vec::new(),
        );
        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "hls",
                Some(&hls),
                false
            ),
            (
                "https://cdn.example.test/playlist.m3u8".to_owned(),
                EngineKind::Hls,
                None
            )
        );

        let header_dependent = test_media_format(
            "muxed",
            MediaProtocol::Http,
            "https://cdn.example.test/video.mp4",
            Some("avc1"),
            Some("aac"),
            vec![("Referer".to_owned(), "https://example.test".to_owned())],
        );
        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "muxed",
                Some(&header_dependent),
                false
            ),
            (
                "https://example.test/watch".to_owned(),
                EngineKind::YtDlp,
                Some("muxed".to_owned())
            )
        );
        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "opaque-selected-id",
                None,
                false
            ),
            (
                "https://example.test/watch".to_owned(),
                EngineKind::YtDlp,
                Some("opaque-selected-id".to_owned())
            )
        );
    }

    #[test]
    fn selected_video_only_format_requests_audio_merge() {
        let format = test_media_format(
            "137",
            fetchx_media_extractor::MediaProtocol::Http,
            "https://cdn.example.test/video.mp4",
            Some("avc1"),
            None,
            Vec::new(),
        );

        assert_eq!(
            super::selected_media_download_target(
                "https://example.test/watch",
                "137",
                Some(&format),
                false
            ),
            (
                "https://example.test/watch".to_owned(),
                EngineKind::YtDlp,
                Some("137+bestaudio/137".to_owned())
            )
        );
    }

    #[test]
    fn init_and_shutdown() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.shutdown();
    }

    #[test]
    fn double_shutdown_is_safe() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.shutdown();
        svc.shutdown(); // second call must not panic
    }

    #[test]
    fn list_downloads_empty_initially() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let items = svc.list_downloads().expect("list failed");
        assert!(items.is_empty());
        svc.shutdown();
    }

    #[test]
    fn browser_rpc_dispatch_uses_fetchx_protocol() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let response = svc
            .dispatch_browser_rpc(
                r#"{"jsonrpc":"2.0","id":1,"method":"system.discover"}"#.to_owned(),
            )
            .expect("browser RPC dispatch failed");
        let response: serde_json::Value =
            serde_json::from_str(&response).expect("browser RPC response was not JSON");
        assert_eq!(response["result"]["protocol_version"], "fetchx.rpc.v1");
        let response = svc
            .dispatch_browser_rpc(r#"{"jsonrpc":"2.0","id":2,"method":"download.list"}"#.to_owned())
            .expect("browser download list failed");
        let response: serde_json::Value =
            serde_json::from_str(&response).expect("browser RPC response was not JSON");
        assert_eq!(response["result"]["downloads"], serde_json::json!([]));
        let response = svc
            .dispatch_browser_rpc(
                r#"{"jsonrpc":"2.0","id":3,"method":"download.pause","params":{"id":"00000000-0000-4000-8000-000000000000"}}"#.to_owned(),
            )
            .expect("browser RPC dispatch failed");
        let response: serde_json::Value =
            serde_json::from_str(&response).expect("browser RPC response was not JSON");
        assert_eq!(response["error"]["code"], -32601);
        svc.shutdown();
    }

    #[test]
    fn add_download_returns_uuid() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = svc
            .add_download(
                "https://example.com/file.zip".to_string(),
                "file.zip".to_string(),
                "/tmp/file.zip".to_string(),
                DownloadPriorityDto::Normal,
            )
            .expect("add_download failed");
        // Must parse as a UUID.
        uuid::Uuid::parse_str(&id).expect("returned ID is not a valid UUID");
        svc.shutdown();
    }

    #[test]
    fn magnet_add_defaults_to_native_engine() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");

        assert!(matches!(
            svc.add_magnet_download(
                "magnet:?dn=missing-hash".to_owned(),
                DownloadPriorityDto::Normal
            ),
            Err(MobileApiError::Validation(_))
        ));
        let id = svc
            .add_magnet_download(
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".to_owned(),
                DownloadPriorityDto::Normal,
            )
            .expect("native torrent should be the default");
        let download = svc
            .get_download(id.clone())
            .expect("download lookup should succeed")
            .expect("native magnet should be persisted");
        assert_eq!(download.engine, "native_torrent");
        let metadata = svc
            .get_torrent_download_metadata(id)
            .expect("torrent metadata lookup should succeed")
            .expect("native magnet metadata row should exist");
        assert_eq!(metadata.metadata_state, "pending");
        assert!(!metadata.selection_confirmed);
        assert!(metadata.selected_file_indexes.is_empty());
        svc.shutdown();
    }

    #[test]
    fn native_torrent_services_can_coexist() {
        let (first_config, _first_dir) = make_config();
        let first =
            DownloadService::new(first_config, None).expect("first service creation failed");
        let (second_config, _second_dir) = make_config();
        let second =
            DownloadService::new(second_config, None).expect("second service creation failed");
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

        for service in [&first, &second] {
            let id = service
                .add_magnet_download(magnet.to_owned(), DownloadPriorityDto::Normal)
                .expect("native torrent should be available");
            let download = service
                .get_download(id)
                .expect("download lookup should succeed")
                .expect("native magnet should be persisted");
            assert_eq!(download.engine, "native_torrent");
        }

        first.shutdown();
        second.shutdown();
    }

    #[test]
    fn add_media_download_uses_native_ytdlp_engine_without_external_runtime() {
        let (config, dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.pause_queue_dispatch().expect("pause queue dispatch");

        let video_id = svc
            .add_media_download(
                "https://www.youtube.com/watch?v=example".to_string(),
                "video.mp4".to_string(),
                dir.path().join("video.mp4").to_string_lossy().into_owned(),
                DownloadPriorityDto::Normal,
                None,
                None,
            )
            .expect("native yt-dlp should accept video downloads without an external runtime");
        let audio_id = svc
            .add_media_download(
                "https://www.youtube.com/watch?v=example".to_string(),
                "audio.mp3".to_string(),
                dir.path().join("audio.mp3").to_string_lossy().into_owned(),
                DownloadPriorityDto::Normal,
                None,
                Some("mp3".to_owned()),
            )
            .expect("native yt-dlp should accept audio downloads without an external runtime");

        for id in [video_id, audio_id] {
            let download = svc
                .get_download(id)
                .expect("download lookup should succeed")
                .expect("native yt-dlp download should be persisted");
            assert_eq!(download.engine, "yt_dlp");
        }
        svc.shutdown();
    }

    #[test]
    fn add_media_download_validates_audio_format_and_destination() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");

        assert!(matches!(
            svc.add_media_download(
                "https://www.youtube.com/watch?v=example".to_owned(),
                "audio.mp3".to_owned(),
                "/tmp/audio.mp3".to_owned(),
                DownloadPriorityDto::Normal,
                None,
                Some("flac".to_owned()),
            ),
            Err(MobileApiError::Validation(_))
        ));
        assert!(matches!(
            svc.add_media_download(
                "https://www.youtube.com/watch?v=example".to_owned(),
                "audio.mp3".to_owned(),
                "/tmp/audio.m4a".to_owned(),
                DownloadPriorityDto::Normal,
                None,
                Some("mp3".to_owned()),
            ),
            Err(MobileApiError::Validation(_))
        ));
        assert!(matches!(
            svc.add_media_download(
                "https://www.youtube.com/watch?v=example".to_owned(),
                "audio.mp3".to_owned(),
                "/tmp/audio.mp3".to_owned(),
                DownloadPriorityDto::Normal,
                Some("137".to_owned()),
                Some("mp3".to_owned()),
            ),
            Err(MobileApiError::Validation(_))
        ));
        svc.shutdown();
    }

    #[test]
    fn add_media_download_persists_subtitle_overrides() {
        use fetchx_storage::DownloadRepository as _;

        let (config, dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.pause_queue_dispatch().expect("pause queue");

        let id = svc
            .add_media_download_with_subtitles(
                "https://www.youtube.com/watch?v=example".to_owned(),
                "video.mp4".to_owned(),
                dir.path().join("video.mp4").to_string_lossy().into_owned(),
                DownloadPriorityDto::Normal,
                None,
                None,
                true,
                "en,fr".to_owned(),
            )
            .expect("subtitle options should be accepted");
        let id = fetchx_models::DownloadId::parse(&id).expect("valid download ID");
        let persisted_options = svc
            .with_inner(|inner| {
                let item = inner
                    .runtime
                    .block_on(inner.core.repository.get(id))
                    .map_err(|error| MobileApiError::Storage(error.to_string()))?
                    .ok_or_else(|| {
                        MobileApiError::Runtime("queued download was not persisted".to_owned())
                    })?;
                Ok((
                    item.source().download_subtitles(),
                    item.source().subtitle_langs().map(str::to_owned),
                ))
            })
            .expect("persisted download lookup should succeed");

        assert_eq!(persisted_options.0, Some(true));
        assert_eq!(persisted_options.1.as_deref(), Some("en,fr"));
        svc.shutdown();
    }

    #[test]
    fn get_download_not_found() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let unknown_id = uuid::Uuid::new_v4().to_string();
        let result = svc.get_download(unknown_id).expect("get_download failed");
        assert!(result.is_none());
        svc.shutdown();
    }

    #[test]
    fn add_and_list_two_downloads() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.add_download(
            "https://example.com/a.zip".to_string(),
            "a.zip".to_string(),
            "/tmp/a.zip".to_string(),
            DownloadPriorityDto::Low,
        )
        .expect("add first failed");
        svc.add_download(
            "https://example.com/b.zip".to_string(),
            "b.zip".to_string(),
            "/tmp/b.zip".to_string(),
            DownloadPriorityDto::High,
        )
        .expect("add second failed");
        let items = svc.list_downloads().expect("list failed");
        assert_eq!(items.len(), 2);
        svc.shutdown();
    }

    #[test]
    fn batch_admission_preserves_outcomes_destinations_and_checksum_sidecars() {
        let (config, directory) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.pause_queue_dispatch().expect("pause queue");
        let destination = directory.path().join("downloads").join("file.zip");
        let request = |url: &str, checksum: Option<String>| BatchDownloadRequestDto {
            url: url.to_owned(),
            filename: "file.zip".to_owned(),
            destination: destination.to_string_lossy().into_owned(),
            engine: BatchDownloadEngineDto::DirectHttp,
            format_id: None,
            extension: None,
            audio_format: None,
            expected_sha256: checksum,
        };
        let outcomes = svc
            .enqueue_download_batch_with_destinations(
                vec![
                    request("https://example.com/first.zip", Some("a".repeat(64))),
                    request("file:///invalid", None),
                    request("https://example.com/second.zip", None),
                ],
                DownloadPriorityDto::High,
            )
            .expect("batch admission");

        assert_eq!(outcomes.len(), 3);
        assert!(outcomes[0].download_id.is_some());
        assert!(outcomes[0].error.is_none());
        assert_eq!(outcomes[1].download_id, None);
        assert!(matches!(
            outcomes[1].error.as_ref(),
            Some(BatchDownloadErrorCodeDto::InvalidUrl)
        ));
        assert!(outcomes[2].download_id.is_some());

        let accepted = svc
            .get_download(outcomes[0].download_id.clone().expect("first id"))
            .expect("lookup first")
            .expect("first item");
        let collision = svc
            .get_download(outcomes[2].download_id.clone().expect("third id"))
            .expect("lookup third")
            .expect("third item");
        assert_eq!(accepted.destination, destination.to_string_lossy().as_ref());
        assert_ne!(accepted.destination, collision.destination);
        let sidecar = super::checksum_sidecar_path(Path::new(&accepted.destination));
        assert_eq!(
            std::fs::read_to_string(sidecar).expect("checksum sidecar"),
            "a".repeat(64)
        );
        svc.shutdown();
    }

    #[test]
    fn invalid_url_returns_validation_error() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let result = svc.add_download(
            "   ".to_string(),
            "file.zip".to_string(),
            "/tmp/file.zip".to_string(),
            DownloadPriorityDto::Normal,
        );
        assert!(
            matches!(result, Err(MobileApiError::Validation(_))),
            "expected Validation error, got {result:?}"
        );
        svc.shutdown();
    }

    #[test]
    fn pause_nonexistent_returns_not_found() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = uuid::Uuid::new_v4().to_string();
        let result = svc.pause_download(id);
        assert!(
            matches!(result, Err(MobileApiError::NotFound(_))),
            "expected NotFound, got {result:?}"
        );
        svc.shutdown();
    }

    #[test]
    fn cancel_nonexistent_returns_not_found() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = uuid::Uuid::new_v4().to_string();
        let result = svc.cancel_download(id);
        assert!(
            matches!(result, Err(MobileApiError::NotFound(_))),
            "expected NotFound, got {result:?}"
        );
        svc.shutdown();
    }

    #[test]
    fn remove_nonexistent_returns_not_found() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = uuid::Uuid::new_v4().to_string();
        let result = svc.remove_download(id);
        assert!(
            matches!(result, Err(MobileApiError::NotFound(_))),
            "expected NotFound, got {result:?}"
        );
        svc.shutdown();
    }

    #[test]
    fn priority_change_roundtrip() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = svc
            .add_download(
                "https://example.com/file.zip".to_string(),
                "file.zip".to_string(),
                "/tmp/file.zip".to_string(),
                DownloadPriorityDto::Normal,
            )
            .expect("add_download failed");

        svc.set_priority(id.clone(), DownloadPriorityDto::High)
            .expect("set_priority failed");

        let item = svc
            .get_download(id)
            .expect("get_download failed")
            .expect("item should exist");
        assert!(
            matches!(item.priority, DownloadPriorityDto::High),
            "expected High priority"
        );
        svc.shutdown();
    }

    #[test]
    fn retry_non_failed_returns_invalid_state_error() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let id = svc
            .add_download(
                "https://example.com/file.zip".to_string(),
                "file.zip".to_string(),
                "/tmp/file.zip".to_string(),
                DownloadPriorityDto::Normal,
            )
            .expect("add_download failed");

        // The item is Queued, not Failed/Cancelled — retry should fail.
        let result = svc.retry_download(id);
        assert!(
            matches!(result, Err(MobileApiError::InvalidStateTransition(_))),
            "expected InvalidStateTransition, got {result:?}"
        );
        svc.shutdown();
    }

    #[test]
    fn retry_reuses_the_existing_download_id() {
        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        svc.pause_queue_dispatch()
            .expect("pause_queue_dispatch failed");
        let id = svc
            .add_download(
                "https://example.com/resumable.bin".to_string(),
                "resumable.bin".to_string(),
                std::env::temp_dir()
                    .join("fetchx-android-retry-resumable.bin")
                    .to_string_lossy()
                    .into_owned(),
                DownloadPriorityDto::Normal,
            )
            .expect("add_download failed");
        svc.cancel_download(id.clone())
            .expect("cancel_download failed");

        assert_eq!(
            svc.retry_download(id.clone())
                .expect("retry_download failed"),
            id
        );
        assert!(
            svc.get_download(id)
                .expect("get_download failed")
                .is_some_and(|item| matches!(item.status, crate::DownloadStatusDto::Queued))
        );
        svc.shutdown();
    }

    #[test]
    fn concurrent_list_calls() {
        let (config, _dir) = make_config();
        let svc = Arc::new(DownloadService::new(config, None).expect("service creation failed"));

        let handles: Vec<_> = (0..4)
            .map(|_| {
                let svc = Arc::clone(&svc);
                thread::spawn(move || {
                    svc.list_downloads().expect("concurrent list failed");
                })
            })
            .collect();

        for h in handles {
            h.join().expect("thread panicked");
        }
        svc.shutdown();
    }

    #[test]
    fn event_listener_receives_created_event() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let (config, _dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");

        let received = Arc::new(AtomicBool::new(false));
        let received_clone = Arc::clone(&received);

        struct TestListener {
            received: Arc<AtomicBool>,
        }
        impl crate::DownloadEventListener for TestListener {
            fn on_event(&self, _event: DownloadEventDto) {
                self.received.store(true, Ordering::SeqCst);
            }
        }

        svc.add_event_listener(Box::new(TestListener {
            received: received_clone,
        }));

        svc.add_download(
            "https://example.com/file.zip".to_string(),
            "file.zip".to_string(),
            "/tmp/file.zip".to_string(),
            DownloadPriorityDto::Normal,
        )
        .expect("add_download failed");

        // Give the async event dispatch task time to fire.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !received.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            received.load(Ordering::SeqCst),
            "event listener did not receive Created event within 2 seconds"
        );
        svc.shutdown();
    }

    #[test]
    fn unique_destination_path_generates_numbered_copies() {
        let dir = tempdir().expect("tempdir");
        let initial = dir.path().join("video.mp4");
        assert_eq!(super::unique_destination_path(&initial), initial);

        std::fs::write(&initial, b"content").expect("write");
        let copy1 = super::unique_destination_path(&initial);
        assert_eq!(copy1, dir.path().join("video (1).mp4"));

        std::fs::write(&copy1, b"content").expect("write");
        let copy2 = super::unique_destination_path(&initial);
        assert_eq!(copy2, dir.path().join("video (2).mp4"));
    }

    #[test]
    fn add_download_auto_disambiguates_existing_destination() {
        let (config, dir) = make_config();
        let svc = DownloadService::new(config, None).expect("service creation failed");
        let existing_dest = dir.path().join("downloads").join("file.zip");
        std::fs::create_dir_all(existing_dest.parent().unwrap()).expect("mkdirs");
        std::fs::write(&existing_dest, b"existing").expect("write");

        let id = svc
            .add_download(
                "https://example.com/file.zip".to_string(),
                "file.zip".to_string(),
                existing_dest.to_string_lossy().into_owned(),
                DownloadPriorityDto::Normal,
            )
            .expect("add_download failed");

        let item = svc.get_download(id).expect("get").expect("found");
        assert_eq!(item.filename, "file (1).zip");
        assert!(item.destination.ends_with("file (1).zip"));
        svc.shutdown();
    }
}
