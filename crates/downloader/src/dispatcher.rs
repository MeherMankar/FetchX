use std::sync::Arc;
use std::time::Duration;

use fetchx_models::{DownloadId, DownloadItem, EngineKind, HttpCredentials};
use fetchx_storage::DownloadRepository;
use reqwest::{Method, Url, header::CONTENT_TYPE};
use tokio::sync::watch;

use crate::{
    DirectHttpEngine, DownloadEngine, DownloadEngineError, Ed2kEngine, FtpEngine, HlsEngine,
    HttpOriginCooldowns, ManagedDownloadControl, ManagedDownloadEngine, MetalinkEngine,
    NativeTorrentEngine, SftpEngine, YtDlpEngine, YtDlpFormat,
    http::{SafeHttpRequestConfig, send_safe_http_request},
    is_hls_url,
};

/// Routes work to the selected backend without moving engine selection into the queue.
pub struct EngineDispatcher<R> {
    repository: R,
    direct_http: Arc<DirectHttpEngine<R>>,
    yt_dlp: Option<Arc<YtDlpEngine<R>>>,
    hls: Option<Arc<HlsEngine<R>>>,
    native_torrent: Option<Arc<NativeTorrentEngine<R>>>,
    ftp: Option<Arc<FtpEngine<R>>>,
    sftp: Option<Arc<SftpEngine<R>>>,
    metalink: Option<Arc<MetalinkEngine<R>>>,
    ed2k: Option<Arc<Ed2kEngine<R>>>,
    origin_cooldowns: Arc<HttpOriginCooldowns>,
}

impl<R> EngineDispatcher<R>
where
    R: DownloadRepository + Clone,
{
    pub fn new(repository: R, direct_http: Arc<DirectHttpEngine<R>>) -> Self {
        Self {
            repository,
            direct_http,
            yt_dlp: None,
            hls: None,
            native_torrent: None,
            ftp: None,
            sftp: None,
            metalink: None,
            ed2k: None,
            origin_cooldowns: Arc::new(HttpOriginCooldowns::new()),
        }
    }

    pub fn with_origin_cooldowns(mut self, cooldowns: Arc<HttpOriginCooldowns>) -> Self {
        self.origin_cooldowns = cooldowns;
        self
    }

    pub fn provide_http_credentials_for_retry(
        &self,
        id: DownloadId,
        credentials: HttpCredentials,
    ) -> Result<(), DownloadEngineError> {
        self.direct_http
            .provide_credentials_for_retry(id, credentials)
    }

    pub fn clear_http_credentials_for_retry(
        &self,
        id: DownloadId,
    ) -> Result<(), DownloadEngineError> {
        self.direct_http.clear_credentials_for_retry(id)
    }

    pub fn with_yt_dlp(mut self, engine: Arc<YtDlpEngine<R>>) -> Self {
        self.yt_dlp = Some(engine);
        self
    }

    pub async fn discover_ytdlp_formats(
        &self,
        url: &str,
    ) -> Result<Vec<YtDlpFormat>, DownloadEngineError> {
        let engine = self
            .yt_dlp
            .as_ref()
            .ok_or(DownloadEngineError::EngineNotAvailable)?;
        engine.discover_formats(url).await.map_err(Into::into)
    }

    pub async fn reconcile_startup_publication(
        &self,
        id: DownloadId,
    ) -> Result<Option<DownloadItem>, DownloadEngineError> {
        let item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        match item.source().engine() {
            EngineKind::DirectHttp => {
                if let Some(completed) = self
                    .direct_http
                    .reconcile_startup_finalization(&item)
                    .await?
                {
                    return Ok(Some(completed));
                }
                match &self.hls {
                    Some(engine) => engine.reconcile_startup_publication(&item).await,
                    None => Ok(None),
                }
            }
            EngineKind::Hls => match &self.hls {
                Some(engine) => engine.reconcile_startup_publication(&item).await,
                None => Ok(None),
            },
            _ => Ok(None),
        }
    }

    pub fn with_hls(mut self, engine: Arc<HlsEngine<R>>) -> Self {
        self.hls = Some(engine);
        self
    }

    pub fn with_native_torrent(mut self, engine: Arc<NativeTorrentEngine<R>>) -> Self {
        self.native_torrent = Some(engine);
        self
    }

    pub fn with_ftp(mut self, engine: Arc<FtpEngine<R>>) -> Self {
        self.ftp = Some(engine);
        self
    }

    pub fn with_sftp(mut self, engine: Arc<SftpEngine<R>>) -> Self {
        self.sftp = Some(engine);
        self
    }

    pub fn with_metalink(mut self, engine: Arc<MetalinkEngine<R>>) -> Self {
        self.metalink = Some(engine);
        self
    }

    pub fn with_ed2k(mut self, engine: Arc<Ed2kEngine<R>>) -> Self {
        self.ed2k = Some(engine);
        self
    }

    async fn engine_for(&self, id: DownloadId) -> Result<EngineKind, DownloadEngineError> {
        self.repository
            .get(id)
            .await?
            .map(|item| item.source().engine())
            .ok_or(DownloadEngineError::NotFound(id))
    }

    async fn selected_engine_for(
        &self,
        id: DownloadId,
        cancellation: &mut watch::Receiver<bool>,
        mut pause: Option<&mut watch::Receiver<bool>>,
    ) -> Result<EngineKind, DownloadEngineError> {
        let item = self
            .repository
            .get(id)
            .await?
            .ok_or(DownloadEngineError::NotFound(id))?;
        let source = item.source();
        if source.engine() == EngineKind::Hls
            || (source.engine() == EngineKind::DirectHttp && is_hls_url(source.url()))
        {
            return Ok(EngineKind::Hls);
        }
        if source.engine() == EngineKind::DirectHttp && is_dash_url(source.url()) {
            return Ok(EngineKind::YtDlp);
        }
        if source.engine() != EngineKind::DirectHttp {
            return Ok(source.engine());
        }

        let Ok(url) = Url::parse(source.url()) else {
            return Ok(EngineKind::DirectHttp);
        };
        while let Some(delay) = self.origin_cooldowns.remaining(&url) {
            if *cancellation.borrow() {
                return Err(DownloadEngineError::Cancelled);
            }
            if pause.as_deref().is_some_and(|receiver| *receiver.borrow()) {
                return Err(DownloadEngineError::Paused);
            }
            let sleep = tokio::time::sleep(delay);
            tokio::pin!(sleep);
            if let Some(pause) = pause.as_deref_mut() {
                tokio::select! {
                    _ = &mut sleep => {}
                    changed = cancellation.changed() => {
                        if changed.is_err() || *cancellation.borrow() {
                            return Err(DownloadEngineError::Cancelled);
                        }
                    }
                    changed = pause.changed() => {
                        if changed.is_err() || *pause.borrow() {
                            return Err(DownloadEngineError::Paused);
                        }
                    }
                }
            } else {
                tokio::select! {
                    _ = &mut sleep => {}
                    changed = cancellation.changed() => {
                        if changed.is_err() || *cancellation.borrow() {
                            return Err(DownloadEngineError::Cancelled);
                        }
                    }
                }
            }
        }
        let timeout = Duration::from_secs(5);
        let config = SafeHttpRequestConfig {
            connect_timeout: timeout,
            read_timeout: timeout,
            request_timeout: Some(timeout),
            user_agent: None,
            proxy_url: None,
            allow_loopback_fixture: cfg!(any(
                test,
                feature = "phase28-benchmark-local-http",
                feature = "phase30-queue-fault-injection",
                feature = "phase30-android-test-local-http"
            )),
        };
        let response = send_safe_http_request(Method::HEAD, &url, &config, |_| Vec::new()).await;
        let is_hls = response.is_ok_and(|(response, final_url)| {
            self.origin_cooldowns.record_response(&final_url, &response);
            response.status().is_success()
                && response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(is_hls_content_type)
        });
        if is_hls {
            Ok(EngineKind::Hls)
        } else {
            Ok(EngineKind::DirectHttp)
        }
    }
}

/// Returns whether an HTTP(S) URL points to a DASH MPD manifest.
pub fn is_dash_url(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https") && url.path().to_ascii_lowercase().ends_with(".mpd")
}

fn is_hls_content_type(content_type: &str) -> bool {
    matches!(
        content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "application/x-mpegurl" | "application/vnd.apple.mpegurl"
    )
}

impl<R> DownloadEngine for EngineDispatcher<R>
where
    R: DownloadRepository + Clone + 'static,
{
    async fn download(
        &self,
        id: DownloadId,
        mut cancellation: watch::Receiver<bool>,
    ) -> Result<DownloadItem, DownloadEngineError> {
        match self
            .selected_engine_for(id, &mut cancellation, None)
            .await?
        {
            EngineKind::DirectHttp => Box::pin(self.direct_http.download(id, cancellation)).await,
            EngineKind::Aria2 => Err(DownloadEngineError::LegacyAria2Unavailable),
            EngineKind::YtDlp => match &self.yt_dlp {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Hls => match &self.hls {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::NativeTorrent => match &self.native_torrent {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Ftp | EngineKind::Ftps => match &self.ftp {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Sftp => match &self.sftp {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Metalink => match &self.metalink {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Ed2k => match &self.ed2k {
                Some(engine) => Box::pin(engine.download(id, cancellation)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
        }
    }
}

impl<R> ManagedDownloadEngine for EngineDispatcher<R>
where
    R: DownloadRepository + Clone + 'static,
{
    async fn download_managed(
        &self,
        id: DownloadId,
        mut control: ManagedDownloadControl,
    ) -> Result<DownloadItem, DownloadEngineError> {
        match self
            .selected_engine_for(id, &mut control.cancellation, Some(&mut control.pause))
            .await?
        {
            EngineKind::DirectHttp => {
                Box::pin(self.direct_http.download_managed(id, control)).await
            }
            EngineKind::Aria2 => Err(DownloadEngineError::LegacyAria2Unavailable),
            EngineKind::YtDlp => match &self.yt_dlp {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Hls => match &self.hls {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::NativeTorrent => match &self.native_torrent {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Ftp | EngineKind::Ftps => match &self.ftp {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Sftp => match &self.sftp {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Metalink => match &self.metalink {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
            EngineKind::Ed2k => match &self.ed2k {
                Some(engine) => Box::pin(engine.download_managed(id, control)).await,
                None => Err(DownloadEngineError::EngineNotAvailable),
            },
        }
    }

    fn supports_active_pause(&self, engine: EngineKind) -> bool {
        match engine {
            EngineKind::YtDlp => self
                .yt_dlp
                .as_ref()
                .is_some_and(|engine| engine.supports_active_pause(EngineKind::YtDlp)),
            EngineKind::Aria2 => false,
            EngineKind::DirectHttp
            | EngineKind::Hls
            | EngineKind::NativeTorrent
            | EngineKind::Ftp
            | EngineKind::Ftps
            | EngineKind::Sftp
            | EngineKind::Metalink
            | EngineKind::Ed2k => true,
        }
    }

    fn supports_active_pause_for(&self, item: &DownloadItem) -> bool {
        if item.source().engine() == EngineKind::DirectHttp && is_dash_url(item.source().url()) {
            return self.supports_active_pause(EngineKind::YtDlp);
        }
        self.supports_active_pause(item.source().engine())
    }

    #[allow(clippy::manual_async_fn)]
    fn cancel_inactive(
        &self,
        id: DownloadId,
    ) -> impl std::future::Future<Output = Result<(), DownloadEngineError>> + Send {
        async move {
            match self.engine_for(id).await? {
                EngineKind::NativeTorrent => match &self.native_torrent {
                    Some(engine) => engine.cancel_inactive(id).await,
                    None => Ok(()),
                },
                EngineKind::DirectHttp
                | EngineKind::Aria2
                | EngineKind::YtDlp
                | EngineKind::Hls
                | EngineKind::Ftp
                | EngineKind::Ftps
                | EngineKind::Sftp
                | EngineKind::Metalink
                | EngineKind::Ed2k => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error,
        ffi::OsString,
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use fetchx_models::{
        DownloadId, DownloadItem, DownloadSource, DownloadStatus, EngineKind, FileName, Timestamp,
    };
    use fetchx_storage::{Database, DownloadRepository};
    use tokio::sync::{mpsc, watch};

    use super::EngineDispatcher;
    use crate::{
        DirectHttpEngine, DownloadEngine, DownloadEngineError, ManagedDownloadControl,
        ManagedDownloadEngine, SftpEngine, YtDlpConfig, YtDlpEngine, YtDlpError, YtDlpProcessExit,
        YtDlpProcessRunner, YtDlpRunnerEvent, YtDlpRunnerFuture, is_dash_url,
    };

    #[test]
    fn is_dash_url_matches_manifest_paths_without_matching_query_values() {
        assert!(is_dash_url("https://cdn.example/stream.mpd"));
        assert!(is_dash_url("https://cdn.example/stream.MPD?token=redacted"));
        assert!(!is_dash_url("https://cdn.example/video.mp4?next=.mpd"));
        assert!(!is_dash_url("https://cdn.example/stream.mpd/segment.m4s"));
        assert!(!is_dash_url("ftp://cdn.example/stream.mpd"));
        assert!(!is_dash_url("not a URL"));
    }

    struct CountingRunner(Arc<AtomicUsize>);

    impl YtDlpProcessRunner for CountingRunner {
        fn validate_version<'a>(
            &'a self,
            _executable: &'a Path,
            _timeout: Duration,
        ) -> YtDlpRunnerFuture<'a, Result<String, YtDlpError>> {
            Box::pin(async { Ok("test-version".to_owned()) })
        }

        fn run<'a>(
            &'a self,
            _executable: &'a Path,
            _arguments: &'a [OsString],
            _stop: watch::Receiver<bool>,
            _events: mpsc::Sender<YtDlpRunnerEvent>,
        ) -> YtDlpRunnerFuture<'a, Result<YtDlpProcessExit, YtDlpError>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                Ok(YtDlpProcessExit {
                    success: true,
                    code: Some(0),
                })
            })
        }
    }

    fn item(engine: EngineKind, url: &str) -> Result<DownloadItem, Box<dyn Error>> {
        Ok(DownloadItem::new(
            DownloadId::new(),
            DownloadSource::new(url, engine)?,
            FileName::new("file.bin")?,
            PathBuf::from("file.bin"),
            Timestamp::now()?,
        ))
    }

    #[tokio::test]
    async fn dispatcher_routes_by_persisted_engine_kind() -> Result<(), Box<dyn Error>> {
        let database = Database::connect("sqlite::memory:").await?;
        let repository = database.downloads();
        let direct_item = item(EngineKind::DirectHttp, "not-a-url")?;
        let direct_id = direct_item.id();
        let aria2_item = item(EngineKind::Aria2, "https://example.test/file")?;
        let aria2_id = aria2_item.id();
        let unsupported_item = item(EngineKind::YtDlp, "https://example.test/video")?;
        let unsupported_id = unsupported_item.id();
        let dash_item = item(
            EngineKind::DirectHttp,
            "https://example.test/stream.mpd?token=redacted",
        )?;
        let dash_id = dash_item.id();
        for download in [&direct_item, &aria2_item, &unsupported_item, &dash_item] {
            repository.create(download).await?;
        }
        let direct = Arc::new(DirectHttpEngine::new(repository.clone())?);
        let dispatcher = EngineDispatcher::new(repository.clone(), direct);

        assert_eq!(dispatcher.engine_for(aria2_id).await?, EngineKind::Aria2);
        let (_cancel_sender, cancellation) = watch::channel(false);
        assert!(matches!(
            dispatcher.download(aria2_id, cancellation).await,
            Err(DownloadEngineError::LegacyAria2Unavailable)
        ));
        assert_eq!(
            repository.get(aria2_id).await?.unwrap().status(),
            DownloadStatus::Queued
        );
        assert!(!dispatcher.supports_active_pause_for(&dash_item));
        assert!(dispatcher.supports_active_pause_for(&direct_item));
        let (_cancel_sender, cancellation) = watch::channel(false);
        let (_pause_sender, pause) = watch::channel(false);
        let (_limit_sender, connection_limit) = watch::channel(1);
        assert!(matches!(
            dispatcher
                .download_managed(
                    direct_id,
                    ManagedDownloadControl {
                        cancellation,
                        pause,
                        connection_limit,
                        resource_demand: None,
                        bandwidth: crate::BandwidthControl::default(),
                    },
                )
                .await,
            Err(DownloadEngineError::InvalidUrl)
        ));
        assert_eq!(
            repository
                .get(direct_id)
                .await?
                .ok_or("missing direct item")?
                .status(),
            DownloadStatus::Failed
        );

        let (_cancel_sender, cancellation) = watch::channel(false);
        assert!(matches!(
            dispatcher.download(unsupported_id, cancellation).await,
            Err(DownloadEngineError::EngineNotAvailable)
        ));
        let (_cancel_sender, cancellation) = watch::channel(false);
        assert!(matches!(
            dispatcher.download(dash_id, cancellation).await,
            Err(DownloadEngineError::EngineNotAvailable)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn dispatcher_routes_sftp_to_the_configured_engine() -> Result<(), Box<dyn Error>> {
        let database = Database::connect("sqlite::memory:").await?;
        let repository = database.downloads();

        let base =
            std::env::temp_dir().join(format!("fetchx-sftp-dispatcher-test-{}", DownloadId::new()));
        tokio::fs::create_dir_all(&base).await?;

        let sftp_item = DownloadItem::new(
            DownloadId::new(),
            DownloadSource::new("sftp://unknown.test/file.bin", EngineKind::Sftp)?,
            FileName::new("file.bin")?,
            base.join("file.bin"),
            Timestamp::now()?,
        );
        let sftp_id = sftp_item.id();
        repository.create(&sftp_item).await?;

        let direct = Arc::new(DirectHttpEngine::new(repository.clone())?);
        let sftp = Arc::new(SftpEngine::new(repository.clone()));
        let dispatcher = EngineDispatcher::new(repository.clone(), direct).with_sftp(sftp);

        let (_cancel_sender, cancellation) = watch::channel(false);
        let result = dispatcher.download(sftp_id, cancellation).await;
        // Routing reached the SFTP engine, which rejects unknown hosts — an
        // unwired engine would have returned EngineNotAvailable instead.
        assert!(
            matches!(result, Err(DownloadEngineError::SftpUnknownHostKey { ref host }) if host == "unknown.test"),
            "expected SftpUnknownHostKey from the routed SFTP engine, got: {:?}",
            result
        );

        tokio::fs::remove_dir_all(base).await?;
        Ok(())
    }

    #[tokio::test]
    async fn dispatcher_invokes_configured_ytdlp_runner_without_system_install()
    -> Result<(), Box<dyn Error>> {
        let database = Database::connect("sqlite::memory:").await?;
        let repository = database.downloads();
        let base =
            std::env::temp_dir().join(format!("fetchx-dispatcher-test-{}", DownloadId::new()));
        tokio::fs::create_dir_all(&base).await?;
        let video = DownloadItem::new(
            DownloadId::new(),
            DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?,
            FileName::new("video.webm")?,
            base.join("video.webm"),
            Timestamp::now()?,
        );
        let id = video.id();
        repository.create(&video).await?;
        let direct = Arc::new(DirectHttpEngine::new(repository.clone())?);
        let run_count = Arc::new(AtomicUsize::new(0));
        let yt_dlp = Arc::new(
            YtDlpEngine::initialize_with_runner(
                repository.clone(),
                YtDlpConfig::new().with_executable(std::env::current_exe()?),
                Arc::new(CountingRunner(Arc::clone(&run_count))),
            )
            .await?,
        );
        let dispatcher = EngineDispatcher::new(repository.clone(), direct).with_yt_dlp(yt_dlp);
        let (_cancel_sender, cancellation) = watch::channel(false);

        assert!(matches!(
            dispatcher.download(id, cancellation).await,
            Err(DownloadEngineError::YtDlp(YtDlpError::OutputUnavailable))
        ));
        assert_eq!(run_count.load(Ordering::SeqCst), 1);
        assert_eq!(
            repository
                .get(id)
                .await?
                .ok_or("missing dispatched item")?
                .status(),
            DownloadStatus::Failed
        );
        tokio::fs::remove_dir_all(base).await?;
        Ok(())
    }

    #[tokio::test]
    async fn dispatcher_routes_direct_dash_manifest_to_configured_ytdlp_runner()
    -> Result<(), Box<dyn Error>> {
        let database = Database::connect("sqlite::memory:").await?;
        let repository = database.downloads();
        let base =
            std::env::temp_dir().join(format!("fetchx-dispatcher-dash-test-{}", DownloadId::new()));
        tokio::fs::create_dir_all(&base).await?;
        let dash = DownloadItem::new(
            DownloadId::new(),
            DownloadSource::new(
                "https://example.test/stream.mpd?token=redacted",
                EngineKind::DirectHttp,
            )?,
            FileName::new("stream.mp4")?,
            base.join("stream.mp4"),
            Timestamp::now()?,
        );
        let id = dash.id();
        repository.create(&dash).await?;

        let direct = Arc::new(DirectHttpEngine::new(repository.clone())?);
        let run_count = Arc::new(AtomicUsize::new(0));
        let yt_dlp = Arc::new(
            YtDlpEngine::initialize_with_runner(
                repository.clone(),
                YtDlpConfig::new().with_executable(std::env::current_exe()?),
                Arc::new(CountingRunner(Arc::clone(&run_count))),
            )
            .await?,
        );
        let dispatcher = EngineDispatcher::new(repository.clone(), direct).with_yt_dlp(yt_dlp);
        let (_cancel_sender, cancellation) = watch::channel(false);

        assert!(matches!(
            dispatcher.download(id, cancellation).await,
            Err(DownloadEngineError::YtDlp(YtDlpError::OutputUnavailable))
        ));
        assert_eq!(run_count.load(Ordering::SeqCst), 1);
        assert_eq!(
            repository
                .get(id)
                .await?
                .ok_or("missing DASH item")?
                .status(),
            DownloadStatus::Failed
        );
        tokio::fs::remove_dir_all(base).await?;
        Ok(())
    }
}
