use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use fetchx_core::{DownloadStateMachine, StateMachineError};
use fetchx_models::{
    DiagnosticComponent, DiagnosticEvent, DiagnosticLevel, DownloadId, DownloadItem,
    DownloadProgress, DownloadStatus, EngineKind, HttpCredentials, Timestamp, TimestampError,
    global_diagnostics,
};
use fetchx_storage::DownloadRepository;
use reqwest::{
    Client, Method, Response, StatusCode, Url,
    header::{
        ACCEPT_RANGES, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE,
        LAST_MODIFIED, LOCATION, RANGE, RETRY_AFTER,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    fs::{self, File, OpenOptions},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom},
    sync::watch,
    task::JoinSet,
    time::interval,
};
use tracing::{info, warn};

use crate::adaptive::{AdaptiveConfig, AdaptiveController, AdaptiveDecision, AdaptiveSample};
use crate::engine::{ManagedDownloadControl, ManagedDownloadEngine, ResourceDemand};
use crate::http_auth::{
    AuthKind, basic_header, digest_header, ntlm_authenticate_header, ntlm_negotiate_header,
    parse_ntlm_challenge, parse_www_authenticate,
};
use crate::origin_cooldown::HttpOriginCooldowns;
use crate::retry::{RetryPolicy, retry_after_delay};
use crate::segments::{self, Segment, SegmentResult, SegmentState};
use crate::{BandwidthControl, DownloadEngine, DownloadEngineError};

const DEFAULT_USER_AGENT: &str = concat!("fetchx/", env!("CARGO_PKG_VERSION"));
const MAX_SEGMENT_ATTEMPTS: u8 = 4;
const MAX_HTTP_SOURCE_URLS: usize = 16;
const MAX_HTTP_SOURCE_URL_LENGTH: usize = 8192;
const MAX_HTTP_SOURCE_SET_BYTES: u64 = 256 * 1024;
const ED2K_PART_SIZE: u64 = 9_728_000;

#[cfg(any(test, feature = "phase30-queue-fault-injection"))]
static INJECTED_WRITE_FAILURES: std::sync::Mutex<Vec<(String, std::io::ErrorKind)>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(any(test, feature = "phase30-queue-fault-injection"))]
pub fn inject_next_write_failure(id: DownloadId, kind: std::io::ErrorKind) {
    INJECTED_WRITE_FAILURES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((id.to_string(), kind));
}

#[cfg(any(test, feature = "phase30-queue-fault-injection"))]
fn take_injected_write_failure(id: DownloadId) -> Option<std::io::ErrorKind> {
    let mut failures = INJECTED_WRITE_FAILURES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = failures
        .iter()
        .position(|(download_id, _)| download_id == &id.to_string())?;
    Some(failures.remove(index).1)
}

fn measure_speed(bytes: u64, elapsed: Duration) -> Option<u64> {
    let elapsed_nanos = elapsed.as_nanos();
    if elapsed_nanos == 0 {
        return None;
    }
    let bytes_per_second = u128::from(bytes)
        .saturating_mul(1_000_000_000)
        .checked_div(elapsed_nanos)?;
    Some(bytes_per_second.min(u128::from(u64::MAX)) as u64)
}

/// Smooths `sample` into `previous` using an exponential moving average
/// with alpha = 0.3 (heavier weight on history, stable display).
/// Returns `None` only when there is no previous reading.
fn smooth_speed(previous: Option<u64>, sample: u64) -> u64 {
    match previous {
        None => sample,
        Some(prev) => {
            // EMA: new = 0.3 * sample + 0.7 * prev
            let smoothed =
                u128::from(sample).saturating_mul(3) + u128::from(prev).saturating_mul(7);
            u64::try_from(smoothed / 10).unwrap_or(u64::MAX)
        }
    }
}

fn estimate_remaining(total_bytes: u64, downloaded_bytes: u64, speed: Option<u64>) -> Option<u64> {
    let speed = speed.filter(|speed| *speed > 0)?;
    Some(total_bytes.saturating_sub(downloaded_bytes) / speed)
}

/// Timeouts, request identity, and progress checkpoint policy for HTTP downloads.
///
/// By default, progress is persisted after each MiB or one second, whichever comes
/// first. Connection and body-read timeouts default to 15 and 30 seconds.
#[derive(Clone, Debug)]
pub struct HttpEngineConfig {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub progress_bytes_interval: u64,
    pub progress_time_interval: Duration,
    pub user_agent: String,
    /// Optional HTTP/SOCKS5 proxy URL (e.g. "http://proxy:8080" or "socks5://host:1080").
    pub proxy_url: Option<String>,
    /// Maximum number of planned ranges; values outside 2..=64 disable segmentation.
    pub segment_count: usize,
    /// Files smaller than this threshold use the single-stream path.
    pub minimum_segmented_file_size: u64,
    /// Bounded throughput-driven concurrency control for segmented transfers.
    pub adaptive: AdaptiveConfig,
}

struct BodyContext {
    id: DownloadId,
    item: DownloadItem,
    expected_updated_at: Timestamp,
    total_bytes: Option<u64>,
    expected_response_bytes: Option<u64>,
    expected_source_size: Option<u64>,
    expected_source_md4: Option<String>,
    temporary_path: PathBuf,
}

#[derive(Clone, Debug)]
pub(crate) struct Ed2kSourceOverride {
    pub url: Url,
    pub size: u64,
    pub hash: String,
}

struct SegmentedContext {
    id: DownloadId,
    item: DownloadItem,
    expected_updated_at: Timestamp,
    status: DownloadStatus,
    url: Url,
    total_size: u64,
    segment_count: usize,
    validator: String,
    extra_headers: Vec<(String, String)>,
    sources: Option<Vec<HttpSegmentSource>>,
}

#[derive(Clone)]
struct HttpSegmentSource {
    url: Url,
    client: Client,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ResourceIdentity {
    #[serde(default = "resource_identity_version")]
    version: u8,
    url: String,
    validator: Option<String>,
    #[serde(default)]
    finalizing: bool,
    #[serde(default)]
    total_size: Option<u64>,
    #[serde(default)]
    segment_count: Option<usize>,
    /// Optional context headers supplied by the browser extension.
    /// Stored so that they survive a pause/resume cycle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra_headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    multi_source_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    multi_source_urls: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct HttpMultiSourceSet {
    version: u8,
    urls: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct ContentRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct UnsatisfiedRange {
    total: u64,
}

enum SegmentedOutcome {
    Completed(Box<DownloadItem>),
    Fallback,
}

enum SegmentedStop {
    Fallback,
    Cancelled,
    Paused,
    Failure(DownloadEngineError),
}

impl Default for HttpEngineConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(30),
            progress_bytes_interval: 1024 * 1024,
            progress_time_interval: Duration::from_secs(1),
            user_agent: DEFAULT_USER_AGENT.to_owned(),
            proxy_url: None,
            segment_count: 64,
            minimum_segmented_file_size: 4 * 1024 * 1024,
            adaptive: AdaptiveConfig::default(),
        }
    }
}

/// Single-stream HTTP/HTTPS downloader with validated Range-based resume.
pub struct DirectHttpEngine<R> {
    repository: R,
    state_machine: DownloadStateMachine<R>,
    config: HttpEngineConfig,
    origin_cooldowns: Arc<HttpOriginCooldowns>,
    retry_credentials: Mutex<HashMap<DownloadId, HttpCredentials>>,
}

struct RetryCredentialCleanup<'a> {
    credentials: &'a Mutex<HashMap<DownloadId, HttpCredentials>>,
    id: DownloadId,
}

impl Drop for RetryCredentialCleanup<'_> {
    fn drop(&mut self) {
        if let Ok(mut credentials) = self.credentials.lock() {
            credentials.remove(&self.id);
        }
    }
}

impl<R> DirectHttpEngine<R>
where
    R: DownloadRepository + Clone,
{
    /// Creates an engine with the default client and progress configuration.
    pub fn new(repository: R) -> Result<Self, DownloadEngineError> {
        Self::with_config(repository, HttpEngineConfig::default())
    }

    /// Creates an engine with caller-selected timeouts, checkpoint, and adaptive policies.
    pub fn with_config(
        repository: R,
        config: HttpEngineConfig,
    ) -> Result<Self, DownloadEngineError> {
        if config.connect_timeout.is_zero()
            || config.read_timeout.is_zero()
            || config.progress_bytes_interval == 0
            || config.progress_time_interval.is_zero()
            || config.user_agent.trim().is_empty()
            || !config.adaptive.is_valid()
        {
            return Err(DownloadEngineError::InvalidConfiguration);
        }

        let state_machine = DownloadStateMachine::new(repository.clone());

        Ok(Self {
            repository,
            state_machine,
            config,
            origin_cooldowns: Arc::new(HttpOriginCooldowns::new()),
            retry_credentials: Mutex::new(HashMap::new()),
        })
    }

    /// Shares HTTP rate-limit cooldowns with other engines in the same service.
    pub fn with_origin_cooldowns(mut self, cooldowns: Arc<HttpOriginCooldowns>) -> Self {
        self.origin_cooldowns = cooldowns;
        self
    }

    /// Supplies credentials for one queued HTTP retry. They remain in memory
    /// only until that download attempt finishes.
    pub fn provide_credentials_for_retry(
        &self,
        id: DownloadId,
        credentials: HttpCredentials,
    ) -> Result<(), DownloadEngineError> {
        if credentials.username.is_empty()
            || credentials.username.len() > 4096
            || credentials.password.len() > 4096
        {
            return Err(DownloadEngineError::InvalidConfiguration);
        }
        self.retry_credentials
            .lock()
            .map_err(|_| DownloadEngineError::InvalidConfiguration)?
            .insert(id, credentials);
        Ok(())
    }

    pub fn clear_credentials_for_retry(&self, id: DownloadId) -> Result<(), DownloadEngineError> {
        self.retry_credentials
            .lock()
            .map_err(|_| DownloadEngineError::InvalidConfiguration)?
            .remove(&id);
        Ok(())
    }

    fn credentials_for_retry(
        &self,
        id: DownloadId,
    ) -> Result<Option<HttpCredentials>, DownloadEngineError> {
        self.retry_credentials
            .lock()
            .map(|credentials| credentials.get(&id).cloned())
            .map_err(|_| DownloadEngineError::InvalidConfiguration)
    }

    /// Runs a queued, paused, failed, or cancelled item, resuming its partial file if possible.
    /// Set the watch value to `true` to cancel cooperatively.
    ///
    /// The final destination is never overwritten. Response bytes are streamed into
    /// a sibling `.part` file and published without replacement after validation.
    pub async fn download(
        &self,
        id: DownloadId,
        cancellation: watch::Receiver<bool>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let (pause_sender, pause) = watch::channel(false);
        let (limit_sender, connection_limit) = watch::channel(self.config.adaptive.max_concurrency);
        let result = self
            .download_controlled(
                id,
                ManagedDownloadControl {
                    cancellation,
                    pause,
                    connection_limit,
                    resource_demand: None,
                    bandwidth: BandwidthControl::default(),
                },
                false,
                None,
            )
            .await;
        drop((pause_sender, limit_sender));
        result
    }

    pub(crate) async fn download_ed2k(
        &self,
        id: DownloadId,
        cancellation: watch::Receiver<bool>,
        source: Ed2kSourceOverride,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let (_pause_sender, pause) = watch::channel(false);
        let (_limit_sender, connection_limit) =
            watch::channel(self.config.adaptive.max_concurrency);
        self.download_managed_ed2k(
            id,
            ManagedDownloadControl {
                cancellation,
                pause,
                connection_limit,
                resource_demand: None,
                bandwidth: BandwidthControl::default(),
            },
            source,
        )
        .await
    }

    pub(crate) async fn download_managed_ed2k(
        &self,
        id: DownloadId,
        control: ManagedDownloadControl,
        source: Ed2kSourceOverride,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let url = parse_http_url_with_private_policy(
            source.url.as_str(),
            self.allow_loopback_benchmark_target(),
        )?;
        self.download_controlled(
            id,
            control,
            false,
            Some(Ed2kSourceOverride { url, ..source }),
        )
        .await
    }

    /// Like [`download`] but carries browser-supplied context headers
    /// (`Referer`, `User-Agent`, `Cookie`) that are written into the `.meta`
    /// sidecar before the first request so they survive pause/resume.
    ///
    /// `extra_headers` is a list of `(name, value)` pairs. Only the headers
    /// `Referer`, `User-Agent`, and `Cookie` are forwarded; any other names are
    /// silently ignored for security.
    pub async fn download_with_context(
        &self,
        id: DownloadId,
        cancellation: watch::Receiver<bool>,
        extra_headers: Vec<(String, String)>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        // Sanitise: only safe, whitelisted header names are forwarded.
        let safe_headers: Vec<(String, String)> = extra_headers
            .into_iter()
            .filter(|(name, value)| {
                let lower = name.to_ascii_lowercase();
                matches!(lower.as_str(), "referer" | "user-agent" | "cookie")
                    && !value.is_empty()
                    && value.bytes().all(|b| b >= 0x20 && b != 0x7F)
                    && value.len() <= 8192
            })
            .take(3) // at most one of each of the three allowed headers
            .collect();
        if !safe_headers.is_empty() {
            // Persist them now so they survive a resume.  The temporary path is
            // not yet known here — we write a stub sidecar that `download_prepared`
            // will merge when it writes the full `ResourceIdentity`.
            self.persist_context_headers(id, safe_headers).await?;
        }
        self.download(id, cancellation).await
    }

    pub(crate) async fn request_metalink_range(
        &self,
        source: &str,
        start: u64,
        end: u64,
        expected_total: Option<u64>,
        control: &mut ManagedDownloadControl,
    ) -> Result<(Response, u64), DownloadEngineError> {
        if end < start {
            return Err(DownloadEngineError::InvalidContentRange);
        }
        let url =
            parse_http_url_with_private_policy(source, self.allow_loopback_benchmark_target())?;
        let response = loop {
            if *control.cancellation.borrow_and_update() {
                return Err(DownloadEngineError::Cancelled);
            }
            if *control.pause.borrow() {
                return Err(DownloadEngineError::Paused);
            }
            tokio::select! {
                changed = control.cancellation.changed() => {
                    if changed.is_err() || *control.cancellation.borrow_and_update() {
                        return Err(DownloadEngineError::Cancelled);
                    }
                }
                changed = control.pause.changed() => {
                    if changed.is_err() || *control.pause.borrow() {
                        return Err(DownloadEngineError::Paused);
                    }
                }
                response = self.send_redirect_chain(
                    &url,
                    Some(start),
                    Some(end),
                    None,
                    None,
                    &[],
                ) => {
                    break response?;
                }
            }
        };

        if response.status() != StatusCode::PARTIAL_CONTENT
            || !same_http_target(response.url(), &url)
        {
            return Err(DownloadEngineError::RangeMismatch);
        }
        let range = parse_content_range(&response)?;
        let total = range
            .total
            .ok_or(DownloadEngineError::InvalidContentRange)?;
        let expected_length = end
            .checked_sub(start)
            .and_then(|length| length.checked_add(1))
            .ok_or(DownloadEngineError::ByteCountOverflow)?;
        if range.start != start
            || range.end != end
            || expected_total.is_some_and(|expected| expected != total)
            || parse_content_length(&response)?.is_some_and(|length| length != expected_length)
            || response
                .headers()
                .get(reqwest::header::CONTENT_ENCODING)
                .is_some_and(|encoding| !encoding.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(DownloadEngineError::RangeMismatch);
        }
        Ok((response, total))
    }

    /// Writes browser context headers into the per-download context store so they
    /// are available when `download_prepared` constructs the `ResourceIdentity`.
    async fn persist_context_headers(
        &self,
        id: DownloadId,
        headers: Vec<(String, String)>,
    ) -> Result<(), DownloadEngineError> {
        let item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        save_initial_context_headers(item.destination(), item.source().url(), headers).await
    }

    async fn download_controlled(
        &self,
        id: DownloadId,
        mut control: ManagedDownloadControl,
        already_downloading: bool,
        ed2k_source: Option<Ed2kSourceOverride>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let _credentials_cleanup = RetryCredentialCleanup {
            credentials: &self.retry_credentials,
            id,
        };
        let current = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let already_downloading = if already_downloading {
            true
        } else {
            match current.status() {
                DownloadStatus::Paused => {
                    self.state_machine
                        .transition(id, DownloadStatus::Downloading)
                        .await?;
                    true
                }
                DownloadStatus::Queued | DownloadStatus::Failed | DownloadStatus::Cancelled => {
                    self.state_machine
                        .transition(id, DownloadStatus::Preparing)
                        .await?;
                    false
                }
                status => {
                    return Err(DownloadEngineError::StateMachine(
                        StateMachineError::InvalidTransition {
                            from: status,
                            to: DownloadStatus::Preparing,
                        },
                    ));
                }
            }
        };

        let current_item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let sources = if ed2k_source.is_none() {
            load_http_multi_source_set(current_item.destination()).await?
        } else {
            None
        };
        let is_multi_source = sources.is_some();
        let result = if let Some(source_set) = sources {
            Box::pin(self.download_multi_source(id, source_set, &mut control)).await
        } else {
            let mut result = Box::pin(self.download_prepared(
                id,
                already_downloading,
                None,
                ed2k_source.as_ref(),
                &mut control,
            ))
            .await;
            let retry_started_at = Instant::now();
            let mut failed_attempts = 0_u8;

            while let Some(error) = result.as_ref().err() {
                if !is_retryable_body_failure(error) {
                    break;
                }
                match self
                    .can_resume_after_body_failure(id, ed2k_source.as_ref())
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }

                failed_attempts = failed_attempts.saturating_add(1);
                let Some(delay) =
                    RetryPolicy::HTTP.delay(failed_attempts, None, retry_started_at.elapsed())
                else {
                    Self::record_retry_diagnostic(
                        id,
                        "retry_exhausted",
                        "HTTP_INTERRUPTED_BODY",
                        DiagnosticLevel::Error,
                    );
                    break;
                };
                Self::record_retry_diagnostic(
                    id,
                    "retry_started",
                    "HTTP_INTERRUPTED_BODY",
                    DiagnosticLevel::Warn,
                );
                warn!(
                    download_id = %id,
                    engine = "direct_http",
                    attempt = failed_attempts.saturating_add(1),
                    max_attempts = RetryPolicy::HTTP.max_attempts,
                    delay_ms = delay.as_millis(),
                    "retrying interrupted HTTP response body"
                );

                if let Err(error) = wait_for_retry(delay, &mut control).await {
                    result = Err(error);
                    break;
                }
                result = Box::pin(self.download_prepared(
                    id,
                    true,
                    None,
                    ed2k_source.as_ref(),
                    &mut control,
                ))
                .await;
            }
            result
        };
        match result {
            Ok(item) => {
                if is_multi_source {
                    remove_http_multi_source_set(item.destination()).await?;
                }
                Ok(item)
            }
            Err(error) if error.is_paused() => {
                self.transition_to_paused(id).await?;
                info!(download_id = %id, "download paused");
                Err(error)
            }
            Err(error) if error.is_cancelled() || *control.cancellation.borrow() => {
                self.transition_to_cancelled(id).await?;
                info!(download_id = %id, "download cancelled");
                Err(DownloadEngineError::Cancelled)
            }
            Err(error) => {
                if let Err(state) = self.persist_failure(id, &error).await {
                    return Err(DownloadEngineError::FailurePersistence {
                        operation: Box::new(error),
                        state,
                    });
                }
                warn!(download_id = %id, "download failed");
                Err(error)
            }
        }
    }

    async fn download_multi_source(
        &self,
        id: DownloadId,
        source_set: HttpMultiSourceSet,
        control: &mut ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let current_item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let current_temporary = temporary_path(current_item.destination());
        let stored_identity = load_resource_identity(&current_temporary).await?;
        if stored_identity
            .as_ref()
            .is_some_and(|identity| identity.multi_source_sha256.is_some() && identity.finalizing)
            && let Some(completed) = self
                .recover_finalization(
                    &current_item,
                    &parse_http_url_with_private_policy(
                        &source_set.urls[0],
                        self.allow_loopback_benchmark_target(),
                    )?,
                    &current_temporary,
                    current_item.destination(),
                    None,
                )
                .await?
        {
            return Ok(completed);
        }
        let saved_cross_source_identity = stored_identity
            .as_ref()
            .is_some_and(|identity| identity.multi_source_sha256.is_some());
        let expected_sha256 = load_expected_sha256(current_item.destination()).await?;
        if saved_cross_source_identity && expected_sha256.is_none() {
            return Err(DownloadEngineError::InvalidConfiguration);
        }
        if fs::try_exists(current_item.destination())
            .await
            .map_err(DownloadEngineError::Io)?
        {
            return Err(DownloadEngineError::DestinationExists);
        }

        if (2..=64).contains(&self.config.segment_count)
            && self.config.minimum_segmented_file_size > 0
            && self.config.minimum_segmented_file_size < u64::MAX
            && let Some(expected_sha256) = expected_sha256
            && let Some((sources, total_size)) = self
                .probe_multi_source_ranges(&source_set.urls, &current_item, control)
                .await?
            && total_size >= 2
            && total_size >= self.config.minimum_segmented_file_size
        {
            match self
                .download_multi_source_segmented(
                    id,
                    source_set.urls.clone(),
                    expected_sha256,
                    sources,
                    total_size,
                    control,
                )
                .await
            {
                Ok(item) => return Ok(item),
                Err(error)
                    if error.is_cancelled() || error.is_paused() || !is_source_failure(&error) =>
                {
                    return Err(error);
                }
                Err(error) => {
                    let first_url = parse_http_url_with_private_policy(
                        &source_set.urls[0],
                        self.allow_loopback_benchmark_target(),
                    )?;
                    self.reset_for_source_switch(id, &first_url).await?;
                    return self
                        .download_ordered_sources(id, &source_set.urls, control, Some(error))
                        .await;
                }
            }
        }

        self.download_ordered_sources(id, &source_set.urls, control, None)
            .await
    }

    async fn download_ordered_sources(
        &self,
        id: DownloadId,
        urls: &[String],
        control: &mut ManagedDownloadControl,
        mut last_error: Option<DownloadEngineError>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        for (index, source) in urls.iter().enumerate() {
            let url =
                parse_http_url_with_private_policy(source, self.allow_loopback_benchmark_target())?;
            if index > 0 {
                self.reset_for_source_switch(id, &url).await?;
            }
            let current = self
                .repository
                .get(id)
                .await?
                .ok_or(DownloadEngineError::NotFound(id))?;
            match Box::pin(self.download_prepared(
                id,
                current.status() == DownloadStatus::Downloading,
                Some(&url),
                None,
                control,
            ))
            .await
            {
                Ok(item) => return Ok(item),
                Err(error)
                    if error.is_cancelled() || error.is_paused() || !is_source_failure(&error) =>
                {
                    return Err(error);
                }
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or(DownloadEngineError::InvalidConfiguration))
    }

    async fn probe_multi_source_ranges(
        &self,
        urls: &[String],
        item: &DownloadItem,
        control: &mut ManagedDownloadControl,
    ) -> Result<Option<(Vec<HttpSegmentSource>, u64)>, DownloadEngineError> {
        let temporary_path = temporary_path(item.destination());
        let extra_headers = load_resource_identity(&temporary_path)
            .await?
            .map(|identity| identity.extra_headers)
            .unwrap_or_default();
        let primary_url = parse_http_url_with_private_policy(
            item.source().url(),
            self.allow_loopback_benchmark_target(),
        )?;
        let mut sources = Vec::with_capacity(urls.len());
        let mut common_total = None;
        let mut all_valid = true;

        for source in urls {
            if *control.cancellation.borrow_and_update() {
                return Err(DownloadEngineError::Cancelled);
            }
            if *control.pause.borrow() {
                return Err(DownloadEngineError::Paused);
            }
            let url =
                parse_http_url_with_private_policy(source, self.allow_loopback_benchmark_target())?;
            self.wait_for_origin_cooldown(item.id(), &url, control)
                .await?;
            let source_headers = context_headers_for_source(&extra_headers, &url, &primary_url);
            let response = loop {
                let probe = self.send_redirect_chain(
                    &url,
                    Some(0),
                    Some(0),
                    None,
                    Some(item.id()),
                    &source_headers,
                );
                tokio::select! {
                    changed = control.cancellation.changed() => {
                        if changed.is_err() || *control.cancellation.borrow_and_update() {
                            return Err(DownloadEngineError::Cancelled);
                        }
                    }
                    changed = control.pause.changed() => {
                        if changed.is_err() || *control.pause.borrow_and_update() {
                            return Err(DownloadEngineError::Paused);
                        }
                    }
                    response = probe => match response {
                        Ok(response) => break Some(response),
                        Err(DownloadEngineError::InvalidUrl) => return Err(DownloadEngineError::InvalidUrl),
                        Err(_) => {
                            all_valid = false;
                            break None;
                        }
                    }
                }
            };
            let Some(response) = response else {
                continue;
            };
            self.origin_cooldowns.record_response(&url, &response);

            if response.status() != StatusCode::PARTIAL_CONTENT
                || !same_http_target(response.url(), &url)
            {
                all_valid = false;
                continue;
            }
            let range = match parse_content_range(&response) {
                Ok(range) => range,
                Err(_) => {
                    all_valid = false;
                    continue;
                }
            };
            let length = match parse_content_length(&response) {
                Ok(Some(length)) => length,
                _ => {
                    all_valid = false;
                    continue;
                }
            };
            if range.start != 0 || range.end != 0 || range.total.is_none() || length != 1 {
                all_valid = false;
                continue;
            }
            let total = range.total.unwrap_or_default();
            if total == 0 || common_total.is_some_and(|known| known != total) {
                all_valid = false;
                continue;
            }
            common_total = Some(total);
            let mut probe_response = response;
            let mut probe_body_bytes = 0_usize;
            let mut body_valid = true;
            loop {
                let chunk = tokio::select! {
                    changed = control.cancellation.changed() => {
                        if changed.is_err() || *control.cancellation.borrow_and_update() {
                            return Err(DownloadEngineError::Cancelled);
                        }
                        continue;
                    }
                    changed = control.pause.changed() => {
                        if changed.is_err() || *control.pause.borrow_and_update() {
                            return Err(DownloadEngineError::Paused);
                        }
                        continue;
                    }
                    chunk = probe_response.chunk() => chunk,
                };
                match chunk {
                    Ok(Some(bytes)) => {
                        probe_body_bytes = probe_body_bytes.saturating_add(bytes.len());
                        if probe_body_bytes > 1 {
                            body_valid = false;
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        body_valid = false;
                        break;
                    }
                }
            }
            if !body_valid || probe_body_bytes != 1 {
                all_valid = false;
                continue;
            }
            let client = self
                .client_for_url(&url, self.allow_loopback_benchmark_target())
                .await?;
            sources.push(HttpSegmentSource { url, client });
        }

        if !all_valid || sources.len() != urls.len() {
            return Ok(None);
        }
        Ok(common_total.map(|total| (sources, total)))
    }

    async fn download_multi_source_segmented(
        &self,
        id: DownloadId,
        urls: Vec<String>,
        expected_sha256: String,
        sources: Vec<HttpSegmentSource>,
        total_size: u64,
        control: &mut ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let mut item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let first_url = sources
            .first()
            .map(|source| source.url.clone())
            .ok_or(DownloadEngineError::InvalidConfiguration)?;
        let temporary_path = temporary_path(item.destination());
        let segment_count =
            segmented_layout(&temporary_path, self.config.segment_count, total_size).await?;
        if let Some(completed) = self
            .recover_finalization(&item, &first_url, &temporary_path, item.destination(), None)
            .await?
        {
            return Ok(completed);
        }

        let existing_identity = load_resource_identity(&temporary_path).await?;
        let can_resume = existing_identity.as_ref().is_some_and(|identity| {
            identity.multi_source_sha256.as_deref() == Some(expected_sha256.as_str())
                && identity.multi_source_urls == urls
                && identity.total_size == Some(total_size)
                && identity.segment_count == Some(segment_count)
        });
        if !can_resume {
            if let Some(identity) = existing_identity.as_ref()
                && let (Some(old_count), Some(old_total)) =
                    (identity.segment_count, identity.total_size)
            {
                cleanup_segment_files(&temporary_path, old_count, old_total).await?;
            }
            cleanup_segment_files(&temporary_path, segment_count, total_size).await?;
            remove_partial_file(&temporary_path).await?;
        }

        let extra_headers = existing_identity
            .as_ref()
            .map(|identity| identity.extra_headers.clone())
            .unwrap_or_default();
        let identity = ResourceIdentity {
            version: 1,
            url: first_url.to_string(),
            validator: None,
            finalizing: false,
            total_size: Some(total_size),
            segment_count: Some(segment_count),
            extra_headers: extra_headers.clone(),
            multi_source_sha256: Some(expected_sha256),
            multi_source_urls: urls,
        };
        save_resource_identity(&temporary_path, &identity).await?;
        let mut expected_updated_at = item.updated_at();
        let status = item.status();
        item.set_progress_at(
            DownloadProgress::new(0, Some(total_size), None, None)?,
            next_timestamp(item.updated_at())?,
        )?;
        self.persist_if_status(&item, status, expected_updated_at)
            .await?;
        expected_updated_at = item.updated_at();
        let segmented = self
            .download_segmented(
                SegmentedContext {
                    id,
                    item,
                    expected_updated_at,
                    status,
                    url: first_url,
                    total_size,
                    segment_count,
                    validator: String::new(),
                    extra_headers,
                    sources: Some(sources),
                },
                control,
            )
            .await?;
        match segmented {
            SegmentedOutcome::Completed(item) => Ok(*item),
            SegmentedOutcome::Fallback => Err(DownloadEngineError::RangeMismatch),
        }
    }

    async fn reset_for_source_switch(
        &self,
        id: DownloadId,
        next_url: &Url,
    ) -> Result<(), DownloadEngineError> {
        let item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let temporary_path = temporary_path(item.destination());
        if let Some(identity) = load_resource_identity(&temporary_path).await? {
            if let (Some(segment_count), Some(total_size)) =
                (identity.segment_count, identity.total_size)
            {
                cleanup_segment_files(&temporary_path, segment_count, total_size).await?;
            }
            match fs::symlink_metadata(&temporary_path).await {
                Ok(metadata) if metadata.file_type().is_file() => {
                    fs::remove_file(&temporary_path)
                        .await
                        .map_err(DownloadEngineError::Io)?;
                }
                Ok(_) => return Err(DownloadEngineError::InvalidPartialFile),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(DownloadEngineError::Io(error)),
            }
            save_resource_identity(
                &temporary_path,
                &ResourceIdentity {
                    version: 1,
                    url: next_url.to_string(),
                    validator: None,
                    finalizing: false,
                    total_size: None,
                    segment_count: None,
                    extra_headers: identity.extra_headers,
                    multi_source_sha256: None,
                    multi_source_urls: Vec::new(),
                },
            )
            .await?;
        }
        Ok(())
    }

    async fn can_resume_after_body_failure(
        &self,
        id: DownloadId,
        ed2k_source: Option<&Ed2kSourceOverride>,
    ) -> Result<bool, DownloadEngineError> {
        let item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let temporary_path = temporary_path(item.destination());
        let Some(partial_size) = inspect_partial_file(&temporary_path).await? else {
            return Ok(false);
        };
        if partial_size == 0 {
            return Ok(false);
        }

        let Some(identity) = load_resource_identity(&temporary_path).await? else {
            return Ok(false);
        };
        let expected_total_size = identity.total_size.or(item.progress().total_bytes());
        let url = match ed2k_source {
            Some(source) => source.url.clone(),
            None => parse_http_url_with_private_policy(
                item.source().url(),
                self.allow_loopback_benchmark_target(),
            )?,
        };
        let incomplete = expected_total_size.is_none_or(|total_size| partial_size < total_size);
        Ok(incomplete
            && (identity.validator.is_some()
                || (identity.url == url.as_str() && expected_total_size.is_some())))
    }

    async fn download_prepared(
        &self,
        id: DownloadId,
        already_downloading: bool,
        source_override: Option<&Url>,
        ed2k_source: Option<&Ed2kSourceOverride>,
        control: &mut ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let mut item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        if item.source().engine() != EngineKind::DirectHttp
            && !(ed2k_source.is_some() && item.source().engine() == EngineKind::Ed2k)
        {
            return Err(DownloadEngineError::EngineMismatch);
        }
        let url = match (source_override, ed2k_source) {
            (Some(url), _) => url.clone(),
            (None, Some(source)) => source.url.clone(),
            (None, None) => parse_http_url_with_private_policy(
                item.source().url(),
                self.allow_loopback_benchmark_target(),
            )?,
        };
        let destination = item.destination().to_path_buf();
        let temporary_path = temporary_path(&destination);
        if let Some(completed) = self
            .recover_finalization(&item, &url, &temporary_path, &destination, ed2k_source)
            .await?
        {
            return Ok(completed);
        }
        if fs::try_exists(&destination)
            .await
            .map_err(DownloadEngineError::Io)?
        {
            return Err(DownloadEngineError::DestinationExists);
        }

        let partial_size = inspect_partial_file(&temporary_path).await?;
        let partial_exists = partial_size.is_some();
        let existing_size = partial_size.unwrap_or(0);
        let stored_identity = load_resource_identity(&temporary_path).await?;
        let stored_total_size = stored_identity
            .as_ref()
            .and_then(|identity| identity.total_size)
            .or(item.progress().total_bytes());
        let resume_validator = stored_identity
            .as_ref()
            .and_then(|identity| identity.validator.clone());
        // Preserve any browser context headers that were stored before this run.
        let stored_headers: Vec<(String, String)> = stored_identity
            .as_ref()
            .map(|id| id.extra_headers.clone())
            .unwrap_or_default();
        let primary_url = ed2k_source.map_or_else(
            || {
                parse_http_url_with_private_policy(
                    item.source().url(),
                    self.allow_loopback_benchmark_target(),
                )
            },
            |source| Ok(source.url.clone()),
        )?;
        let extra_headers = context_headers_for_source(&stored_headers, &url, &primary_url);
        let can_resume_without_validator = stored_identity.as_ref().is_some_and(|identity| {
            identity.validator.is_none()
                && identity.url == url.as_str()
                && stored_total_size.is_some_and(|total_size| existing_size < total_size)
        });
        let range_start = (existing_size > 0
            && (resume_validator.is_some() || can_resume_without_validator))
            .then_some(existing_size);
        let mut expected_updated_at = item.updated_at();
        let initial_progress = DownloadProgress::new(existing_size, None, None, None)?;
        item.set_progress_at(initial_progress, next_timestamp(item.updated_at())?)?;
        let mut current_status = if already_downloading {
            DownloadStatus::Downloading
        } else {
            DownloadStatus::Preparing
        };
        self.persist_if_status(&item, current_status, expected_updated_at)
            .await?;
        expected_updated_at = item.updated_at();

        info!(download_id = %id, "starting HTTP download");
        let mut response = self
            .send_request(
                id,
                url.clone(),
                range_start,
                resume_validator.clone(),
                control,
                &extra_headers,
            )
            .await?;
        let initial_validator = response_validator(&response);
        let segmentation_enabled = ed2k_source.is_none()
            && (2..=64).contains(&self.config.segment_count)
            && self.config.minimum_segmented_file_size > 0;
        let supports_ranges = response
            .headers()
            .get(ACCEPT_RANGES)
            .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"bytes"));
        if !partial_exists
            && segmentation_enabled
            && supports_ranges
            && response.status() == StatusCode::OK
            && response.url() == &url
            && parse_content_length(&response)?
                .is_some_and(|size| size >= self.config.minimum_segmented_file_size)
        {
            let total_size = parse_content_length(&response)?
                .ok_or(DownloadEngineError::InvalidContentLength)?;
            let segment_count =
                segmented_layout(&temporary_path, self.config.segment_count, total_size).await?;
            let validator = initial_validator.clone().unwrap_or_default();
            let can_resume_segments = stored_identity.as_ref().is_some_and(|identity| {
                let same_layout = identity.total_size == Some(total_size)
                    && identity.segment_count == Some(segment_count);
                let validator_matches = initial_validator
                    .as_ref()
                    .filter(|validator| !validator.is_empty())
                    .is_some_and(|validator| {
                        identity.validator.as_deref() == Some(validator.as_str())
                    });
                let same_unvalidated_source = initial_validator.is_none()
                    && identity.validator.is_none()
                    && identity.url == url.as_str();
                same_layout && (validator_matches || same_unvalidated_source)
            });
            if !can_resume_segments {
                cleanup_segment_files(&temporary_path, segment_count, total_size).await?;
            }
            save_resource_identity(
                &temporary_path,
                &ResourceIdentity {
                    version: 1,
                    url: url.to_string(),
                    validator: initial_validator,
                    finalizing: false,
                    total_size: Some(total_size),
                    segment_count: Some(segment_count),
                    extra_headers: extra_headers.clone(),
                    multi_source_sha256: None,
                    multi_source_urls: Vec::new(),
                },
            )
            .await?;
            drop(response);
            match self
                .download_segmented(
                    SegmentedContext {
                        id,
                        item,
                        expected_updated_at,
                        status: current_status,
                        url: url.clone(),
                        total_size,
                        segment_count,
                        validator,
                        extra_headers: extra_headers.clone(),
                        sources: None,
                    },
                    control,
                )
                .await?
            {
                SegmentedOutcome::Completed(completed) => return Ok(*completed),
                SegmentedOutcome::Fallback => {
                    cleanup_segment_files(&temporary_path, segment_count, total_size).await?;
                    item = self
                        .repository
                        .get(id)
                        .await?
                        .ok_or(DownloadEngineError::NotFound(id))?;
                    current_status = item.status();
                    expected_updated_at = item.updated_at();
                    response = self
                        .send_request(id, url.clone(), None, None, control, &extra_headers)
                        .await?;
                }
            }
        }

        let mut append = false;
        let mut reset_before_download = false;
        let mut expected_response_bytes = None;
        let mut partial_content_range = None;
        if partial_exists && range_start.is_none() {
            reset_before_download = true;
        }

        if range_start.is_some() && response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
            let unsatisfied = parse_unsatisfied_range(&response)?;
            if existing_size < unsatisfied.total {
                return Err(DownloadEngineError::RangeNotSatisfiable);
            }

            // A matching length does not prove that a stale partial belongs to the
            // current representation, so restart instead of publishing it.
            drop(response);
            response = self
                .send_request(id, url.clone(), None, None, control, &extra_headers)
                .await?;
            reset_before_download = true;
        } else if range_start.is_some() && response.status() == StatusCode::OK {
            reset_before_download = true;
        } else if range_start.is_some() && response.status() == StatusCode::PARTIAL_CONTENT {
            let range = parse_content_range(&response)?;
            if Some(range.start) != range_start
                || range.end < range.start
                || range.total.is_some_and(|total| range.end >= total)
                || response
                    .headers()
                    .get(CONTENT_ENCODING)
                    .is_some_and(|encoding| !encoding.as_bytes().eq_ignore_ascii_case(b"identity"))
            {
                return Err(DownloadEngineError::RangeMismatch);
            }
            let range_bytes = range
                .end
                .checked_sub(range.start)
                .and_then(|bytes| bytes.checked_add(1))
                .ok_or(DownloadEngineError::ByteCountOverflow)?;
            expected_response_bytes = Some(range_bytes);
            if parse_content_length(&response)?
                .is_some_and(|length| Some(length) != expected_response_bytes)
            {
                return Err(DownloadEngineError::InvalidContentLength);
            }
            partial_content_range = Some(range);
            append = true;
        } else if response.status() == StatusCode::PARTIAL_CONTENT {
            return Err(DownloadEngineError::UnexpectedPartialResponse);
        }

        if append && !same_http_target(response.url(), &url) {
            return Err(DownloadEngineError::RangeMismatch);
        }

        if response.status() == StatusCode::PARTIAL_CONTENT && !append {
            return Err(DownloadEngineError::UnexpectedPartialResponse);
        }
        if !response.status().is_success() {
            return Err(DownloadEngineError::HttpStatus(response.status().as_u16()));
        }
        let current_validator = response_validator(&response);
        if append && current_validator.as_deref() != resume_validator.as_deref() {
            return Err(DownloadEngineError::RangeMismatch);
        }
        let total_bytes = if append {
            partial_content_range.and_then(|range| range.total)
        } else {
            parse_content_length(&response)?
        };
        if let Some(expected_size) = ed2k_source.map(|source| source.size)
            && total_bytes.is_some_and(|total_bytes| total_bytes != expected_size)
        {
            return Err(DownloadEngineError::IncompleteResponse {
                expected: expected_size,
                actual: total_bytes.unwrap_or_default(),
            });
        }
        if append && resume_validator.is_none() && stored_total_size != total_bytes {
            return Err(DownloadEngineError::RangeMismatch);
        }
        save_resource_identity(
            &temporary_path,
            &ResourceIdentity {
                version: 1,
                url: url.to_string(),
                validator: current_validator,
                finalizing: false,
                total_size: total_bytes,
                segment_count: None,
                extra_headers: extra_headers.clone(),
                multi_source_sha256: None,
                multi_source_urls: Vec::new(),
            },
        )
        .await?;

        if reset_before_download {
            reset_partial_file(&temporary_path, partial_exists).await?;
        }

        let file =
            open_partial_file(&temporary_path, existing_size, append, partial_exists).await?;
        let progress_offset = if append { existing_size } else { 0 };
        item.set_progress_at(
            DownloadProgress::new(progress_offset, total_bytes, None, None)?,
            next_timestamp(item.updated_at())?,
        )?;
        self.persist_if_status(&item, current_status, expected_updated_at)
            .await?;
        expected_updated_at = item.updated_at();

        self.receive_body(
            response,
            file,
            BodyContext {
                id,
                item,
                expected_updated_at,
                total_bytes,
                expected_response_bytes,
                expected_source_size: ed2k_source.map(|source| source.size),
                expected_source_md4: ed2k_source.map(|source| source.hash.clone()),
                temporary_path,
            },
            control,
        )
        .await
    }

    async fn recover_finalization(
        &self,
        item: &DownloadItem,
        url: &Url,
        temporary: &Path,
        destination: &Path,
        ed2k_source: Option<&Ed2kSourceOverride>,
    ) -> Result<Option<DownloadItem>, DownloadEngineError> {
        let Some(identity) = load_resource_identity(temporary).await? else {
            return Ok(None);
        };
        let Some(expected_size) = identity.total_size else {
            return Ok(None);
        };
        if !identity.finalizing || identity.url != url.as_str() {
            return Ok(None);
        }
        let temporary_metadata = match fs::symlink_metadata(temporary).await {
            Ok(metadata) if metadata.file_type().is_file() => metadata,
            Ok(_) => return Err(DownloadEngineError::InvalidPartialFile),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(DownloadEngineError::Io(error)),
        };
        if temporary_metadata.len() != expected_size {
            return Ok(None);
        }
        if let Some(source) = ed2k_source {
            if expected_size != source.size {
                return Ok(None);
            }
            verify_ed2k_hash(temporary, &source.hash).await?;
        }

        let expected_sidecar = load_expected_sha256(destination).await?;
        if let Some(expected_sha256) = identity.multi_source_sha256.as_deref() {
            if expected_sidecar
                .as_deref()
                .is_some_and(|sidecar| sidecar != expected_sha256)
            {
                return Ok(None);
            }
            verify_sha256(temporary, expected_sha256).await?;
        }
        let destination_exists = fs::try_exists(destination)
            .await
            .map_err(DownloadEngineError::Io)?;
        if destination_exists {
            if !files_equal(temporary, destination).await? {
                return Ok(None);
            }
        } else {
            if let Some(expected_sha256) = identity.multi_source_sha256.as_deref() {
                if expected_sidecar.as_deref() != Some(expected_sha256) {
                    return Ok(None);
                }
                if load_http_multi_source_set(destination)
                    .await?
                    .is_none_or(|sources| sources.urls != identity.multi_source_urls)
                {
                    return Ok(None);
                }
                publish_verified_atomically(temporary, destination, expected_sha256).await?;
            } else {
                publish_without_replacement(temporary, destination).await?;
            }
        }

        let mut recovered = item.clone();
        recovered.set_progress_at(
            DownloadProgress::new(expected_size, Some(expected_size), None, Some(0))?,
            next_timestamp(item.updated_at())?,
        )?;
        self.persist_if_status(&recovered, item.status(), item.updated_at())
            .await?;
        if item.status() == DownloadStatus::Preparing {
            self.state_machine
                .transition(item.id(), DownloadStatus::Downloading)
                .await?;
        } else if item.status() != DownloadStatus::Downloading {
            return Ok(None);
        }
        let completed = self
            .state_machine
            .transition(item.id(), DownloadStatus::Completed)
            .await?;
        remove_published_temporary(temporary).await;
        Ok(Some(completed))
    }

    pub(crate) async fn reconcile_startup_finalization(
        &self,
        item: &DownloadItem,
    ) -> Result<Option<DownloadItem>, DownloadEngineError> {
        if !matches!(
            item.status(),
            DownloadStatus::Preparing | DownloadStatus::Downloading
        ) {
            return Ok(None);
        }

        let temporary = temporary_path(item.destination());
        let Some(identity) = load_resource_identity(&temporary).await? else {
            return Ok(None);
        };
        if !identity.finalizing {
            return Ok(None);
        }
        let Ok(url) = parse_http_url_with_private_policy(
            item.source().url(),
            self.allow_loopback_benchmark_target(),
        ) else {
            return Ok(None);
        };
        if identity.url != url.as_str() {
            return Ok(None);
        }
        if identity.multi_source_sha256.is_some() {
            let Some(source_set) = load_http_multi_source_set(item.destination()).await? else {
                return Ok(None);
            };
            if source_set.urls != identity.multi_source_urls
                || source_set
                    .urls
                    .first()
                    .is_none_or(|url| url != item.source().url())
            {
                return Ok(None);
            }
        }

        self.recover_finalization(item, &url, &temporary, item.destination(), None)
            .await
    }

    async fn send_request(
        &self,
        id: DownloadId,
        url: Url,
        range_start: Option<u64>,
        if_range: Option<String>,
        control: &mut ManagedDownloadControl,
        extra_headers: &[(String, String)],
    ) -> Result<Response, DownloadEngineError> {
        let started_at = Instant::now();
        let mut failed_attempts = 0_u8;
        loop {
            self.wait_for_origin_cooldown(id, &url, control).await?;
            if *control.cancellation.borrow_and_update() {
                return Err(DownloadEngineError::Cancelled);
            }
            if *control.pause.borrow() {
                return Err(DownloadEngineError::Paused);
            }

            tokio::select! {
                changed = control.cancellation.changed() => {
                    if changed.is_err() || *control.cancellation.borrow_and_update() {
                        return Err(DownloadEngineError::Cancelled);
                    }
                }
                changed = control.pause.changed() => {
                    if changed.is_err() || *control.pause.borrow() {
                        return Err(DownloadEngineError::Paused);
                    }
                }
                response = async {
                    self.send_redirect_chain(
                        &url,
                        range_start,
                        None,
                        if_range.as_deref(),
                        Some(id),
                        extra_headers,
                    )
                    .await
                } => {
                    match response {
                        Ok(response)
                            if RetryPolicy::is_transient_status(response.status().as_u16()) =>
                        {
                            let retry_after = parse_retry_after(&response);
                            self.origin_cooldowns.record_response(&url, &response);
                            failed_attempts = failed_attempts.saturating_add(1);
                            if let Some(delay) = RetryPolicy::HTTP.delay(
                                failed_attempts,
                                retry_after,
                                started_at.elapsed(),
                            ) {
                                Self::record_retry_diagnostic(
                                    id,
                                    "retry_started",
                                    "HTTP_TRANSIENT_STATUS",
                                    DiagnosticLevel::Warn,
                                );
                                warn!(
                                    download_id = %id,
                                    engine = "direct_http",
                                    attempt = failed_attempts.saturating_add(1),
                                    max_attempts = RetryPolicy::HTTP.max_attempts,
                                    classification = "transient",
                                    reason = "http_status",
                                    http_status = response.status().as_u16(),
                                    delay_ms = delay.as_millis(),
                                    "retrying HTTP request"
                                );
                                drop(response);
                                wait_for_retry(delay, control).await?;
                            } else {
                                Self::record_retry_diagnostic(
                                    id,
                                    "retry_exhausted",
                                    "HTTP_TRANSIENT_STATUS",
                                    DiagnosticLevel::Error,
                                );
                                warn!(
                                    download_id = %id,
                                    engine = "direct_http",
                                    attempt = failed_attempts,
                                    max_attempts = RetryPolicy::HTTP.max_attempts,
                                    classification = "transient",
                                    reason = "http_status",
                                    http_status = response.status().as_u16(),
                                    "HTTP retry policy exhausted"
                                );
                                return Ok(response);
                            }
                        }

                        Ok(response) => return Ok(response),
                        Err(DownloadEngineError::Request(error)) => {
                            if !RetryPolicy::is_transient_request(&error) {
                                return Err(DownloadEngineError::Request(error));
                            }
                            failed_attempts = failed_attempts.saturating_add(1);
                            if let Some(delay) = RetryPolicy::HTTP.delay(
                                failed_attempts,
                                None,
                                started_at.elapsed(),
                            ) {
                                let classification = Self::classify_transient_request(&error);
                                Self::record_retry_diagnostic(
                                    id,
                                    "retry_started",
                                    "HTTP_TRANSIENT_REQUEST",
                                    DiagnosticLevel::Warn,
                                );
                                warn!(
                                    download_id = %id,
                                    engine = "direct_http",
                                    attempt = failed_attempts.saturating_add(1),
                                    max_attempts = RetryPolicy::HTTP.max_attempts,
                                    classification,
                                    reason = "request_error",
                                    delay_ms = delay.as_millis(),
                                    "retrying HTTP request"
                                );
                                wait_for_retry(delay, control).await?;
                            } else {
                                let classification = Self::classify_transient_request(&error);
                                Self::record_retry_diagnostic(
                                    id,
                                    "retry_exhausted",
                                    "HTTP_TRANSIENT_REQUEST",
                                    DiagnosticLevel::Error,
                                );
                                warn!(
                                    download_id = %id,
                                    engine = "direct_http",
                                    attempt = failed_attempts,
                                    max_attempts = RetryPolicy::HTTP.max_attempts,
                                    classification,
                                    reason = "request_error",
                                    "HTTP retry policy exhausted"
                                );
                                return Err(DownloadEngineError::Request(error));
                            }
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
    }

    async fn wait_for_origin_cooldown(
        &self,
        id: DownloadId,
        url: &Url,
        control: &mut ManagedDownloadControl,
    ) -> Result<(), DownloadEngineError> {
        while let Some(delay) = self.origin_cooldowns.remaining(url) {
            Self::record_retry_diagnostic(
                id,
                "origin_cooldown_wait",
                "HTTP_ORIGIN_RATE_LIMIT",
                DiagnosticLevel::Warn,
            );
            wait_for_retry(delay, control).await?;
        }
        Ok(())
    }

    fn classify_transient_request(error: &reqwest::Error) -> &'static str {
        if error.is_timeout() {
            "transient_timeout"
        } else if error.is_connect() {
            "transient_connection"
        } else if error.is_body() {
            "transient_body"
        } else {
            "transient_request"
        }
    }

    fn record_retry_diagnostic(
        id: DownloadId,
        event: &str,
        error_code: &str,
        level: DiagnosticLevel,
    ) {
        global_diagnostics().record(
            DiagnosticEvent::new(DiagnosticComponent::Downloader, event, level)
                .with_download_id(id.to_string())
                .with_error_code(error_code),
        );
    }

    async fn send_redirect_chain(
        &self,
        initial_url: &Url,
        range_start: Option<u64>,
        range_end: Option<u64>,
        if_range: Option<&str>,
        auth_id: Option<DownloadId>,
        extra_headers: &[(String, String)],
    ) -> Result<Response, DownloadEngineError> {
        let mut url = initial_url.clone();
        for redirect_count in 0..=10 {
            let allow_loopback_fixture =
                redirect_count == 0 && self.allow_loopback_benchmark_target();
            let client = self.client_for_url(&url, allow_loopback_fixture).await?;
            let mut request = client
                .get(url.clone())
                .header(reqwest::header::ACCEPT_ENCODING, "identity");
            if let Some(start) = range_start {
                let end = range_end.map_or_else(String::new, |end| end.to_string());
                request = request.header(RANGE, format!("bytes={start}-{end}"));
                request = request.header(reqwest::header::ACCEPT_ENCODING, "identity");
                if let Some(validator) = if_range {
                    request = request.header(IF_RANGE, validator);
                }
            }
            // Inject browser context headers.
            // Cookies are only forwarded when the current URL shares the same
            // origin (scheme + host + port) as the original download URL.
            let same_origin = url.origin() == initial_url.origin();
            for (name, value) in extra_headers {
                let lower = name.to_ascii_lowercase();
                if lower == "cookie" && !same_origin {
                    // Never leak session cookies to cross-origin redirects.
                    continue;
                }
                if let Ok(header_name) = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                    && let Ok(header_value) = reqwest::header::HeaderValue::from_str(value.as_str())
                {
                    // user-agent is already set on the client; override it on
                    // the individual request so per-download UA takes precedence.
                    request = request.header(header_name, header_value);
                }
            }
            let response = request.send().await.map_err(DownloadEngineError::Request)?;
            // 401 Unauthorized — retry with Basic or Digest auth when credentials are present.
            if response.status() == StatusCode::UNAUTHORIZED {
                let www_auth = response
                    .headers()
                    .get("www-authenticate")
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_www_authenticate);
                let credentials = match auth_id {
                    Some(id) if url.origin() == initial_url.origin() => {
                        self.credentials_for_retry(id)?
                    }
                    _ => None,
                };
                if let (Some(challenge), Some(credentials)) = (www_auth, credentials) {
                    let al2 = redirect_count == 0 && self.allow_loopback_benchmark_target();
                    let client2 = self.client_for_url(&url, al2).await?;

                    // NTLM requires a 3-step handshake: Type 1 -> 401 with Type 2 -> Type 3.
                    if matches!(challenge.kind, AuthKind::Ntlm) {
                        // Step 1: send Type 1 (Negotiate).
                        let mut neg_req = client2
                            .get(url.clone())
                            .header(reqwest::header::ACCEPT_ENCODING, "identity");
                        if let Some(start) = range_start {
                            let end = range_end.map_or_else(String::new, |e| e.to_string());
                            neg_req = neg_req.header(RANGE, format!("bytes={start}-{end}"));
                            if let Some(validator) = if_range {
                                neg_req = neg_req.header(IF_RANGE, validator);
                            }
                        }
                        let negotiate_hdr = ntlm_negotiate_header();
                        if let Ok(hv) = reqwest::header::HeaderValue::from_str(&negotiate_hdr) {
                            neg_req = neg_req.header(reqwest::header::AUTHORIZATION, hv);
                        }
                        let neg_resp =
                            neg_req.send().await.map_err(DownloadEngineError::Request)?;

                        // Step 2: extract Type 2 (Challenge) from the 401 response.
                        if neg_resp.status() == StatusCode::UNAUTHORIZED
                            && let Some(type2_token) = neg_resp
                                .headers()
                                .get("www-authenticate")
                                .and_then(|v| v.to_str().ok())
                                .and_then(parse_www_authenticate)
                                .and_then(|ch| ch.ntlm_token)
                            && let Some((server_challenge, _target_name)) =
                                parse_ntlm_challenge(&type2_token)
                        {
                            // Step 3: send Type 3 (Authenticate) with NTLMv2 response.
                            let domain = credentials.domain.as_deref().unwrap_or("");
                            // A fixed client challenge is acceptable here; IIS/NTLMv2
                            // only requires it to be 8 non-zero bytes.
                            let client_challenge = [0x38, 0xd7, 0x5a, 0x2b, 0xf9, 0x1e, 0xc4, 0x11];
                            let auth_val = ntlm_authenticate_header(
                                &credentials.username,
                                &credentials.password,
                                domain,
                                server_challenge,
                                client_challenge,
                            );
                            let client3 = self.client_for_url(&url, al2).await?;
                            let mut auth_req = client3
                                .get(url.clone())
                                .header(reqwest::header::ACCEPT_ENCODING, "identity");
                            if let Some(start) = range_start {
                                let end = range_end.map_or_else(String::new, |e| e.to_string());
                                auth_req = auth_req.header(RANGE, format!("bytes={start}-{end}"));
                                if let Some(validator) = if_range {
                                    auth_req = auth_req.header(IF_RANGE, validator);
                                }
                            }
                            if let Ok(hv) = reqwest::header::HeaderValue::from_str(&auth_val) {
                                auth_req = auth_req.header(reqwest::header::AUTHORIZATION, hv);
                            }
                            let auth_resp = auth_req
                                .send()
                                .await
                                .map_err(DownloadEngineError::Request)?;
                            return Ok(auth_resp);
                        }
                        // Type 2 not received or parse failed; return whatever we got.
                        return Ok(neg_resp);
                    }

                    // Basic / Digest single-step auth.
                    let mut ar = client2.get(url.clone());
                    if let Some(start) = range_start {
                        let end = range_end.map_or_else(String::new, |e| e.to_string());
                        ar = ar.header(RANGE, format!("bytes={start}-{end}"));
                        ar = ar.header(reqwest::header::ACCEPT_ENCODING, "identity");
                        if let Some(validator) = if_range {
                            ar = ar.header(IF_RANGE, validator);
                        }
                    }
                    let uri = url.path().to_owned();
                    let auth_val = match challenge.kind {
                        AuthKind::Basic => {
                            basic_header(&credentials.username, &credentials.password)
                        }
                        AuthKind::Digest => digest_header(
                            &credentials.username,
                            &credentials.password,
                            "GET",
                            &uri,
                            &challenge,
                        ),
                        AuthKind::Ntlm => unreachable!("handled above"),
                    };
                    if let Ok(hv) = reqwest::header::HeaderValue::from_str(&auth_val) {
                        ar = ar.header(reqwest::header::AUTHORIZATION, hv);
                    }
                    let auth_resp = ar.send().await.map_err(DownloadEngineError::Request)?;
                    return Ok(auth_resp);
                }
            }
            if !response.status().is_redirection() {
                return Ok(response);
            }
            let Some(location) = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
            else {
                return Ok(response);
            };
            if redirect_count == 10 {
                return Err(DownloadEngineError::InvalidUrl);
            }
            let next_url = response
                .url()
                .join(location)
                .map_err(|_| DownloadEngineError::InvalidUrl)?;
            if !redirect_target_is_safe(&url, &next_url) {
                return Err(DownloadEngineError::InvalidUrl);
            }
            url = next_url;
        }
        Err(DownloadEngineError::InvalidUrl)
    }

    async fn client_for_url(
        &self,
        url: &Url,
        allow_loopback_fixture: bool,
    ) -> Result<Client, DownloadEngineError> {
        let host = url.host_str().ok_or(DownloadEngineError::InvalidUrl)?;
        let port = url
            .port_or_known_default()
            .ok_or(DownloadEngineError::InvalidUrl)?;
        let addresses = if let Ok(ip) = host.parse::<IpAddr>() {
            vec![SocketAddr::new(ip, port)]
        } else {
            tokio::net::lookup_host((host, port))
                .await
                .map_err(|_| DownloadEngineError::InvalidUrl)?
                .collect::<Vec<_>>()
        };
        if addresses.is_empty()
            || addresses
                .iter()
                .any(|address| is_blocked_target(address.ip(), allow_loopback_fixture))
        {
            return Err(DownloadEngineError::InvalidUrl);
        }

        let mut builder = Client::builder()
            .user_agent(&self.config.user_agent)
            .connect_timeout(self.config.connect_timeout)
            .read_timeout(self.config.read_timeout)
            .redirect(reqwest::redirect::Policy::none());
        if let Some(proxy_url) = &self.config.proxy_url {
            let proxy = reqwest::Proxy::all(proxy_url.as_str())
                .map_err(DownloadEngineError::ClientConfiguration)?;
            builder = builder.proxy(proxy);
        } else {
            builder = builder.no_proxy();
        }
        builder
            .resolve_to_addrs(host, &addresses)
            .build()
            .map_err(DownloadEngineError::ClientConfiguration)
    }

    #[cfg(any(test, feature = "phase30-queue-fault-injection"))]
    fn allow_loopback_benchmark_target(&self) -> bool {
        true
    }

    #[cfg(not(any(test, feature = "phase30-queue-fault-injection")))]
    fn allow_loopback_benchmark_target(&self) -> bool {
        cfg!(feature = "phase28-benchmark-local-http")
    }

    async fn download_segmented(
        &self,
        context: SegmentedContext,
        control: &mut ManagedDownloadControl,
    ) -> Result<SegmentedOutcome, DownloadEngineError> {
        let SegmentedContext {
            id,
            mut item,
            mut expected_updated_at,
            mut status,
            url,
            total_size,
            segment_count,
            validator,
            extra_headers,
            sources,
        } = context;
        let temporary_path = temporary_path(item.destination());
        let segment_sources = match sources {
            Some(sources) => sources,
            None => vec![HttpSegmentSource {
                url: url.clone(),
                client: self
                    .client_for_url(&url, self.allow_loopback_benchmark_target())
                    .await?,
            }],
        };
        let cross_source = segment_sources.len() > 1;
        let mut segments = segments::plan_segments(total_size, segment_count, |index| {
            segment_file_path(&temporary_path, segment_count, total_size, index)
        })
        .map_err(|_| DownloadEngineError::InvalidConfiguration)?
        .ok_or(DownloadEngineError::InvalidConfiguration)?;

        let mut already_downloaded = 0_u64;
        for segment in &mut segments {
            if !segments::prepare_segment(segment).await? {
                return Ok(SegmentedOutcome::Fallback);
            }
            already_downloaded = already_downloaded
                .checked_add(segment.current)
                .ok_or(DownloadEngineError::ByteCountOverflow)?;
        }
        if already_downloaded > total_size {
            return Ok(SegmentedOutcome::Fallback);
        }

        if status == DownloadStatus::Preparing {
            item = self
                .state_machine
                .transition(id, DownloadStatus::Downloading)
                .await?;
            status = DownloadStatus::Downloading;
            expected_updated_at = item.updated_at();
        }
        item.set_progress_at(
            DownloadProgress::new(already_downloaded, Some(total_size), None, None)?,
            next_timestamp(item.updated_at())?,
        )?;
        self.persist_if_status(&item, status, expected_updated_at)
            .await?;
        expected_updated_at = item.updated_at();

        let downloaded = Arc::new(AtomicU64::new(already_downloaded));
        let (stop_sender, stop_receiver) = watch::channel(false);
        let mut tasks: JoinSet<(
            usize,
            usize,
            Segment,
            Result<SegmentResult, DownloadEngineError>,
        )> = JoinSet::new();
        let mut pending = segments
            .iter()
            .filter(|segment| segment.state != SegmentState::Complete)
            .map(|segment| segment.index)
            .collect::<VecDeque<_>>();
        let mut source_assignments = (0..segments.len())
            .map(|index| index % segment_sources.len())
            .collect::<Vec<_>>();
        let mut failed_sources = vec![HashSet::new(); segments.len()];
        let mut controller = AdaptiveController::new(self.config.adaptive.clone());
        let mut connection_limit = *control.connection_limit.borrow_and_update();
        let initial_target = controller
            .desired_concurrency(pending.len())
            .min(connection_limit);
        spawn_segment_workers(
            &mut tasks,
            &mut pending,
            &segments,
            &segment_sources,
            &source_assignments,
            &url,
            initial_target,
            total_size,
            &validator,
            &control.cancellation,
            &stop_receiver,
            &control.bandwidth,
            &downloaded,
            &self.origin_cooldowns,
            &extra_headers,
        );
        let remaining_segments = segments
            .iter()
            .filter(|segment| segment.state != SegmentState::Complete)
            .count();
        report_resource_demand(
            control,
            id,
            controller.desired_concurrency(remaining_segments),
            tasks.len(),
        )
        .await?;
        let mut stop_reason = None;
        let mut failures_since_sample = 0_u8;
        let mut wait_for_error_sample = false;
        let mut completed_since_sample = 0_usize;

        let poll_interval = self
            .config
            .progress_time_interval
            .min(Duration::from_millis(50));
        let mut progress_timer = interval(poll_interval);
        let _ = progress_timer.tick().await;
        let mut adaptive_timer = tokio::time::interval_at(
            tokio::time::Instant::now() + self.config.adaptive.measurement_window,
            self.config.adaptive.measurement_window,
        );
        let mut last_sampled_bytes = already_downloaded;
        let mut last_sampled_at = Instant::now();
        let mut last_persisted_bytes = already_downloaded;
        let mut last_persisted_at = Instant::now();

        while !tasks.is_empty() || (stop_reason.is_none() && !pending.is_empty()) {
            tokio::select! {
                changed = control.cancellation.changed(), if stop_reason.is_none() => {
                    if changed.is_err() || *control.cancellation.borrow_and_update() {
                        stop_reason = Some(SegmentedStop::Cancelled);
                        let _ = stop_sender.send(true);
                    }
                }
                changed = control.pause.changed(), if stop_reason.is_none() => {
                    if changed.is_err() || *control.pause.borrow() {
                        stop_reason = Some(SegmentedStop::Paused);
                        let _ = stop_sender.send(true);
                    }
                }
                changed = control.connection_limit.changed(), if stop_reason.is_none() => {
                    if changed.is_err() {
                        stop_reason = Some(SegmentedStop::Failure(
                            DownloadEngineError::SegmentWorkerFailed
                        ));
                        let _ = stop_sender.send(true);
                    } else {
                        connection_limit = *control.connection_limit.borrow_and_update();
                        let remaining_segments = segments
                            .iter()
                            .filter(|segment| segment.state != SegmentState::Complete)
                            .count();
                        spawn_segment_workers(
                            &mut tasks,
                            &mut pending,
                            &segments,
                            &segment_sources,
                            &source_assignments,
                            &url,
                            controller
                                .desired_concurrency(remaining_segments)
                                .min(connection_limit),
                            total_size,
                            &validator,
                            &control.cancellation,
                            &stop_receiver,
                            &control.bandwidth,
                            &downloaded,
                            &self.origin_cooldowns,
                            &extra_headers,
                        );
                    }
                }
                _ = progress_timer.tick(), if stop_reason.is_none() => {
                    let current_bytes = downloaded.load(Ordering::Acquire);
                    if (current_bytes.saturating_sub(last_persisted_bytes)
                        >= self.config.progress_bytes_interval
                        || last_persisted_at.elapsed() >= self.config.progress_time_interval)
                        && let Err(error) = self.persist_segment_progress(
                            &mut item,
                            &mut expected_updated_at,
                            status,
                            total_size,
                            &downloaded,
                            &mut last_persisted_bytes,
                            &mut last_persisted_at,
                        ).await {
                            stop_reason = Some(SegmentedStop::Failure(error));
                            let _ = stop_sender.send(true);
                        }
                }
                _ = adaptive_timer.tick(), if stop_reason.is_none() => {
                    let now = Instant::now();
                    let current_bytes = downloaded.load(Ordering::Acquire);
                    let remaining_segments = segments
                        .iter()
                        .filter(|segment| segment.state != SegmentState::Complete)
                        .count();
                    let (decision, decrease_reason) = controller.observe(AdaptiveSample {
                        bytes: current_bytes.saturating_sub(last_sampled_bytes),
                        elapsed: now.duration_since(last_sampled_at),
                        active_concurrency: tasks.len(),
                        remaining_segments,
                        completed_segments: completed_since_sample,
                        request_failures: failures_since_sample,
                        cancelled: *control.cancellation.borrow() || *control.pause.borrow(),
                    });
                    last_sampled_bytes = current_bytes;
                    last_sampled_at = now;
                    failures_since_sample = 0;
                    completed_since_sample = 0;
                    wait_for_error_sample = false;
                    match decision {
                        AdaptiveDecision::Increase { from, to } => {
                            info!(download_id = %id, from, to, "increasing HTTP segment concurrency");
                        }
                        AdaptiveDecision::Decrease { from, to } => {
                            warn!(
                                download_id = %id,
                                from,
                                to,
                                reason = ?decrease_reason,
                                "decreasing HTTP segment concurrency"
                            );
                        }
                        AdaptiveDecision::Maintain => {}
                    }
                    let target = controller
                        .desired_concurrency(remaining_segments)
                        .min(connection_limit);
                    spawn_segment_workers(
                        &mut tasks,
                        &mut pending,
                        &segments,
                        &segment_sources,
                        &source_assignments,
                        &url,
                        target,
                        total_size,
                        &validator,
                        &control.cancellation,
                        &stop_receiver,
                        &control.bandwidth,
                        &downloaded,
                        &self.origin_cooldowns,
                        &extra_headers,
                    );
                    report_resource_demand(
                        control,
                        id,
                        controller.desired_concurrency(remaining_segments),
                        tasks.len(),
                    )
                    .await?;
                }
                joined = tasks.join_next(), if !tasks.is_empty() => {
                    match joined {
                        Some(Ok((index, _, segment, Ok(SegmentResult::Complete)))) => {
                            segments[index] = segment;
                            completed_since_sample = completed_since_sample.saturating_add(1);
                        }
                        Some(Ok((index, source_index, segment, Ok(SegmentResult::Fallback)))) if stop_reason.is_none() => {
                            segments[index] = segment;
                            if cross_source {
                                if let Some(next_source) = next_segment_source(
                                    source_index,
                                    &mut failed_sources[index],
                                    segment_sources.len(),
                                ) {
                                    let discarded = segments[index].current;
                                    downloaded.fetch_sub(discarded, Ordering::AcqRel);
                                    if let Err(error) = segments::reset_segment(&mut segments[index]).await {
                                        stop_reason = Some(SegmentedStop::Failure(error));
                                        let _ = stop_sender.send(true);
                                    } else {
                                        source_assignments[index] = next_source;
                                        pending.push_front(index);
                                    }
                                } else {
                                    stop_reason = Some(SegmentedStop::Fallback);
                                    let _ = stop_sender.send(true);
                                }
                            } else {
                                stop_reason = Some(SegmentedStop::Fallback);
                                let _ = stop_sender.send(true);
                            }
                        }
                        Some(Ok((index, _, segment, Ok(SegmentResult::Cancelled)))) => {
                            segments[index] = segment;
                        }
                        Some(Ok((index, source_index, segment, Err(error)))) if stop_reason.is_none() => {
                            segments[index] = segment;
                            failures_since_sample = failures_since_sample.saturating_add(1);
                            wait_for_error_sample = true;
                            if cross_source && is_segment_source_failure(&error) {
                                if let Some(next_source) = next_segment_source(
                                    source_index,
                                    &mut failed_sources[index],
                                    segment_sources.len(),
                                ) {
                                    let discarded = segments[index].current;
                                    downloaded.fetch_sub(discarded, Ordering::AcqRel);
                                    match segments::reset_segment(&mut segments[index]).await {
                                        Ok(()) => {
                                            source_assignments[index] = next_source;
                                            pending.push_front(index);
                                            wait_for_error_sample = false;
                                        }
                                        Err(reset_error) => {
                                            stop_reason = Some(SegmentedStop::Failure(reset_error));
                                            let _ = stop_sender.send(true);
                                        }
                                    }
                                } else {
                                    stop_reason = Some(SegmentedStop::Fallback);
                                    let _ = stop_sender.send(true);
                                }
                            } else if segments[index].attempts < MAX_SEGMENT_ATTEMPTS
                                && matches!(error, DownloadEngineError::SegmentFailed { .. })
                            {
                                match segments::prepare_segment(&mut segments[index]).await {
                                    Ok(true) if segments[index].state != SegmentState::Complete => {
                                        pending.push_front(index);
                                    }
                                    Ok(true) => {
                                        stop_reason = Some(SegmentedStop::Failure(error));
                                        let _ = stop_sender.send(true);
                                    }
                                    Ok(false) => {
                                        stop_reason = Some(SegmentedStop::Failure(
                                            DownloadEngineError::SegmentFailed {
                                                index,
                                                start: segments[index].start,
                                                end: segments[index].end,
                                            },
                                        ));
                                        let _ = stop_sender.send(true);
                                    }
                                    Err(reconcile_error) => {
                                        stop_reason =
                                            Some(SegmentedStop::Failure(reconcile_error));
                                        let _ = stop_sender.send(true);
                                    }
                                }
                            } else {
                                stop_reason = Some(SegmentedStop::Failure(error));
                                let _ = stop_sender.send(true);
                            }
                        }
                        Some(Err(_)) if stop_reason.is_none() => {
                            stop_reason = Some(SegmentedStop::Failure(
                                DownloadEngineError::SegmentWorkerFailed
                            ));
                            let _ = stop_sender.send(true);
                        }
                        Some(_) => {}
                        None => {}
                    }

                    if stop_reason.is_none() && !wait_for_error_sample {
                        let remaining_segments = segments
                            .iter()
                            .filter(|segment| segment.state != SegmentState::Complete)
                            .count();
                        let target = controller
                            .desired_concurrency(remaining_segments)
                            .min(connection_limit);
                        spawn_segment_workers(
                            &mut tasks,
                            &mut pending,
                            &segments,
                            &segment_sources,
                            &source_assignments,
                            &url,
                            target,
                            total_size,
                            &validator,
                            &control.cancellation,
                            &stop_receiver,
                            &control.bandwidth,
                            &downloaded,
                            &self.origin_cooldowns,
                            &extra_headers,
                        );
                        report_resource_demand(
                            control,
                            id,
                            controller.desired_concurrency(remaining_segments),
                            tasks.len(),
                        )
                        .await?;
                    }
                }
            }
        }

        let actual_segment_bytes =
            segment_files_size(&temporary_path, segment_count, total_size).await?;
        downloaded.store(actual_segment_bytes, Ordering::Release);
        if let Some(reason) = stop_reason {
            self.persist_segment_progress(
                &mut item,
                &mut expected_updated_at,
                status,
                total_size,
                &downloaded,
                &mut last_persisted_bytes,
                &mut last_persisted_at,
            )
            .await?;
            return match reason {
                SegmentedStop::Fallback => Ok(SegmentedOutcome::Fallback),
                SegmentedStop::Cancelled => Err(DownloadEngineError::Cancelled),
                SegmentedStop::Paused => Err(DownloadEngineError::Paused),
                SegmentedStop::Failure(error) => Err(error),
            };
        }

        self.persist_segment_progress(
            &mut item,
            &mut expected_updated_at,
            status,
            total_size,
            &downloaded,
            &mut last_persisted_bytes,
            &mut last_persisted_at,
        )
        .await?;
        if downloaded.load(Ordering::Acquire) != total_size {
            return Err(DownloadEngineError::IncompleteResponse {
                expected: total_size,
                actual: downloaded.load(Ordering::Acquire),
            });
        }

        assemble_segments(
            &segments::plan_segments(total_size, segment_count, |index| {
                segment_file_path(&temporary_path, segment_count, total_size, index)
            })
            .map_err(|_| DownloadEngineError::InvalidConfiguration)?
            .ok_or(DownloadEngineError::InvalidConfiguration)?,
            &temporary_path,
            total_size,
            &mut control.cancellation,
            &mut control.pause,
        )
        .await?;
        mark_resource_finalizing(&temporary_path, total_size).await?;
        if cross_source {
            let identity = load_resource_identity(&temporary_path)
                .await?
                .ok_or_else(|| {
                    DownloadEngineError::InvalidPartialMetadata(
                        "cross-source resume identity is missing before publication".to_owned(),
                    )
                })?;
            let expected_sha256 = identity
                .multi_source_sha256
                .as_deref()
                .ok_or(DownloadEngineError::InvalidConfiguration)?;
            if load_expected_sha256(item.destination()).await?.as_deref() != Some(expected_sha256)
                || load_http_multi_source_set(item.destination())
                    .await?
                    .is_none_or(|sources| sources.urls != identity.multi_source_urls)
            {
                return Err(DownloadEngineError::InvalidPartialMetadata(
                    "cross-source checksum or source set changed during transfer".to_owned(),
                ));
            }
            if let Err(error) =
                publish_verified_atomically(&temporary_path, item.destination(), expected_sha256)
                    .await
            {
                if matches!(error, DownloadEngineError::Sha256Mismatch { .. }) {
                    cleanup_segment_files(&temporary_path, segment_count, total_size).await?;
                    remove_partial_file(&temporary_path).await?;
                }
                return Err(error);
            }
        } else {
            publish_without_replacement(&temporary_path, item.destination()).await?;
        }
        cleanup_segment_files(&temporary_path, segment_count, total_size).await?;

        let completed = self
            .state_machine
            .transition(id, DownloadStatus::Completed)
            .await?;
        remove_published_temporary(&temporary_path).await;
        info!(download_id = %id, bytes = total_size, "segmented download completed");
        Ok(SegmentedOutcome::Completed(Box::new(completed)))
    }

    #[allow(clippy::too_many_arguments)]
    async fn persist_segment_progress(
        &self,
        item: &mut DownloadItem,
        expected_updated_at: &mut Timestamp,
        status: DownloadStatus,
        total_size: u64,
        downloaded: &AtomicU64,
        last_sampled_bytes: &mut u64,
        last_sampled_at: &mut Instant,
    ) -> Result<(), DownloadEngineError> {
        let downloaded_bytes = downloaded.load(Ordering::Acquire);
        let now = Instant::now();
        let speed = measure_speed(
            downloaded_bytes.saturating_sub(*last_sampled_bytes),
            now.duration_since(*last_sampled_at),
        );
        item.set_progress_at(
            DownloadProgress::new(
                downloaded_bytes,
                Some(total_size),
                speed,
                estimate_remaining(total_size, downloaded_bytes, speed),
            )?,
            next_timestamp(item.updated_at())?,
        )?;
        self.persist_if_status(item, status, *expected_updated_at)
            .await?;
        *expected_updated_at = item.updated_at();
        *last_sampled_bytes = downloaded_bytes;
        *last_sampled_at = now;
        Ok(())
    }

    async fn receive_body(
        &self,
        mut response: Response,
        mut file: File,
        context: BodyContext,
        control: &mut ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        let BodyContext {
            id,
            mut item,
            expected_updated_at: mut persisted_updated_at,
            total_bytes,
            expected_response_bytes,
            expected_source_size,
            expected_source_md4,
            temporary_path,
        } = context;
        let mut downloading_started = item.status() == DownloadStatus::Downloading;
        let result = async {
            if item.status() == DownloadStatus::Preparing {
                item = self
                    .state_machine
                    .transition(id, DownloadStatus::Downloading)
                    .await?;
                downloading_started = true;
                persisted_updated_at = item.updated_at();
            }
            let progress_offset = item.progress().downloaded_bytes();
            item.set_progress_at(
                DownloadProgress::new(progress_offset, total_bytes, None, None)?,
                next_timestamp(item.updated_at())?,
            )?;
            self.persist_if_status(&item, DownloadStatus::Downloading, persisted_updated_at)
                .await?;
            persisted_updated_at = item.updated_at();

            let mut downloaded_bytes = progress_offset;
            let mut response_bytes = 0_u64;
            let mut last_persisted_bytes = downloaded_bytes;
            let mut last_persisted_at = Instant::now();
            let mut smoothed_speed: Option<u64> = None;

            loop {
                let next_chunk = loop {
                    if *control.cancellation.borrow_and_update() {
                        self.persist_if_status(
                            &item,
                            DownloadStatus::Downloading,
                            persisted_updated_at,
                        )
                        .await?;
                        persisted_updated_at = item.updated_at();
                        return Err(DownloadEngineError::Cancelled);
                    }

                    tokio::select! {
                        changed = control.cancellation.changed() => {
                            if changed.is_err() || *control.cancellation.borrow_and_update() {
                                self.persist_if_status(
                                    &item,
                                    DownloadStatus::Downloading,
                                    persisted_updated_at,
                                )
                                    .await?;
                                persisted_updated_at = item.updated_at();
                                return Err(DownloadEngineError::Cancelled);
                            }
                        }
                        changed = control.pause.changed() => {
                            if changed.is_err() || *control.pause.borrow() {
                                self.persist_if_status(
                                    &item,
                                    DownloadStatus::Downloading,
                                    persisted_updated_at,
                                ).await?;
                                persisted_updated_at = item.updated_at();
                                return Err(DownloadEngineError::Paused);
                            }
                        }
                        chunk = response.chunk() => {
                            break chunk.map_err(DownloadEngineError::Request)?;
                        }
                    }
                };

                let Some(chunk) = next_chunk else {
                    break;
                };
                let chunk_size = u64::try_from(chunk.len())
                    .map_err(|_| DownloadEngineError::ByteCountOverflow)?;
                let next_downloaded = downloaded_bytes
                    .checked_add(chunk_size)
                    .ok_or(DownloadEngineError::ByteCountOverflow)?;
                let next_response_bytes = response_bytes
                    .checked_add(chunk_size)
                    .ok_or(DownloadEngineError::ByteCountOverflow)?;
                if let Some(expected) = total_bytes.filter(|total| next_downloaded > *total) {
                    return Err(DownloadEngineError::ContentLengthExceeded { expected });
                }

                control
                    .bandwidth
                    .acquire(
                        chunk_size,
                        control.cancellation.clone(),
                        control.pause.clone(),
                    )
                    .await?;
                #[cfg(any(test, feature = "phase30-queue-fault-injection"))]
                if let Some(kind) = take_injected_write_failure(id) {
                    return Err(DownloadEngineError::Io(std::io::Error::new(
                        kind,
                        "injected test write failure",
                    )));
                }
                file.write_all(&chunk)
                    .await
                    .map_err(DownloadEngineError::Io)?;
                downloaded_bytes = next_downloaded;
                response_bytes = next_response_bytes;
                let now = Instant::now();
                // Compute instantaneous speed and smooth it with EMA (alpha=0.3)
                // to prevent the displayed speed from jumping erratically.
                let raw_speed = measure_speed(
                    downloaded_bytes.saturating_sub(last_persisted_bytes),
                    now.duration_since(last_persisted_at),
                );
                if let Some(raw) = raw_speed {
                    smoothed_speed = Some(smooth_speed(smoothed_speed, raw));
                }
                let speed = smoothed_speed;
                item.set_progress_at(
                    DownloadProgress::new(
                        downloaded_bytes,
                        total_bytes,
                        speed,
                        total_bytes
                            .and_then(|total| estimate_remaining(total, downloaded_bytes, speed)),
                    )?,
                    next_timestamp(item.updated_at())?,
                )?;

                if downloaded_bytes.saturating_sub(last_persisted_bytes)
                    >= self.config.progress_bytes_interval
                    || now.duration_since(last_persisted_at) >= self.config.progress_time_interval
                {
                    self.persist_if_status(
                        &item,
                        DownloadStatus::Downloading,
                        persisted_updated_at,
                    )
                    .await?;
                    persisted_updated_at = item.updated_at();
                    last_persisted_bytes = downloaded_bytes;
                    last_persisted_at = now;
                }
            }

            if let Some(expected) = total_bytes
                && downloaded_bytes != expected
            {
                return Err(DownloadEngineError::IncompleteResponse {
                    expected,
                    actual: downloaded_bytes,
                });
            }
            if let Some(expected) = expected_response_bytes
                && response_bytes != expected
            {
                return Err(DownloadEngineError::IncompleteResponse {
                    expected,
                    actual: response_bytes,
                });
            }

            if *control.cancellation.borrow_and_update() {
                self.persist_if_status(&item, DownloadStatus::Downloading, persisted_updated_at)
                    .await?;
                persisted_updated_at = item.updated_at();
                return Err(DownloadEngineError::Cancelled);
            }
            if *control.pause.borrow() {
                self.persist_if_status(&item, DownloadStatus::Downloading, persisted_updated_at)
                    .await?;
                persisted_updated_at = item.updated_at();
                return Err(DownloadEngineError::Paused);
            }
            file.flush().await.map_err(DownloadEngineError::Io)?;
            file.sync_all().await.map_err(DownloadEngineError::Io)?;
            let actual_size = fs::metadata(&temporary_path)
                .await
                .map_err(DownloadEngineError::Io)?
                .len();
            if actual_size != downloaded_bytes {
                return Err(DownloadEngineError::IncompleteResponse {
                    expected: downloaded_bytes,
                    actual: actual_size,
                });
            }
            if let Some(expected_size) = expected_source_size
                && actual_size != expected_size
            {
                return Err(DownloadEngineError::IncompleteResponse {
                    expected: expected_size,
                    actual: actual_size,
                });
            }
            if let Some(expected_hash) = expected_source_md4.as_deref() {
                verify_ed2k_hash(&temporary_path, expected_hash).await?;
            }
            self.persist_if_status(&item, DownloadStatus::Downloading, persisted_updated_at)
                .await?;
            persisted_updated_at = item.updated_at();
            Ok(())
        }
        .await;

        drop(file);
        match result {
            Ok(()) => {
                if *control.cancellation.borrow_and_update() {
                    return Err(DownloadEngineError::Cancelled);
                }
                mark_resource_finalizing(&temporary_path, item.progress().downloaded_bytes())
                    .await?;
                publish_without_replacement(&temporary_path, item.destination()).await?;

                let completed = self
                    .state_machine
                    .transition(id, DownloadStatus::Completed)
                    .await?;
                remove_published_temporary(&temporary_path).await;
                info!(download_id = %id, bytes = item.progress().downloaded_bytes(), "download completed");
                Ok(completed)
            }
            Err(error) => {
                let operation = if downloading_started {
                    self.persist_if_status(&item, DownloadStatus::Downloading, persisted_updated_at)
                        .await
                        .err()
                        .unwrap_or(error)
                } else {
                    error
                };
                Err(operation)
            }
        }
    }

    async fn persist_if_status(
        &self,
        item: &DownloadItem,
        expected_status: DownloadStatus,
        expected_updated_at: Timestamp,
    ) -> Result<(), DownloadEngineError> {
        if self
            .repository
            .update_if_status_and_timestamp_current(item, expected_status, expected_updated_at)
            .await?
        {
            return Ok(());
        }

        Err(DownloadEngineError::StateMachine(
            self.current_state_error(item.id(), expected_status).await?,
        ))
    }

    async fn current_state_error(
        &self,
        id: DownloadId,
        expected: DownloadStatus,
    ) -> Result<StateMachineError, DownloadEngineError> {
        match self.repository.get(id).await? {
            None => Ok(StateMachineError::NotFound(id)),
            Some(item) => Ok(StateMachineError::ConcurrentTransition {
                from: expected,
                to: item.status(),
                actual: item.status(),
            }),
        }
    }

    async fn transition_to_cancelled(&self, id: DownloadId) -> Result<(), DownloadEngineError> {
        match self
            .state_machine
            .transition(id, DownloadStatus::Cancelled)
            .await
        {
            Ok(_) => Ok(()),
            Err(StateMachineError::InvalidTransition {
                from: DownloadStatus::Cancelled,
                to: DownloadStatus::Cancelled,
            }) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn transition_to_paused(&self, id: DownloadId) -> Result<(), DownloadEngineError> {
        let current = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        if current.status() == DownloadStatus::Paused {
            return Ok(());
        }
        self.state_machine
            .transition(id, DownloadStatus::Paused)
            .await?;
        Ok(())
    }

    async fn persist_failure(
        &self,
        id: DownloadId,
        operation: &DownloadEngineError,
    ) -> Result<(), StateMachineError> {
        let current = self
            .repository
            .get(id)
            .await
            .map_err(StateMachineError::Storage)?
            .ok_or(StateMachineError::NotFound(id))?;
        if !matches!(
            current.status(),
            DownloadStatus::Preparing | DownloadStatus::Downloading
        ) {
            return Ok(());
        }

        let domain_error = operation
            .persisted_error()
            .map_err(StateMachineError::DomainError)?;
        self.state_machine
            .transition_with_error(id, DownloadStatus::Failed, domain_error)
            .await
            .map(|_| ())
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_segment_workers(
    tasks: &mut JoinSet<(
        usize,
        usize,
        Segment,
        Result<SegmentResult, DownloadEngineError>,
    )>,
    pending: &mut VecDeque<usize>,
    segments: &[Segment],
    sources: &[HttpSegmentSource],
    source_assignments: &[usize],
    primary_url: &Url,
    target_concurrency: usize,
    total_size: u64,
    validator: &str,
    cancellation: &watch::Receiver<bool>,
    stop: &watch::Receiver<bool>,
    bandwidth: &BandwidthControl,
    downloaded: &Arc<AtomicU64>,
    origin_cooldowns: &Arc<HttpOriginCooldowns>,
    extra_headers: &[(String, String)],
) {
    while tasks.len() < target_concurrency {
        let Some(index) = pending.pop_front() else {
            break;
        };
        let mut segment = segments[index].clone();
        let source_index = source_assignments[index];
        let source = sources[source_index].clone();
        let validator = validator.to_owned();
        let mut cancellation = cancellation.clone();
        let mut stop = stop.clone();
        let bandwidth = bandwidth.clone();
        let downloaded = Arc::clone(downloaded);
        let origin_cooldowns = Arc::clone(origin_cooldowns);
        let segment_headers = context_headers_for_source(extra_headers, &source.url, primary_url);
        tasks.spawn(async move {
            let result = segments::download_segment(
                &mut segment,
                total_size,
                &source.url,
                &validator,
                &source.client,
                &mut cancellation,
                &mut stop,
                &bandwidth,
                &downloaded,
                &segment_headers,
                origin_cooldowns,
            )
            .await;
            (index, source_index, segment, result)
        });
    }
}

fn context_headers_for_source(
    headers: &[(String, String)],
    source: &Url,
    primary: &Url,
) -> Vec<(String, String)> {
    if source.origin() == primary.origin() {
        return headers.to_vec();
    }
    headers
        .iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("cookie"))
        .cloned()
        .collect()
}

fn next_segment_source(
    current: usize,
    failed_sources: &mut HashSet<usize>,
    source_count: usize,
) -> Option<usize> {
    failed_sources.insert(current);
    (1..source_count)
        .map(|offset| (current + offset) % source_count)
        .find(|candidate| !failed_sources.contains(candidate))
}

fn is_segment_source_failure(error: &DownloadEngineError) -> bool {
    matches!(
        error,
        DownloadEngineError::Request(_)
            | DownloadEngineError::HttpStatus(_)
            | DownloadEngineError::InvalidContentLength
            | DownloadEngineError::InvalidContentRange
            | DownloadEngineError::RangeMismatch
            | DownloadEngineError::RangeNotSatisfiable
            | DownloadEngineError::UnexpectedPartialResponse
            | DownloadEngineError::ContentLengthExceeded { .. }
            | DownloadEngineError::IncompleteResponse { .. }
            | DownloadEngineError::SegmentFailed { .. }
    )
}

async fn report_resource_demand(
    control: &ManagedDownloadControl,
    download_id: DownloadId,
    desired_concurrency: usize,
    active_concurrency: usize,
) -> Result<(), DownloadEngineError> {
    let Some(resource_demand) = &control.resource_demand else {
        return Ok(());
    };
    resource_demand
        .send(ResourceDemand {
            download_id,
            desired_concurrency,
            active_concurrency,
        })
        .await
        .map_err(|_| DownloadEngineError::ResourceManagerUnavailable)
}

impl<R> DownloadEngine for DirectHttpEngine<R>
where
    R: DownloadRepository + Clone,
{
    async fn download(
        &self,
        id: DownloadId,
        cancellation: watch::Receiver<bool>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        DirectHttpEngine::download(self, id, cancellation).await
    }
}

impl<R> ManagedDownloadEngine for DirectHttpEngine<R>
where
    R: DownloadRepository + Clone,
{
    async fn download_managed(
        &self,
        id: DownloadId,
        control: ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        self.download_controlled(id, control, false, None).await
    }
}

fn parse_http_url(source: &str) -> Result<Url, DownloadEngineError> {
    parse_http_url_with_private_policy(source, false)
}

fn parse_http_url_with_private_policy(
    source: &str,
    allow_private: bool,
) -> Result<Url, DownloadEngineError> {
    if source.trim().is_empty() {
        return Err(DownloadEngineError::InvalidUrl);
    }

    let url = Url::parse(source).map_err(|_| DownloadEngineError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(DownloadEngineError::UnsupportedScheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(DownloadEngineError::EmbeddedCredentials);
    }
    if !allow_private && is_internal_target(&url) {
        return Err(DownloadEngineError::InvalidUrl);
    }

    Ok(url)
}

pub(crate) fn redirect_has_safe_structure(previous: &Url, next: &Url) -> bool {
    let Some(host) = next.host_str() else {
        return false;
    };
    if !matches!(next.scheme(), "http" | "https")
        || previous.scheme() == "https" && next.scheme() == "http"
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return false;
    }
    !host.is_empty()
}

pub(crate) fn redirect_target_is_safe(previous: &Url, next: &Url) -> bool {
    if !redirect_has_safe_structure(previous, next) {
        return false;
    }
    let Some(host) = next.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return false;
    }
    if let Ok(addr) = host.parse::<IpAddr>() {
        return !is_local_or_private_ip(addr);
    }
    true
}

fn is_internal_target(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(addr) = host.parse::<IpAddr>() {
        return is_local_or_private_ip(addr);
    }
    url.socket_addrs(|| None)
        .is_ok_and(|addrs| addrs.iter().any(|addr| is_local_or_private_ip(addr.ip())))
}

fn is_local_or_private_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ipv4) => {
            let octets = ipv4.octets();
            ipv4.is_loopback()
                || ipv4.is_private()
                || ipv4.is_link_local()
                || ipv4.is_multicast()
                || ipv4.is_unspecified()
                || octets[0] == 0
                || octets[0] == 100 && (64..=127).contains(&octets[1])
                || octets[0] == 169 && octets[1] == 254
                || octets[0] == 192 && (octets[1] == 0 || octets[1] == 88 && octets[2] == 99)
                || octets[0] == 198
                    && (octets[1] == 18 || octets[1] == 19 || octets[1] == 51 && octets[2] == 100)
                || octets[0] == 203 && octets[1] == 0 && octets[2] == 113
                || octets[0] >= 240
        }
        std::net::IpAddr::V6(ipv6) => {
            ipv6.is_loopback()
                || ipv6.is_unspecified()
                || ipv6.is_multicast()
                || ipv6.is_unicast_link_local()
                || ipv6.is_unique_local()
                || ipv6.segments()[0] & 0xffc0 == 0xfec0
                || ipv6.segments()[0] == 0x2001 && ipv6.segments()[1] == 0x0db8
                || ipv6
                    .to_ipv4()
                    .is_some_and(|ip| is_local_or_private_ip(IpAddr::V4(ip)))
                || ipv6_embedded_ipv4_is_unsafe(ipv6)
        }
    }
}

pub(crate) fn is_blocked_target(ip: std::net::IpAddr, allow_loopback_fixture: bool) -> bool {
    is_local_or_private_ip(ip) && !(allow_loopback_fixture && ip.is_loopback())
}

fn ipv6_embedded_ipv4_is_unsafe(ipv6: std::net::Ipv6Addr) -> bool {
    let segments = ipv6.segments();
    let embedded = if segments[..6] == [0x0064, 0xff9b, 0, 0, 0, 0] {
        Some(std::net::Ipv4Addr::new(
            (segments[6] >> 8) as u8,
            segments[6] as u8,
            (segments[7] >> 8) as u8,
            segments[7] as u8,
        ))
    } else if segments[0] == 0x2002 {
        Some(std::net::Ipv4Addr::new(
            (segments[1] >> 8) as u8,
            segments[1] as u8,
            (segments[2] >> 8) as u8,
            segments[2] as u8,
        ))
    } else {
        None
    };
    embedded.is_some_and(|ip| is_local_or_private_ip(IpAddr::V4(ip)))
}

/// Validates and canonicalizes a direct HTTP/HTTPS source URL for application adapters.
pub fn validate_http_source_url(source: &str) -> Result<String, DownloadEngineError> {
    #[cfg(feature = "phase30-android-test-local-http")]
    let allow_loopback = Url::parse(source)
        .ok()
        .and_then(|url| {
            url.host_str().and_then(|host| {
                host.strip_prefix('[')
                    .and_then(|host| host.strip_suffix(']'))
                    .unwrap_or(host)
                    .parse::<IpAddr>()
                    .ok()
            })
        })
        .is_some_and(|address| address.is_loopback());
    #[cfg(not(feature = "phase30-android-test-local-http"))]
    let allow_loopback = false;

    parse_http_url_with_private_policy(source, allow_loopback).map(|url| url.to_string())
}

/// Builds an HTTP client pinned to the validated public addresses for `source`.
///
/// Redirects are disabled so callers must validate any follow-up URL separately.
pub async fn safe_http_client_for_url(
    source: &str,
    timeout: Duration,
) -> Result<Client, DownloadEngineError> {
    let url = parse_http_url(source)?;
    let host = url.host_str().ok_or(DownloadEngineError::InvalidUrl)?;
    let port = url
        .port_or_known_default()
        .ok_or(DownloadEngineError::InvalidUrl)?;
    let addresses = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| DownloadEngineError::InvalidUrl)?
            .collect::<Vec<_>>()
    };
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| is_blocked_target(address.ip(), false))
    {
        return Err(DownloadEngineError::InvalidUrl);
    }

    Client::builder()
        .no_proxy()
        .connect_timeout(timeout)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(DownloadEngineError::ClientConfiguration)
}

pub(crate) struct SafeHttpRequestConfig<'a> {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub request_timeout: Option<Duration>,
    pub user_agent: Option<&'a str>,
    pub proxy_url: Option<&'a str>,
    pub allow_loopback_fixture: bool,
}

pub(crate) async fn send_safe_http_request(
    method: Method,
    initial_url: &Url,
    config: &SafeHttpRequestConfig<'_>,
    headers_for_url: impl Fn(&Url) -> Vec<(String, String)>,
) -> Result<(Response, Url), DownloadEngineError> {
    const MAX_REDIRECTS: u8 = 10;

    let mut url = initial_url.clone();
    for redirect_count in 0..=MAX_REDIRECTS {
        let client = safe_http_client_for_url_with_config(&url, config).await?;
        let mut request = client.request(method.clone(), url.clone());
        for (name, value) in headers_for_url(&url) {
            request = request.header(name, value);
        }
        let response = request.send().await.map_err(DownloadEngineError::Request)?;
        if !matches!(
            response.status(),
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            return Ok((response, url));
        }
        if redirect_count == MAX_REDIRECTS {
            return Err(DownloadEngineError::InvalidUrl);
        }
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(DownloadEngineError::InvalidUrl)?;
        let next_url = response
            .url()
            .join(location)
            .map_err(|_| DownloadEngineError::InvalidUrl)?;
        if !redirect_has_safe_structure(&url, &next_url) {
            return Err(DownloadEngineError::InvalidUrl);
        }
        url = next_url;
    }
    Err(DownloadEngineError::InvalidUrl)
}

async fn safe_http_client_for_url_with_config(
    url: &Url,
    config: &SafeHttpRequestConfig<'_>,
) -> Result<Client, DownloadEngineError> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(DownloadEngineError::InvalidUrl);
    }
    let host = url.host_str().ok_or(DownloadEngineError::InvalidUrl)?;
    let port = url
        .port_or_known_default()
        .ok_or(DownloadEngineError::InvalidUrl)?;
    let addresses = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| DownloadEngineError::InvalidUrl)?
            .collect::<Vec<_>>()
    };
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| is_blocked_target(address.ip(), config.allow_loopback_fixture))
    {
        return Err(DownloadEngineError::InvalidUrl);
    }

    let mut builder = Client::builder()
        .connect_timeout(config.connect_timeout)
        .read_timeout(config.read_timeout)
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, &addresses);
    if let Some(timeout) = config.request_timeout {
        builder = builder.timeout(timeout);
    }
    if let Some(user_agent) = config.user_agent {
        builder = builder.user_agent(user_agent);
    }
    if let Some(proxy_url) = config.proxy_url {
        builder = builder.proxy(
            reqwest::Proxy::all(proxy_url).map_err(DownloadEngineError::ClientConfiguration)?,
        );
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(DownloadEngineError::ClientConfiguration)
}

pub(crate) async fn read_response_limited(
    mut response: Response,
    max_bytes: usize,
) -> Result<Vec<u8>, DownloadEngineError> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(DownloadEngineError::InvalidUrl);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(DownloadEngineError::Request)?
    {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DownloadEngineError::InvalidUrl);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn same_http_target(response: &Url, requested: &Url) -> bool {
    let mut response = response.clone();
    let mut requested = requested.clone();
    response.set_fragment(None);
    requested.set_fragment(None);
    response == requested
}

pub(crate) fn response_validator(response: &Response) -> Option<String> {
    response
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .or_else(|| {
            response
                .headers()
                .get(LAST_MODIFIED)
                .and_then(|value| value.to_str().ok())
        })
        .map(str::to_owned)
}

fn is_retryable_body_failure(error: &DownloadEngineError) -> bool {
    matches!(
        error,
        DownloadEngineError::Request(source) if source.is_body() || source.is_decode()
    ) || matches!(error, DownloadEngineError::IncompleteResponse { .. })
}

fn http_multi_source_set_path(destination: &Path) -> PathBuf {
    let mut path = destination.as_os_str().to_os_string();
    path.push(".fetchx.sources");
    PathBuf::from(path)
}

/// Persists an ordered set of HTTP(S) sources for one DirectHTTP queue row.
///
/// The engine may assign ranges across candidates only with an expected
/// whole-object SHA-256 and successful, consistent range probes.
pub async fn save_http_multi_source_set(
    destination: &Path,
    urls: &[String],
) -> Result<(), DownloadEngineError> {
    if !(2..=MAX_HTTP_SOURCE_URLS).contains(&urls.len()) {
        return Err(DownloadEngineError::InvalidConfiguration);
    }
    let mut normalized = Vec::with_capacity(urls.len());
    for source in urls {
        if source.len() > MAX_HTTP_SOURCE_URL_LENGTH {
            return Err(DownloadEngineError::InvalidConfiguration);
        }
        let canonical = validate_http_source_url(source)?;
        if normalized.contains(&canonical) {
            return Err(DownloadEngineError::InvalidConfiguration);
        }
        normalized.push(canonical);
    }
    let bytes = serde_json::to_vec(&HttpMultiSourceSet {
        version: 1,
        urls: normalized,
    })
    .map_err(|error| DownloadEngineError::InvalidPartialMetadata(error.to_string()))?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(http_multi_source_set_path(destination))
        .await
        .map_err(DownloadEngineError::Io)?;
    let write_result = async {
        file.write_all(&bytes).await?;
        file.flush().await?;
        file.sync_all().await
    }
    .await;
    if let Err(error) = write_result {
        drop(file);
        if let Err(cleanup_error) = fs::remove_file(http_multi_source_set_path(destination)).await
            && cleanup_error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(DownloadEngineError::InvalidPartialMetadata(format!(
                "multi-source metadata write failed ({error}) and cleanup failed ({cleanup_error})"
            )));
        }
        return Err(DownloadEngineError::Io(error));
    }
    Ok(())
}

/// Removes the persisted source set after successful publication or failed admission.
pub async fn remove_http_multi_source_set(destination: &Path) -> Result<(), DownloadEngineError> {
    match fs::remove_file(http_multi_source_set_path(destination)).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(DownloadEngineError::Io(error)),
    }
}

async fn load_http_multi_source_set(
    destination: &Path,
) -> Result<Option<HttpMultiSourceSet>, DownloadEngineError> {
    let path = http_multi_source_set_path(destination);
    let metadata = match fs::symlink_metadata(&path).await {
        Ok(metadata) if metadata.file_type().is_file() => metadata,
        Ok(_) => {
            return Err(DownloadEngineError::InvalidPartialMetadata(
                "multi-source metadata is not a regular file".to_owned(),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DownloadEngineError::Io(error)),
    };
    if metadata.len() > MAX_HTTP_SOURCE_SET_BYTES {
        return Err(DownloadEngineError::InvalidPartialMetadata(
            "multi-source metadata exceeds its size limit".to_owned(),
        ));
    }
    let bytes = fs::read(path).await.map_err(DownloadEngineError::Io)?;
    let source_set: HttpMultiSourceSet = serde_json::from_slice(&bytes)
        .map_err(|error| DownloadEngineError::InvalidPartialMetadata(error.to_string()))?;
    if source_set.version != 1 || !(2..=MAX_HTTP_SOURCE_URLS).contains(&source_set.urls.len()) {
        return Err(DownloadEngineError::InvalidPartialMetadata(
            "multi-source metadata has an unsupported version or invalid URL list".to_owned(),
        ));
    }
    let parsed_urls = source_set
        .urls
        .iter()
        .map(|url| {
            if url.len() > MAX_HTTP_SOURCE_URL_LENGTH {
                Err(DownloadEngineError::InvalidUrl)
            } else {
                parse_http_source_structure(url)
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            DownloadEngineError::InvalidPartialMetadata(
                "multi-source metadata has an unsupported version or invalid URL list".to_owned(),
            )
        })?;
    let mut unique_urls = parsed_urls
        .into_iter()
        .map(|url| url.to_string())
        .collect::<Vec<_>>();
    unique_urls.sort();
    unique_urls.dedup();
    if unique_urls.len() != source_set.urls.len() {
        return Err(DownloadEngineError::InvalidPartialMetadata(
            "multi-source metadata contains duplicate URLs".to_owned(),
        ));
    }
    Ok(Some(source_set))
}

fn parse_http_source_structure(source: &str) -> Result<Url, DownloadEngineError> {
    if source.trim().is_empty() {
        return Err(DownloadEngineError::InvalidUrl);
    }
    let url = Url::parse(source).map_err(|_| DownloadEngineError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(DownloadEngineError::InvalidUrl);
    }
    Ok(url)
}

fn is_source_failure(error: &DownloadEngineError) -> bool {
    matches!(
        error,
        DownloadEngineError::Request(_)
            | DownloadEngineError::HttpStatus(_)
            | DownloadEngineError::InvalidContentLength
            | DownloadEngineError::InvalidContentRange
            | DownloadEngineError::RangeMismatch
            | DownloadEngineError::RangeNotSatisfiable
            | DownloadEngineError::UnexpectedPartialResponse
            | DownloadEngineError::ContentLengthExceeded { .. }
            | DownloadEngineError::IncompleteResponse { .. }
            | DownloadEngineError::SegmentFailed { .. }
            | DownloadEngineError::SegmentWorkerFailed
            | DownloadEngineError::Sha256Mismatch { .. }
    )
}

fn resource_identity_path(temporary: &Path) -> PathBuf {
    let mut path = temporary.as_os_str().to_os_string();
    path.push(".meta");
    PathBuf::from(path)
}

fn resource_identity_version() -> u8 {
    1
}

async fn load_resource_identity(
    temporary: &Path,
) -> Result<Option<ResourceIdentity>, DownloadEngineError> {
    let path = resource_identity_path(temporary);
    match fs::symlink_metadata(&path).await {
        Ok(metadata) if metadata.file_type().is_file() && metadata.len() <= 256 * 1024 => {}
        Ok(_) => {
            warn!(
                error_code = "HTTP_RESUME_METADATA_INVALID",
                "ignoring invalid HTTP resume metadata"
            );
            return Ok(None);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DownloadEngineError::Io(error)),
    }
    let bytes = match fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DownloadEngineError::Io(error)),
    };
    match serde_json::from_slice::<ResourceIdentity>(&bytes) {
        Ok(identity) if valid_resource_identity(&identity) => Ok(Some(identity)),
        Err(_error) => {
            warn!(
                error_code = "HTTP_RESUME_METADATA_INVALID",
                "ignoring invalid HTTP resume metadata"
            );
            Ok(None)
        }
        Ok(_) => {
            warn!(
                error_code = "HTTP_RESUME_METADATA_INVALID",
                "ignoring invalid HTTP resume metadata"
            );
            Ok(None)
        }
    }
}

fn valid_resource_identity(identity: &ResourceIdentity) -> bool {
    identity.version == 1
        && identity.extra_headers.len() <= 3
        && identity
            .extra_headers
            .iter()
            .all(|(name, value)| name.len() <= 128 && value.len() <= 8192)
        && valid_identity_source_urls(&identity.multi_source_urls)
        && (identity.multi_source_sha256.is_none()
            || (identity
                .multi_source_sha256
                .as_deref()
                .is_some_and(is_valid_sha256)
                && identity.multi_source_urls.len() >= 2))
        && (identity.multi_source_sha256.is_some() || identity.multi_source_urls.is_empty())
}

fn valid_identity_source_urls(urls: &[String]) -> bool {
    if urls.is_empty() {
        return true;
    }
    if !(2..=MAX_HTTP_SOURCE_URLS).contains(&urls.len()) {
        return false;
    }
    let mut unique = HashSet::with_capacity(urls.len());
    urls.iter().all(|url| {
        url.len() <= MAX_HTTP_SOURCE_URL_LENGTH
            && parse_http_source_structure(url).is_ok_and(|parsed| parsed.as_str() == url)
            && unique.insert(url)
    })
}

async fn save_resource_identity(
    temporary: &Path,
    identity: &ResourceIdentity,
) -> Result<(), DownloadEngineError> {
    let bytes = serde_json::to_vec(identity)
        .map_err(|error| DownloadEngineError::InvalidPartialMetadata(error.to_string()))?;
    if bytes.len() > 256 * 1024 || !valid_resource_identity(identity) {
        return Err(DownloadEngineError::InvalidPartialMetadata(
            "resume identity exceeds its bounds or is invalid".to_owned(),
        ));
    }
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(resource_identity_path(temporary))
        .await
        .map_err(DownloadEngineError::Io)?;
    file.write_all(&bytes)
        .await
        .map_err(DownloadEngineError::Io)?;
    file.flush().await.map_err(DownloadEngineError::Io)?;
    file.sync_all().await.map_err(DownloadEngineError::Io)?;
    Ok(())
}

/// Saves initial browser context headers (e.g. Referer, User-Agent, Cookie)
/// to the download's `.meta` sidecar before the transfer starts so they
/// are immediately available to the engine and survive retries/resumes.
pub async fn save_initial_context_headers(
    destination: &Path,
    url: &str,
    headers: Vec<(String, String)>,
) -> Result<(), DownloadEngineError> {
    let safe_headers: Vec<(String, String)> = headers
        .into_iter()
        .filter(|(name, value)| {
            let lower = name.to_ascii_lowercase();
            matches!(lower.as_str(), "referer" | "user-agent" | "cookie")
                && !value.is_empty()
                && value.bytes().all(|b| b >= 0x20 && b != 0x7F)
                && value.len() <= 8192
        })
        .take(3)
        .collect();

    if safe_headers.is_empty() {
        return Ok(());
    }

    let temp = temporary_path(destination);
    let existing = load_resource_identity(&temp).await?;
    let identity = match existing {
        Some(mut id_meta) => {
            id_meta.extra_headers = safe_headers;
            id_meta
        }
        None => ResourceIdentity {
            version: 1,
            url: url.to_owned(),
            validator: None,
            finalizing: false,
            total_size: None,
            segment_count: None,
            extra_headers: safe_headers,
            multi_source_sha256: None,
            multi_source_urls: Vec::new(),
        },
    };
    save_resource_identity(&temp, &identity).await
}

/// Loads browser context headers previously persisted for a destination.
pub async fn load_context_headers(
    destination: &Path,
) -> Result<Vec<(String, String)>, DownloadEngineError> {
    let temp = temporary_path(destination);
    Ok(load_resource_identity(&temp)
        .await?
        .map(|identity| identity.extra_headers)
        .unwrap_or_default())
}

async fn mark_resource_finalizing(
    temporary: &Path,
    total_size: u64,
) -> Result<(), DownloadEngineError> {
    let mut identity = load_resource_identity(temporary).await?.ok_or_else(|| {
        DownloadEngineError::InvalidPartialMetadata(
            "resume identity is missing before finalization".to_owned(),
        )
    })?;
    identity.finalizing = true;
    identity.total_size = Some(total_size);
    save_resource_identity(temporary, &identity).await
}

async fn files_equal(left: &Path, right: &Path) -> Result<bool, DownloadEngineError> {
    let left_metadata = fs::symlink_metadata(left)
        .await
        .map_err(DownloadEngineError::Io)?;
    let right_metadata = fs::symlink_metadata(right)
        .await
        .map_err(DownloadEngineError::Io)?;
    if !left_metadata.file_type().is_file()
        || !right_metadata.file_type().is_file()
        || left_metadata.len() != right_metadata.len()
    {
        return Ok(false);
    }

    let mut left_file = File::open(left).await.map_err(DownloadEngineError::Io)?;
    let mut right_file = File::open(right).await.map_err(DownloadEngineError::Io)?;
    let mut left_buffer = [0_u8; 64 * 1024];
    let mut right_buffer = [0_u8; 64 * 1024];
    loop {
        let left_read = left_file
            .read(&mut left_buffer)
            .await
            .map_err(DownloadEngineError::Io)?;
        let right_read = right_file
            .read(&mut right_buffer)
            .await
            .map_err(DownloadEngineError::Io)?;
        if left_read != right_read || left_buffer[..left_read] != right_buffer[..right_read] {
            return Ok(false);
        }
        if left_read == 0 {
            return Ok(true);
        }
    }
}

async fn remove_published_temporary(path: &Path) {
    if let Err(error) = fs::remove_file(path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        warn!(
            error_code = "HTTP_TEMPORARY_FILE_CLEANUP_FAILED",
            "could not remove finalized temporary file"
        );
    }
    if let Err(error) = fs::remove_file(resource_identity_path(path)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        warn!(
            error_code = "HTTP_RESUME_METADATA_CLEANUP_FAILED",
            "could not remove finalized HTTP resume metadata"
        );
    }
}

fn parse_retry_after(response: &Response) -> Option<Duration> {
    let value = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    retry_after_delay(value)
}

async fn wait_for_retry(
    delay: Duration,
    control: &mut ManagedDownloadControl,
) -> Result<(), DownloadEngineError> {
    let sleep = tokio::time::sleep(delay);
    tokio::pin!(sleep);
    loop {
        if *control.cancellation.borrow_and_update() {
            return Err(DownloadEngineError::Cancelled);
        }
        if *control.pause.borrow() {
            return Err(DownloadEngineError::Paused);
        }
        tokio::select! {
            _ = &mut sleep => return Ok(()),
            changed = control.cancellation.changed() => {
                if changed.is_err() || *control.cancellation.borrow_and_update() {
                    return Err(DownloadEngineError::Cancelled);
                }
            }
            changed = control.pause.changed() => {
                if changed.is_err() || *control.pause.borrow() {
                    return Err(DownloadEngineError::Paused);
                }
            }
        }
    }
}

fn parse_content_length(response: &Response) -> Result<Option<u64>, DownloadEngineError> {
    response
        .headers()
        .get(CONTENT_LENGTH)
        .map(|header| {
            header
                .to_str()
                .ok()
                .and_then(|value| value.parse().ok())
                .ok_or(DownloadEngineError::InvalidContentLength)
        })
        .transpose()
}

fn parse_content_range(response: &Response) -> Result<ContentRange, DownloadEngineError> {
    let value = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .ok_or(DownloadEngineError::InvalidContentRange)?;
    let value = value
        .strip_prefix("bytes ")
        .ok_or(DownloadEngineError::InvalidContentRange)?;
    let (range, total) = value
        .split_once('/')
        .ok_or(DownloadEngineError::InvalidContentRange)?;
    let (start, end) = range
        .split_once('-')
        .ok_or(DownloadEngineError::InvalidContentRange)?;
    let start = start
        .parse::<u64>()
        .map_err(|_| DownloadEngineError::InvalidContentRange)?;
    let end = end
        .parse::<u64>()
        .map_err(|_| DownloadEngineError::InvalidContentRange)?;
    let total = if total == "*" {
        None
    } else {
        Some(
            total
                .parse::<u64>()
                .map_err(|_| DownloadEngineError::InvalidContentRange)?,
        )
    };

    if end < start || total.is_some_and(|total| total <= end) {
        return Err(DownloadEngineError::InvalidContentRange);
    }

    Ok(ContentRange { start, end, total })
}

fn parse_unsatisfied_range(response: &Response) -> Result<UnsatisfiedRange, DownloadEngineError> {
    let value = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .ok_or(DownloadEngineError::InvalidContentRange)?;
    let total = value
        .strip_prefix("bytes */")
        .ok_or(DownloadEngineError::InvalidContentRange)?
        .parse::<u64>()
        .map_err(|_| DownloadEngineError::InvalidContentRange)?;

    Ok(UnsatisfiedRange { total })
}

async fn inspect_partial_file(path: &Path) -> Result<Option<u64>, DownloadEngineError> {
    match fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.file_type().is_file() => Ok(Some(metadata.len())),
        Ok(_) => Err(DownloadEngineError::InvalidPartialFile),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(DownloadEngineError::Io(error)),
    }
}

async fn open_partial_file(
    path: &Path,
    expected_size: u64,
    append: bool,
    exists: bool,
) -> Result<File, DownloadEngineError> {
    if exists {
        let path_metadata = fs::symlink_metadata(path)
            .await
            .map_err(DownloadEngineError::Io)?;
        if !path_metadata.file_type().is_file() {
            return Err(DownloadEngineError::InvalidPartialFile);
        }
        if append && path_metadata.len() != expected_size {
            return Err(DownloadEngineError::PartialFileChanged);
        }

        let mut file = OpenOptions::new()
            .write(true)
            .truncate(!append)
            .open(path)
            .await
            .map_err(DownloadEngineError::Io)?;
        if append {
            if file
                .metadata()
                .await
                .map_err(DownloadEngineError::Io)?
                .len()
                != expected_size
            {
                return Err(DownloadEngineError::PartialFileChanged);
            }
            file.seek(SeekFrom::End(0))
                .await
                .map_err(DownloadEngineError::Io)?;
        }
        return Ok(file);
    }

    if append {
        return Err(DownloadEngineError::PartialFileChanged);
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                DownloadEngineError::TemporaryFileExists
            } else {
                DownloadEngineError::Io(error)
            }
        })
}

async fn reset_partial_file(path: &Path, exists: bool) -> Result<(), DownloadEngineError> {
    drop(open_partial_file(path, 0, false, exists).await?);
    Ok(())
}

fn next_timestamp(previous: Timestamp) -> Result<Timestamp, DownloadEngineError> {
    let next_millisecond = previous
        .as_unix_millis()
        .checked_add(1)
        .ok_or(TimestampError::OutOfRange)?;
    Ok(Timestamp::now()?.max(Timestamp::from_unix_millis(next_millisecond)))
}

fn temporary_path(destination: &Path) -> PathBuf {
    let mut name: OsString = destination.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

fn segment_file_path(
    temporary: &Path,
    segment_count: usize,
    total_size: u64,
    index: usize,
) -> PathBuf {
    let mut name: OsString = temporary.as_os_str().to_os_string();
    name.push(format!(".segments-{segment_count}-{total_size}-{index}"));
    PathBuf::from(name)
}

async fn segmented_layout(
    temporary: &Path,
    configured_segment_count: usize,
    total_size: u64,
) -> Result<usize, DownloadEngineError> {
    if configured_segment_count != 4 {
        for candidate in std::iter::once(4).chain(2..=64) {
            if candidate == configured_segment_count {
                continue;
            }
            for index in 0..candidate {
                let path = segment_file_path(temporary, candidate, total_size, index);
                match fs::symlink_metadata(path).await {
                    Ok(_) => return Ok(candidate),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(DownloadEngineError::Io(error)),
                }
            }
        }
    }
    Ok(configured_segment_count)
}

async fn segment_files_size(
    temporary: &Path,
    segment_count: usize,
    total_size: u64,
) -> Result<u64, DownloadEngineError> {
    let planned = segments::plan_segments(total_size, segment_count, |index| {
        segment_file_path(temporary, segment_count, total_size, index)
    })
    .map_err(|_| DownloadEngineError::InvalidConfiguration)?
    .ok_or(DownloadEngineError::InvalidConfiguration)?;
    let mut total = 0_u64;
    for segment in planned {
        let size = match fs::symlink_metadata(&segment.path).await {
            Ok(metadata) if metadata.file_type().is_file() => metadata.len(),
            Ok(_) => return Err(DownloadEngineError::InvalidPartialFile),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(DownloadEngineError::Io(error)),
        };
        if size > segment.expected_length {
            return Err(DownloadEngineError::SegmentFailed {
                index: segment.index,
                start: segment.start,
                end: segment.end,
            });
        }
        total = total
            .checked_add(size)
            .ok_or(DownloadEngineError::ByteCountOverflow)?;
    }
    Ok(total)
}

async fn assemble_segments(
    segments: &[Segment],
    temporary: &Path,
    total_size: u64,
    cancellation: &mut watch::Receiver<bool>,
    pause: &mut watch::Receiver<bool>,
) -> Result<(), DownloadEngineError> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)
        .await
        .map_err(DownloadEngineError::Io)?;
    let mut copied = 0_u64;
    let mut buffer = vec![0_u8; 64 * 1024];

    for segment in segments {
        if segment.expected_length != segment.end - segment.start + 1 {
            return Err(DownloadEngineError::SegmentFailed {
                index: segment.index,
                start: segment.start,
                end: segment.end,
            });
        }
        let metadata = fs::symlink_metadata(&segment.path)
            .await
            .map_err(DownloadEngineError::Io)?;
        if !metadata.file_type().is_file() || metadata.len() != segment.expected_length {
            return Err(DownloadEngineError::SegmentFailed {
                index: segment.index,
                start: segment.start,
                end: segment.end,
            });
        }
        let mut input = File::open(&segment.path)
            .await
            .map_err(DownloadEngineError::Io)?;
        let mut segment_copied = 0_u64;
        loop {
            if *cancellation.borrow_and_update() {
                return Err(DownloadEngineError::Cancelled);
            }
            if *pause.borrow() {
                return Err(DownloadEngineError::Paused);
            }
            let read = input
                .read(&mut buffer)
                .await
                .map_err(DownloadEngineError::Io)?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .await
                .map_err(DownloadEngineError::Io)?;
            let read = u64::try_from(read).map_err(|_| DownloadEngineError::ByteCountOverflow)?;
            segment_copied = segment_copied
                .checked_add(read)
                .ok_or(DownloadEngineError::ByteCountOverflow)?;
            copied = copied
                .checked_add(read)
                .ok_or(DownloadEngineError::ByteCountOverflow)?;
            if segment_copied > segment.expected_length || copied > total_size {
                return Err(DownloadEngineError::SegmentFailed {
                    index: segment.index,
                    start: segment.start,
                    end: segment.end,
                });
            }
        }
        if segment_copied != segment.expected_length {
            return Err(DownloadEngineError::SegmentFailed {
                index: segment.index,
                start: segment.start,
                end: segment.end,
            });
        }
    }

    if copied != total_size {
        return Err(DownloadEngineError::IncompleteResponse {
            expected: total_size,
            actual: copied,
        });
    }
    output.flush().await.map_err(DownloadEngineError::Io)?;
    output.sync_all().await.map_err(DownloadEngineError::Io)?;
    let final_size = output
        .metadata()
        .await
        .map_err(DownloadEngineError::Io)?
        .len();
    if final_size != total_size {
        return Err(DownloadEngineError::IncompleteResponse {
            expected: total_size,
            actual: final_size,
        });
    }
    Ok(())
}

async fn cleanup_segment_files(
    temporary: &Path,
    segment_count: usize,
    total_size: u64,
) -> Result<(), DownloadEngineError> {
    for index in 0..segment_count {
        let path = segment_file_path(temporary, segment_count, total_size, index);
        match fs::symlink_metadata(&path).await {
            Ok(metadata) if metadata.file_type().is_file() => {
                fs::remove_file(path)
                    .await
                    .map_err(DownloadEngineError::Io)?;
            }
            Ok(_) => return Err(DownloadEngineError::InvalidPartialFile),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(DownloadEngineError::Io(error)),
        }
    }
    Ok(())
}

async fn remove_partial_file(temporary: &Path) -> Result<(), DownloadEngineError> {
    match fs::symlink_metadata(temporary).await {
        Ok(metadata) if metadata.file_type().is_file() => {
            fs::remove_file(temporary)
                .await
                .map_err(DownloadEngineError::Io)?;
            Ok(())
        }
        Ok(_) => Err(DownloadEngineError::InvalidPartialFile),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(DownloadEngineError::Io(error)),
    }
}

async fn publish_without_replacement(
    temporary: &Path,
    destination: &Path,
) -> Result<(), DownloadEngineError> {
    verify_expected_sha256(temporary, destination).await?;
    // Try hard link first (zero-copy, atomic on same filesystem).
    match fs::hard_link(temporary, destination).await {
        Ok(()) => {
            remove_expected_sha256(destination).await;
            return Ok(());
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(DownloadEngineError::DestinationExists);
        }

        Err(_) => {
            // Hard link failed (cross-device or unsupported FS — e.g. Android external
            // storage does not support hard links). Fall back to copy-then-delete.
        }
    }

    match fs::copy(temporary, destination).await {
        Ok(_) => {
            let _ = fs::remove_file(temporary).await;
            remove_expected_sha256(destination).await;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(DownloadEngineError::DestinationExists)
        }
        Err(error) => Err(DownloadEngineError::Io(error)),
    }
}

async fn publish_verified_atomically(
    temporary: &Path,
    destination: &Path,
    expected_sha256: &str,
) -> Result<(), DownloadEngineError> {
    verify_sha256(temporary, expected_sha256).await?;
    fs::hard_link(temporary, destination)
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                DownloadEngineError::DestinationExists
            } else {
                DownloadEngineError::Io(error)
            }
        })?;
    remove_expected_sha256(destination).await;
    Ok(())
}

async fn verify_expected_sha256(
    temporary: &Path,
    destination: &Path,
) -> Result<(), DownloadEngineError> {
    let Some(expected) = load_expected_sha256(destination).await? else {
        return Ok(());
    };
    verify_sha256(temporary, &expected).await
}

async fn verify_sha256(temporary: &Path, expected: &str) -> Result<(), DownloadEngineError> {
    let mut file = File::open(temporary)
        .await
        .map_err(DownloadEngineError::Io)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(DownloadEngineError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = hex::encode(hasher.finalize());
    if actual != expected {
        return Err(DownloadEngineError::Sha256Mismatch {
            expected: expected.to_owned(),
            actual,
        });
    }
    Ok(())
}

async fn verify_ed2k_hash(path: &Path, expected: &str) -> Result<(), DownloadEngineError> {
    let mut file = File::open(path).await.map_err(DownloadEngineError::Io)?;
    let multipart = file
        .metadata()
        .await
        .map_err(DownloadEngineError::Io)?
        .len()
        > ED2K_PART_SIZE;
    let mut hasher = md4::Md4::new();
    let mut part_hasher = md4::Md4::new();
    let mut part_bytes = 0_u64;
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(DownloadEngineError::Io)?;
        if read == 0 {
            break;
        }
        if !multipart {
            hasher.update(&buffer[..read]);
            continue;
        }

        let mut chunk = &buffer[..read];
        while !chunk.is_empty() {
            let remaining = (ED2K_PART_SIZE - part_bytes) as usize;
            let part = chunk.len().min(remaining);
            part_hasher.update(&chunk[..part]);
            part_bytes += part as u64;
            chunk = &chunk[part..];
            if part_bytes == ED2K_PART_SIZE {
                hasher.update(part_hasher.finalize_reset());
                part_bytes = 0;
            }
        }
    }
    if multipart && part_bytes > 0 {
        hasher.update(part_hasher.finalize());
    }
    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(DownloadEngineError::MetalinkChecksumMismatch {
            algorithm: "ed2k-md4".to_owned(),
            expected: expected.to_ascii_lowercase(),
            actual,
        });
    }
    Ok(())
}

async fn load_expected_sha256(destination: &Path) -> Result<Option<String>, DownloadEngineError> {
    let mut sidecar = destination.as_os_str().to_os_string();
    sidecar.push(".fetchx.sha256");
    let sidecar = PathBuf::from(sidecar);
    match fs::symlink_metadata(&sidecar).await {
        Ok(metadata) if metadata.file_type().is_file() && metadata.len() <= 128 => {}
        Ok(_) => return Err(DownloadEngineError::InvalidConfiguration),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DownloadEngineError::Io(error)),
    }
    let expected = fs::read_to_string(sidecar)
        .await
        .map_err(DownloadEngineError::Io)?
        .trim()
        .to_ascii_lowercase();
    if !is_valid_sha256(&expected) {
        return Err(DownloadEngineError::InvalidConfiguration);
    }
    Ok(Some(expected))
}

fn is_valid_sha256(checksum: &str) -> bool {
    checksum.len() == 64 && checksum.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn remove_expected_sha256(destination: &Path) {
    let mut sidecar = destination.as_os_str().to_os_string();
    sidecar.push(".fetchx.sha256");
    if let Err(error) = fs::remove_file(PathBuf::from(sidecar)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        warn!(%error, "could not remove verified SHA-256 metadata");
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DirectHttpEngine, ED2K_PART_SIZE, ResourceIdentity, context_headers_for_source,
        is_blocked_target, redirect_target_is_safe, remove_published_temporary,
        resource_identity_path, save_resource_identity, temporary_path, validate_http_source_url,
        verify_ed2k_hash,
    };
    use fetchx_core::DownloadStateMachine;
    use fetchx_models::{
        DownloadId, DownloadItem, DownloadSource, EngineKind, FileName, Timestamp,
    };
    use fetchx_storage::{Database, DownloadRepository};
    use reqwest::Url;
    use sha2::Digest as _;
    use std::{error::Error, path::Path};

    #[tokio::test]
    async fn verifies_ed2k_multipart_hash() {
        const PART_SIZE: usize = ED2K_PART_SIZE as usize;

        let body = vec![0x5a; PART_SIZE + 37];
        let mut expected = md4::Md4::new();
        expected.update(md4::Md4::digest(&body[..PART_SIZE]));
        expected.update(md4::Md4::digest(&body[PART_SIZE..]));
        let expected = hex::encode(expected.finalize());
        let directory = tempfile::tempdir().expect("create ED2K test directory");
        let path = directory.path().join("multipart.bin");
        tokio::fs::write(&path, &body)
            .await
            .expect("write ED2K test data");

        verify_ed2k_hash(&path, &expected)
            .await
            .expect("multipart ED2K hash should match");
        let raw_md4 = hex::encode(md4::Md4::digest(&body));
        assert!(verify_ed2k_hash(&path, &raw_md4).await.is_err());
    }

    #[tokio::test]
    async fn published_download_cleanup_removes_resume_metadata() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is after the Unix epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "fetchx-http-cleanup-{}-{unique}",
            std::process::id()
        ));
        tokio::fs::create_dir(&directory)
            .await
            .expect("create isolated test directory");
        let temporary = directory.join("video.mkv.part");
        let metadata = resource_identity_path(&temporary);
        tokio::fs::write(&temporary, b"partial")
            .await
            .expect("write temporary download");
        tokio::fs::write(&metadata, b"resume identity")
            .await
            .expect("write resume metadata");

        remove_published_temporary(&temporary).await;

        assert!(
            !tokio::fs::try_exists(&temporary)
                .await
                .expect("check temporary file")
        );
        assert!(
            !tokio::fs::try_exists(&metadata)
                .await
                .expect("check resume metadata")
        );
        tokio::fs::remove_dir(&directory)
            .await
            .expect("remove isolated test directory");
    }

    async fn create_interrupted_http_item(
        database: &Database,
        destination: &Path,
    ) -> Result<DownloadItem, Box<dyn Error>> {
        let item = DownloadItem::new(
            DownloadId::new(),
            DownloadSource::new("https://example.test/file.bin", EngineKind::DirectHttp)?,
            FileName::new("file.bin")?,
            destination.to_path_buf(),
            Timestamp::now()?,
        );
        let repository = database.downloads();
        repository.create(&item).await?;
        let state_machine = DownloadStateMachine::new(repository);
        state_machine
            .transition(item.id(), fetchx_models::DownloadStatus::Preparing)
            .await?;
        let interrupted = state_machine
            .transition(item.id(), fetchx_models::DownloadStatus::Downloading)
            .await?;
        Ok(interrupted)
    }

    #[tokio::test]
    async fn startup_reconciliation_completes_verified_http_publication()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("file.bin");
        let database = Database::connect("sqlite::memory:").await?;
        let item = create_interrupted_http_item(&database, &destination).await?;
        let temporary = temporary_path(&destination);
        let payload = b"finalized-before-crash";
        tokio::fs::write(&temporary, payload).await?;
        tokio::fs::hard_link(&temporary, &destination).await?;
        save_resource_identity(
            &temporary,
            &ResourceIdentity {
                version: 1,
                url: item.source().url().to_owned(),
                validator: None,
                finalizing: true,
                total_size: Some(payload.len() as u64),
                segment_count: None,
                extra_headers: Vec::new(),
                multi_source_sha256: None,
                multi_source_urls: Vec::new(),
            },
        )
        .await?;
        let engine = DirectHttpEngine::new(database.downloads())?;

        let completed = engine
            .reconcile_startup_finalization(&item)
            .await?
            .ok_or("startup did not reconcile the published HTTP output")?;
        let persisted = database
            .downloads()
            .get(item.id())
            .await?
            .ok_or("reconciled HTTP download was not persisted")?;

        assert_eq!(completed.status(), fetchx_models::DownloadStatus::Completed);
        assert_eq!(persisted.status(), fetchx_models::DownloadStatus::Completed);
        assert_eq!(tokio::fs::read(&destination).await?, payload);
        assert!(!tokio::fs::try_exists(&temporary).await?);
        assert!(!tokio::fs::try_exists(resource_identity_path(&temporary)).await?);
        Ok(())
    }

    #[tokio::test]
    async fn startup_reconciliation_preserves_mismatched_http_destination()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let destination = directory.path().join("file.bin");
        let database = Database::connect("sqlite::memory:").await?;
        let item = create_interrupted_http_item(&database, &destination).await?;
        let temporary = temporary_path(&destination);
        tokio::fs::write(&temporary, b"finalized-data").await?;
        tokio::fs::write(&destination, b"corrupted-data").await?;
        save_resource_identity(
            &temporary,
            &ResourceIdentity {
                version: 1,
                url: item.source().url().to_owned(),
                validator: None,
                finalizing: true,
                total_size: Some(14),
                segment_count: None,
                extra_headers: Vec::new(),
                multi_source_sha256: None,
                multi_source_urls: Vec::new(),
            },
        )
        .await?;
        let engine = DirectHttpEngine::new(database.downloads())?;

        assert!(
            engine
                .reconcile_startup_finalization(&item)
                .await?
                .is_none()
        );
        let persisted = database
            .downloads()
            .get(item.id())
            .await?
            .ok_or("unreconciled HTTP download disappeared")?;
        assert_eq!(
            persisted.status(),
            fetchx_models::DownloadStatus::Downloading
        );
        assert_eq!(tokio::fs::read(&destination).await?, b"corrupted-data");
        assert_eq!(tokio::fs::read(&temporary).await?, b"finalized-data");
        Ok(())
    }

    #[test]
    fn rejects_local_private_network_targets() {
        for source in [
            "http://localhost/",
            "http://127.0.0.1/",
            "http://127.0.0.2/",
            "http://10.0.0.1/",
            "http://100.64.0.1/",
            "http://192.0.2.1/",
            "http://192.168.1.2/",
            "http://198.18.0.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[2001:db8::1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://[2002:7f00:1::]/",
        ] {
            let loopback = matches!(
                source,
                "http://127.0.0.1/" | "http://127.0.0.2/" | "http://[::1]/"
            );
            assert_eq!(
                validate_http_source_url(source).is_ok(),
                cfg!(feature = "phase30-android-test-local-http") && loopback,
                "{source}"
            );
        }
        assert!(validate_http_source_url("https://example.com/file.bin").is_ok());
        assert!(validate_http_source_url("http://[::ffff:8.8.8.8]/").is_ok());
        assert!(validate_http_source_url("https://[64:ff9b::103a:2adc]/").is_ok());
    }

    #[test]
    fn allows_public_redirects_but_rejects_private_and_downgrade_targets() {
        let source = Url::parse("https://source.example/file").expect("valid source URL");
        let public = Url::parse("https://cdn.example/file").expect("valid redirect URL");
        let private = Url::parse("https://127.0.0.1/file").expect("valid redirect URL");
        let downgrade = Url::parse("http://cdn.example/file").expect("valid redirect URL");

        assert!(redirect_target_is_safe(&source, &public));
        assert!(!redirect_target_is_safe(&source, &private));
        assert!(!redirect_target_is_safe(&source, &downgrade));
    }

    #[test]
    fn benchmark_exception_allows_only_loopback_targets() {
        assert!(!is_blocked_target(
            "127.0.0.1".parse().expect("IPv4 loopback"),
            true
        ));
        assert!(is_blocked_target(
            "10.0.0.1".parse().expect("private IPv4"),
            true
        ));
        assert!(is_blocked_target(
            "::1".parse().expect("IPv6 loopback"),
            false
        ));
        assert!(!is_blocked_target(
            "8.8.8.8".parse().expect("public IPv4"),
            false
        ));
    }

    #[test]
    fn smooth_speed_stabilizes_bursty_rates() {
        use super::smooth_speed;

        // First sample has no history, uses sample directly.
        assert_eq!(smooth_speed(None, 5_000_000), 5_000_000);

        // A sudden micro-interval 16KB blip does not crash the speed to 16KB.
        let smoothed = smooth_speed(Some(5_000_000), 16_000);
        // 0.3 * 16_000 + 0.7 * 5_000_000 = 4_800 + 3_500_000 = 3_504_800
        assert_eq!(smoothed, 3_504_800);

        // Another blip still maintains a smooth, gradual transition.
        let second = smooth_speed(Some(smoothed), 16_000);
        // 0.3 * 16_000 + 0.7 * 3_504_800 = 4_800 + 2_453_360 = 2_458_160
        assert_eq!(second, 2_458_160);

        // Burst back up to 5MB smoothly recovers.
        let recovered = smooth_speed(Some(second), 5_000_000);
        // 0.3 * 5_000_000 + 0.7 * 2_458_160 = 1_500_000 + 1_720_712 = 3_220_712
        assert_eq!(recovered, 3_220_712);
    }

    #[test]
    fn cross_origin_mirrors_do_not_receive_browser_cookies() {
        let primary = Url::parse("https://downloads.example.test/file").unwrap();
        let same_origin = Url::parse("https://downloads.example.test/mirror").unwrap();
        let other_origin = Url::parse("https://mirror.example.test/file").unwrap();
        let headers = vec![
            ("cookie".to_owned(), "session=secret".to_owned()),
            (
                "referer".to_owned(),
                "https://page.example.test/".to_owned(),
            ),
        ];

        assert_eq!(
            context_headers_for_source(&headers, &same_origin, &primary),
            headers
        );
        assert_eq!(
            context_headers_for_source(&headers, &other_origin, &primary),
            [(
                "referer".to_owned(),
                "https://page.example.test/".to_owned()
            )]
        );
    }
}
