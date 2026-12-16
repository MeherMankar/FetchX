//! Engine configuration model — shared between desktop and CLI.
//!
//! Persisted as a versioned JSON blob in the `app_config` SQLite table.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use fetchx_models::{
    FolderCategoriesConfig, PostDownloadAction, ResourcePolicy, WeeklyQueueSchedule,
};
use fetchx_storage::SqliteConfigRepository;

const CONFIG_KEY: &str = "engine_config";
const CURRENT_VERSION: u32 = 1;
const MAX_CONFIG_BYTES: usize = 65_536;

fn default_true() -> bool {
    true
}

// ── Domain model ──────────────────────────────────────────────────────────

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EngineConfig {
    pub version: u32,
    pub direct_http: DirectHttpConfig,
    pub aria2: Aria2Config,
    pub yt_dlp: YtDlpConfig,
    #[serde(default)]
    pub native_torrent: NativeTorrentConfig,
    #[serde(default)]
    pub ftp: FtpConfig,
    #[serde(default)]
    pub sftp: SftpConfig,
    #[serde(default)]
    pub metalink: MetalinkConfig,
    #[serde(default)]
    pub resource_policy: ResourcePolicy,
    #[serde(default)]
    pub weekly_queue_schedule: WeeklyQueueSchedule,
    #[serde(default)]
    pub clipboard_monitor_enabled: bool,
    #[serde(default = "default_true")]
    pub os_notifications_enabled: bool,
    #[serde(default)]
    pub default_post_download_action: PostDownloadAction,
    #[serde(default)]
    pub folder_categories: FolderCategoriesConfig,
    #[serde(default)]
    pub native_builtins: NativeBuiltinsConfig,
    /// Number of automatic retry attempts on failure before giving up.
    #[serde(default = "default_auto_retry_count")]
    pub auto_retry_count: u32,
    /// Delay in seconds before each automatic retry attempt.
    #[serde(default = "default_auto_retry_delay_seconds")]
    pub auto_retry_delay_seconds: u64,
    /// Re-queue downloads that were `Downloading` or `Recovering` when the
    /// application was last shut down.
    #[serde(default = "default_true")]
    pub resume_interrupted_on_start: bool,
    /// Verify that the downloaded file exists and has the expected size after
    /// a download completes. Advisory only — does not change download status.
    #[serde(default = "default_true")]
    pub health_check_on_complete: bool,
    /// Optional outgoing webhook fired when a download completes or fails.
    #[serde(default)]
    pub webhook: WebhookConfig,
    /// Run a virus scan on completed downloads.
    /// Uses Windows Defender on Windows, clamscan on Linux, and is skipped on macOS.
    #[serde(default)]
    pub virus_scan_on_complete: bool,
    /// Write a Mark-of-the-Web tag on completed downloads so that the OS and
    /// security tools know the file originated from the internet.
    ///
    /// On Windows this writes an NTFS Alternate Data Stream (`Zone.Identifier`).
    /// On macOS this sets the `com.apple.quarantine` extended attribute.
    /// On other platforms this is a no-op.
    #[serde(default = "default_true")]
    pub mark_of_the_web: bool,
}

fn default_auto_retry_count() -> u32 {
    3
}

fn default_auto_retry_delay_seconds() -> u64 {
    30
}

// ── Webhook config ────────────────────────────────────────────────────────────

/// Configuration for outgoing webhook notifications on download completion or failure.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct WebhookConfig {
    /// Whether the webhook is active.
    pub enabled: bool,
    /// HTTP POST target URL.
    pub url: String,
    /// Fire the webhook when a download completes.
    pub on_complete: bool,
    /// Fire the webhook when a download fails.
    pub on_fail: bool,
    /// Optional HMAC-SHA256 secret. When non-empty the POST includes an
    /// `X-FetchX-Signature: sha256=<hex>` header.
    pub secret: String,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            direct_http: DirectHttpConfig::default(),
            aria2: Aria2Config::default(),
            yt_dlp: YtDlpConfig::default(),
            native_torrent: NativeTorrentConfig::default(),
            ftp: FtpConfig::default(),
            sftp: SftpConfig::default(),
            metalink: MetalinkConfig::default(),
            resource_policy: ResourcePolicy::default(),
            weekly_queue_schedule: WeeklyQueueSchedule::default(),
            clipboard_monitor_enabled: false,
            os_notifications_enabled: true,
            default_post_download_action: PostDownloadAction::default(),
            folder_categories: FolderCategoriesConfig::default(),
            native_builtins: NativeBuiltinsConfig::default(),
            auto_retry_count: default_auto_retry_count(),
            auto_retry_delay_seconds: default_auto_retry_delay_seconds(),
            resume_interrupted_on_start: true,
            health_check_on_complete: true,
            webhook: WebhookConfig::default(),
            virus_scan_on_complete: false,
            mark_of_the_web: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct NativeBuiltinsConfig {
    pub filename_template: String,
    pub page_scraper_enabled: bool,
    pub url_resolver_enabled: bool,
}

impl Default for NativeBuiltinsConfig {
    fn default() -> Self {
        Self {
            filename_template: "{{title}}".to_owned(),
            page_scraper_enabled: true,
            url_resolver_enabled: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DirectHttpConfig {
    pub enabled: bool,
}
impl Default for DirectHttpConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Aria2Config {
    pub enabled: bool,
    pub executable_path: Option<PathBuf>,
    pub rpc_port: u16,
    /// Never returned to any UI. Stored here for supervisor startup.
    pub rpc_secret: Option<String>,
}

impl Default for Aria2Config {
    fn default() -> Self {
        Self {
            enabled: false,
            executable_path: None,
            rpc_port: 6800,
            rpc_secret: None,
        }
    }
}

impl Aria2Config {}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct YtDlpConfig {
    pub enabled: bool,
    pub executable_path: Option<PathBuf>,
    /// Download subtitle files alongside the video.
    #[serde(default)]
    pub download_subtitles: bool,
    /// Comma-separated subtitle language codes (e.g. `"en,fr"`).
    /// An empty string means "all available languages".
    #[serde(default)]
    pub subtitle_langs: String,
    #[serde(default)]
    pub embed_metadata: bool,
    #[serde(default)]
    pub embed_subtitles: bool,
    /// Comma-separated SponsorBlock categories to remove.
    #[serde(default)]
    pub sponsorblock_remove: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NativeTorrentConfig {
    pub enabled: bool,
    /// TCP listen port for incoming BitTorrent connections. Default: 6881.
    pub listen_port: u16,
    /// Working directory for the librqbit session. Must be app-writable.
    /// On Android this must be set to the app's private files directory
    /// since /data/local/tmp is not writable by the app sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_dir: Option<std::path::PathBuf>,
    /// Attempt UPnP/NAT-PMP port forwarding so the router opens the
    /// BitTorrent listen port for incoming peer connections. Default: true.
    #[serde(default = "default_true")]
    pub enable_upnp: bool,
}

impl Default for NativeTorrentConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            listen_port: 6881,
            session_dir: None,
            enable_upnp: true,
        }
    }
}

// ── FTP / FTPS config ─────────────────────────────────────────────────────────

/// Configuration for the FTP / FTPS engine.
///
/// FTP and FTPS are always-available (pure Rust, no binary dependency).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FtpConfig {
    pub enabled: bool,
    /// Use PASV (passive) mode. Default: `true`.
    pub passive_mode: bool,
}

impl Default for FtpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            passive_mode: true,
        }
    }
}

// ── SFTP config ───────────────────────────────────────────────────────────────

/// Configuration for the SFTP engine.
///
/// SFTP is always-available (russh is pure Rust, no binary dependency).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SftpConfig {
    pub enabled: bool,
}

impl Default for SftpConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

// ── Metalink config ───────────────────────────────────────────────────────────

/// Configuration for the Metalink orchestration engine.
///
/// Metalink is always-available (pure Rust, no binary dependency).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetalinkConfig {
    pub enabled: bool,
}

impl Default for MetalinkConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

// ── Validation ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ConfigError {
    #[error("unsupported configuration version {0}")]
    UnsupportedVersion(u32),
    #[error("resource policy is invalid: {0}")]
    ResourcePolicy(String),
    #[error("weekly queue schedule is invalid: {0}")]
    WeeklyQueueSchedule(String),
    #[error("native built-in plugin settings are invalid")]
    NativeBuiltins,
    #[error("configuration serialisation failed: {0}")]
    Serialization(String),
    #[error("configuration storage failed: {0}")]
    Storage(String),
}

impl EngineConfig {
    fn enforce_always_enabled_settings(&mut self) {
        self.os_notifications_enabled = true;
        self.metalink.enabled = true;
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != CURRENT_VERSION {
            return Err(ConfigError::UnsupportedVersion(self.version));
        }
        self.resource_policy
            .validate()
            .map_err(|error| ConfigError::ResourcePolicy(error.to_string()))?;
        self.weekly_queue_schedule
            .validate()
            .map_err(|error| ConfigError::WeeklyQueueSchedule(error.to_string()))?;
        if self.native_builtins.filename_template.len() > 512 {
            return Err(ConfigError::NativeBuiltins);
        }
        Ok(())
    }
}

// ── Persistence service ──────────────────────────────────────────────────

#[derive(Clone)]
pub struct ConfigService {
    repo: SqliteConfigRepository,
}

impl ConfigService {
    pub fn new(repo: SqliteConfigRepository) -> Self {
        Self { repo }
    }

    pub async fn load(&self) -> Result<EngineConfig, ConfigError> {
        let raw = self
            .repo
            .get(CONFIG_KEY)
            .await
            .map_err(|e| ConfigError::Storage(e.to_string()))?;
        let Some(json) = raw else {
            return Ok(EngineConfig::default());
        };
        if json.len() > MAX_CONFIG_BYTES {
            tracing::warn!("stored engine config exceeds size limit; using defaults");
            return Ok(EngineConfig::default());
        }
        match serde_json::from_str::<EngineConfig>(&json) {
            Ok(mut cfg) => {
                if cfg.version > CURRENT_VERSION {
                    return Err(ConfigError::UnsupportedVersion(cfg.version));
                }
                cfg.enforce_always_enabled_settings();
                Ok(cfg)
            }
            Err(err) => {
                tracing::warn!(%err, "engine config JSON is corrupt; using defaults");
                Ok(EngineConfig::default())
            }
        }
    }

    /// Persist startup defaults only when no engine configuration exists yet.
    /// Existing user choices are never overwritten by newly installed bundles.
    pub async fn initialize_if_missing(&self, defaults: &EngineConfig) -> Result<(), ConfigError> {
        if self
            .repo
            .get(CONFIG_KEY)
            .await
            .map_err(|error| ConfigError::Storage(error.to_string()))?
            .is_none()
        {
            self.save(defaults).await?;
        }
        Ok(())
    }

    pub async fn save(&self, config: &EngineConfig) -> Result<(), ConfigError> {
        let mut config = config.clone();
        config.enforce_always_enabled_settings();
        config.validate()?;
        let json = serde_json::to_string(&config)
            .map_err(|e| ConfigError::Serialization(e.to_string()))?;
        self.repo
            .set(CONFIG_KEY, &json)
            .await
            .map_err(|e| ConfigError::Storage(e.to_string()))
    }

    pub async fn reset(&self) -> Result<EngineConfig, ConfigError> {
        let defaults = EngineConfig::default();
        self.save(&defaults).await?;
        Ok(defaults)
    }
}

#[cfg(test)]
mod tests {
    use fetchx_storage::Database;

    use super::{ConfigError, ConfigService};

    async fn service() -> ConfigService {
        let database = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory database should initialize");
        ConfigService::new(database.config())
    }

    #[tokio::test]
    async fn defaults_persist_and_reset() {
        let service = service().await;
        let defaults = service.load().await.expect("defaults should load");
        assert_eq!(defaults.version, 1);
        assert!(!defaults.aria2.enabled);
        assert!(!defaults.yt_dlp.enabled);
        assert!(defaults.native_torrent.enabled);
        assert_eq!(defaults.native_builtins.filename_template, "{{title}}");
        assert!(defaults.native_builtins.page_scraper_enabled);
        assert!(defaults.native_builtins.url_resolver_enabled);

        let mut changed = defaults;
        changed.aria2.enabled = true;
        service.save(&changed).await.expect("config should save");
        service.reset().await.expect("reset should save defaults");
        assert!(
            !service
                .load()
                .await
                .expect("reset config loads")
                .aria2
                .enabled
        );
        assert!(
            service
                .load()
                .await
                .expect("reset config loads")
                .native_torrent
                .enabled
        );
    }

    #[tokio::test]
    async fn always_enabled_settings_are_enforced_for_existing_configs() {
        let database = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory database should initialize");
        let repo = database.config();
        let service = ConfigService::new(repo.clone());
        let legacy_config = super::EngineConfig {
            os_notifications_enabled: false,
            metalink: super::MetalinkConfig { enabled: false },
            ..Default::default()
        };
        let json = serde_json::to_string(&legacy_config).expect("legacy config should serialize");
        repo.set(super::CONFIG_KEY, &json)
            .await
            .expect("legacy config should be stored");

        let mut loaded = service.load().await.expect("legacy config should load");
        assert!(loaded.os_notifications_enabled);
        assert!(loaded.metalink.enabled);

        loaded.os_notifications_enabled = false;
        loaded.metalink.enabled = false;
        service.save(&loaded).await.expect("config should save");
        let stored = repo
            .get(super::CONFIG_KEY)
            .await
            .expect("stored config should be readable")
            .expect("config should remain stored");
        let stored: super::EngineConfig =
            serde_json::from_str(&stored).expect("stored config should parse");
        assert!(stored.os_notifications_enabled);
        assert!(stored.metalink.enabled);
    }

    #[test]
    fn older_engine_config_receives_native_builtin_defaults() {
        let legacy = r#"{
            "version": 1,
            "direct_http": {"enabled": true},
            "aria2": {
                "enabled": false,
                "executable_path": null,
                "rpc_port": 6800,
                "rpc_secret": null
            },
            "yt_dlp": {"enabled": false, "executable_path": null}
        }"#;

        let config: super::EngineConfig =
            serde_json::from_str(legacy).expect("older config should remain readable");
        assert_eq!(config.native_builtins.filename_template, "{{title}}");
        assert!(config.native_builtins.page_scraper_enabled);
        assert!(config.native_builtins.url_resolver_enabled);
    }

    #[tokio::test]
    async fn resource_policy_survives_configuration_restart() {
        let service = service().await;
        let mut config = service.load().await.expect("defaults should load");
        config.resource_policy =
            fetchx_models::ResourcePolicy::for_profile(fetchx_models::ResourceProfile::Night);
        config.weekly_queue_schedule = fetchx_models::WeeklyQueueSchedule {
            enabled: true,
            weekdays: [true, false, true, false, true, false, true],
            start_minute: 19 * 60,
            end_minute: 23 * 60,
        };
        service
            .save(&config)
            .await
            .expect("resource profile should persist");
        assert_eq!(
            service
                .load()
                .await
                .expect("resource profile should load")
                .resource_policy,
            config.resource_policy
        );
        assert_eq!(
            service
                .load()
                .await
                .expect("weekly schedule should load")
                .weekly_queue_schedule,
            config.weekly_queue_schedule
        );
    }

    #[tokio::test]
    async fn corrupt_configuration_falls_back_but_future_version_fails() {
        let service = service().await;
        service
            .repo
            .set(super::CONFIG_KEY, "not valid JSON")
            .await
            .expect("corrupt value should be storable");
        assert_eq!(
            service
                .load()
                .await
                .expect("corrupt config falls back")
                .version,
            1
        );

        let future = r#"{"version":99,"direct_http":{"enabled":true},"aria2":{"enabled":false,"executable_path":null,"rpc_port":6800,"rpc_secret":null},"yt_dlp":{"enabled":false,"executable_path":null}}"#;
        service
            .repo
            .set(super::CONFIG_KEY, future)
            .await
            .expect("future config should be storable");
        assert!(matches!(
            service.load().await,
            Err(ConfigError::UnsupportedVersion(99))
        ));
    }
}
