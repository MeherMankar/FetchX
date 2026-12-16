use std::sync::atomic::{AtomicU64, Ordering};
use std::{error::Error, path::Path, path::PathBuf, time::Duration};

use fetchx_models::{
    DownloadError, DownloadErrorCode, DownloadId, DownloadItem, DownloadPriority, DownloadProgress,
    DownloadSchedule, DownloadSource, DownloadStatus, EngineKind, FileName, Timestamp, TorrentFile,
    TorrentMetadata, YtDlpAudioFormat,
};

use crate::{
    Database, DownloadRepository, StorageError, TorrentMetadataRepository, TorrentMetadataRow,
    TorrentSeedState, TorrentSourceType,
};

static TEMP_DATABASE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

async fn close_database(database: Database) {
    let pool = database.pool().clone();
    drop(database);
    pool.close().await;
}

async fn remove_database_file(path: &Path) -> std::io::Result<()> {
    let mut attempts = 0;
    loop {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(error) if cfg!(windows) && error.raw_os_error() == Some(32) && attempts < 20 => {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

fn item(id: DownloadId, with_error: bool) -> Result<DownloadItem, Box<dyn Error>> {
    let source = DownloadSource::new("https://example.test/archive.zip", EngineKind::DirectHttp)?;
    let filename = FileName::new("archive.zip")?;
    let progress = DownloadProgress::new(1536, Some(4096), Some(512), Some(5))?;
    let error = with_error
        .then(|| DownloadError::new(DownloadErrorCode::Engine, "engine stopped"))
        .transpose()?;

    Ok(DownloadItem::from_parts(
        id,
        source,
        filename,
        PathBuf::from("downloads/archive.zip"),
        DownloadStatus::Paused,
        DownloadPriority::High,
        progress,
        Timestamp::from_unix_millis(1_725_000_000_123),
        Timestamp::from_unix_millis(1_725_000_000_456),
        error,
    )?)
}

#[tokio::test]
async fn connect_runs_migrations_and_migrate_is_idempotent() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    database.migrate().await?;

    let table_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'downloads'",
    )
    .fetch_one(database.pool())
    .await?;
    assert_eq!(table_count, 1);

    let migration_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await?;
    assert_eq!(migration_count, Database::migration_count() as i64);
    let latest_migration: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await?;
    assert_eq!(latest_migration, crate::CURRENT_SCHEMA_VERSION);

    Ok(())
}

#[tokio::test]
async fn connect_path_preserves_special_path_characters() -> Result<(), Box<dyn Error>> {
    let special_characters = if cfg!(windows) { "# %20" } else { "? # %20" };
    let path = std::env::temp_dir().join(format!(
        "FetchX-path-{}-{}.db",
        std::process::id(),
        special_characters
    ));
    let database = Database::connect_path(&path).await?;
    assert!(database.downloads().list().await?.is_empty());
    close_database(database).await;
    remove_database_file(&path).await?;
    Ok(())
}

#[tokio::test]
async fn repository_round_trips_and_performs_crud() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();

    let first = item(DownloadId::new(), true)?;
    let second = item(DownloadId::new(), false)?;
    repository.create(&first).await?;
    repository.create(&second).await?;

    let retrieved = repository
        .get(first.id())
        .await?
        .ok_or("created download was not found")?;
    assert_eq!(retrieved, first);
    assert_eq!(
        retrieved.error().map(DownloadError::code),
        Some(DownloadErrorCode::Engine)
    );
    assert_eq!(
        retrieved.error().map(DownloadError::message),
        Some("engine stopped")
    );
    assert_eq!(retrieved.progress().downloaded_bytes(), 1536);
    assert_eq!(retrieved.progress().total_bytes(), Some(4096));
    assert_eq!(retrieved.progress().speed_bytes_per_second(), Some(512));
    assert_eq!(retrieved.progress().estimated_remaining_seconds(), Some(5));
    assert_eq!(retrieved.created_at().as_unix_millis(), 1_725_000_000_123);
    assert_eq!(retrieved.updated_at().as_unix_millis(), 1_725_000_000_456);
    assert_eq!(retrieved.id(), first.id());

    let listed = repository.list().await?;
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|download| download == &first));
    assert!(listed.iter().any(|download| download == &second));

    let updated = DownloadItem::from_parts(
        first.id(),
        DownloadSource::new("https://example.test/archive.zip", EngineKind::Aria2)?,
        FileName::new("renamed.zip")?,
        PathBuf::from("downloads/renamed.zip"),
        DownloadStatus::Completed,
        DownloadPriority::Low,
        DownloadProgress::new(4096, Some(4096), None, Some(0))?,
        first.created_at(),
        Timestamp::from_unix_millis(1_725_000_001_000),
        None,
    )?;
    repository.update(&updated).await?;
    assert_eq!(repository.get(first.id()).await?, Some(updated));

    assert!(repository.delete(second.id()).await?);
    assert!(!repository.delete(second.id()).await?);
    assert_eq!(repository.get(second.id()).await?, None);
    assert_eq!(repository.list().await?.len(), 1);

    Ok(())
}

#[tokio::test]
async fn repository_persists_selected_ytdlp_format() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let mut download = DownloadItem::new(
        id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?
            .with_yt_dlp_format("137")?,
        FileName::new("video.mp4")?,
        PathBuf::from("downloads/video.mp4"),
        Timestamp::now()?,
    );
    repository.create(&download).await?;
    assert_eq!(
        repository
            .get(id)
            .await?
            .ok_or("selected-format download was not found")?
            .source()
            .yt_dlp_format(),
        Some("137")
    );

    let now = Timestamp::now()?;
    download.set_priority_at(DownloadPriority::High, now)?;
    repository.update(&download).await?;
    assert_eq!(
        repository
            .get(id)
            .await?
            .ok_or("updated selected-format download was not found")?
            .source()
            .yt_dlp_format(),
        Some("137")
    );
    Ok(())
}

#[tokio::test]
async fn repository_persists_merged_ytdlp_format_selector() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let download = DownloadItem::new(
        id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?
            .with_yt_dlp_format("160+bestaudio/160")?,
        FileName::new("video.mp4")?,
        PathBuf::from("downloads/video.mp4"),
        Timestamp::now()?,
    );

    repository.create(&download).await?;
    assert_eq!(
        repository
            .get(id)
            .await?
            .ok_or("merged-format download was not found")?
            .source()
            .yt_dlp_format(),
        Some("160+bestaudio/160")
    );
    Ok(())
}

#[tokio::test]
async fn repository_persists_ytdlp_audio_format_on_create_and_update() -> Result<(), Box<dyn Error>>
{
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let mut download = DownloadItem::new(
        id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?
            .with_yt_dlp_audio_format(YtDlpAudioFormat::M4a)?,
        FileName::new("audio.m4a")?,
        PathBuf::from("downloads/audio.m4a"),
        Timestamp::now()?,
    );

    repository.create(&download).await?;
    assert_eq!(
        repository
            .get(id)
            .await?
            .expect("audio download exists")
            .source()
            .yt_dlp_audio_format(),
        Some(YtDlpAudioFormat::M4a)
    );

    download.set_priority_at(DownloadPriority::High, Timestamp::now()?)?;
    repository.update(&download).await?;
    assert_eq!(
        repository
            .get(id)
            .await?
            .expect("updated audio download exists")
            .source()
            .yt_dlp_audio_format(),
        Some(YtDlpAudioFormat::M4a)
    );

    let error = sqlx::query("UPDATE downloads SET yt_dlp_audio_format = ? WHERE id = ?")
        .bind("flac")
        .bind(id.to_string())
        .execute(database.pool())
        .await
        .expect_err("SQLite must reject audio formats outside the supported allowlist");
    assert!(error.to_string().contains("CHECK constraint failed"));

    for (column, value) in [("engine_kind", "direct_http"), ("yt_dlp_format", "137")] {
        let query = format!("UPDATE downloads SET {column} = ? WHERE id = ?");
        let error = sqlx::query(&query)
            .bind(value)
            .bind(id.to_string())
            .execute(database.pool())
            .await
            .expect_err("SQLite must reject incompatible yt-dlp audio source state");
        assert!(error.to_string().contains("CHECK constraint failed"));
    }
    Ok(())
}

#[tokio::test]
async fn repository_persists_ytdlp_subtitle_options_across_updates() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let mut download = DownloadItem::new(
        id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?
            .with_yt_dlp_subtitle_options(Some(true), Some("en,fr".to_owned()))?,
        FileName::new("video.mp4")?,
        PathBuf::from("downloads/video.mp4"),
        Timestamp::now()?,
    );

    repository.create(&download).await?;
    let created = repository
        .get(id)
        .await?
        .expect("subtitle-enabled download exists");
    assert_eq!(created.source().download_subtitles(), Some(true));
    assert_eq!(created.source().subtitle_langs(), Some("en,fr"));

    download.set_priority_at(DownloadPriority::High, Timestamp::now()?)?;
    repository.update(&download).await?;
    assert!(
        repository
            .update_if_status_current(&download, DownloadStatus::Queued)
            .await?
    );
    let updated = repository
        .get(id)
        .await?
        .expect("updated subtitle-enabled download exists");
    assert_eq!(updated.source().download_subtitles(), Some(true));
    assert_eq!(updated.source().subtitle_langs(), Some("en,fr"));

    let disabled_id = DownloadId::new();
    let disabled_download = DownloadItem::new(
        disabled_id,
        DownloadSource::new("https://example.test/disabled-video", EngineKind::YtDlp)?
            .with_yt_dlp_subtitle_options(Some(false), None)?,
        FileName::new("disabled.mp4")?,
        PathBuf::from("downloads/disabled.mp4"),
        Timestamp::now()?,
    );
    repository.create(&disabled_download).await?;
    assert_eq!(
        repository
            .get(disabled_id)
            .await?
            .expect("subtitle-disabled download exists")
            .source()
            .download_subtitles(),
        Some(false)
    );

    let invalid_flag = sqlx::query("UPDATE downloads SET download_subtitles = 2 WHERE id = ?")
        .bind(id.to_string())
        .execute(database.pool())
        .await
        .expect_err("SQLite must reject invalid subtitle flag values");
    assert!(invalid_flag.to_string().contains("CHECK constraint failed"));
    let oversized_languages = sqlx::query("UPDATE downloads SET subtitle_langs = ? WHERE id = ?")
        .bind("x".repeat(257))
        .bind(id.to_string())
        .execute(database.pool())
        .await
        .expect_err("SQLite must reject oversized subtitle language lists");
    assert!(
        oversized_languages
            .to_string()
            .contains("CHECK constraint failed")
    );

    let direct_download = DownloadItem::new(
        DownloadId::new(),
        DownloadSource::new("https://example.test/file.bin", EngineKind::DirectHttp)?,
        FileName::new("file.bin")?,
        PathBuf::from("downloads/file.bin"),
        Timestamp::now()?,
    );
    let direct_id = direct_download.id();
    repository.create(&direct_download).await?;
    let invalid_engine = sqlx::query("UPDATE downloads SET download_subtitles = 1 WHERE id = ?")
        .bind(direct_id.to_string())
        .execute(database.pool())
        .await
        .expect_err("SQLite must reject subtitle settings for direct downloads");
    assert!(
        invalid_engine
            .to_string()
            .contains("CHECK constraint failed")
    );
    Ok(())
}

#[tokio::test]
async fn repository_persists_auto_and_non_ytdlp_downloads_without_a_format()
-> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let auto_id = DownloadId::new();
    let direct_id = DownloadId::new();
    let auto_download = DownloadItem::new(
        auto_id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?,
        FileName::new("auto.mp4")?,
        PathBuf::from("downloads/auto.mp4"),
        Timestamp::now()?,
    );
    let direct_download = DownloadItem::new(
        direct_id,
        DownloadSource::new("https://example.test/video.mp4", EngineKind::DirectHttp)?,
        FileName::new("direct.mp4")?,
        PathBuf::from("downloads/direct.mp4"),
        Timestamp::now()?,
    );

    repository.create(&auto_download).await?;
    repository.create(&direct_download).await?;

    let persisted_auto = repository
        .get(auto_id)
        .await?
        .ok_or("automatic-format download was not found")?;
    let persisted_direct = repository
        .get(direct_id)
        .await?
        .ok_or("direct download was not found")?;
    assert_eq!(persisted_auto.source().engine(), EngineKind::YtDlp);
    assert_eq!(persisted_auto.source().yt_dlp_format(), None);
    assert_eq!(persisted_direct.source().engine(), EngineKind::DirectHttp);
    assert_eq!(persisted_direct.source().yt_dlp_format(), None);

    Ok(())
}

#[tokio::test]
async fn schema_rejects_mismatched_ytdlp_format_alternatives() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let download = DownloadItem::new(
        id,
        DownloadSource::new("https://example.test/video", EngineKind::YtDlp)?
            .with_yt_dlp_format("137")?,
        FileName::new("video.mp4")?,
        PathBuf::from("downloads/video.mp4"),
        Timestamp::now()?,
    );
    repository.create(&download).await?;

    let error = sqlx::query("UPDATE downloads SET yt_dlp_format = ? WHERE id = ?")
        .bind("137+bestaudio/138")
        .bind(id.to_string())
        .execute(database.pool())
        .await
        .expect_err("SQLite must reject a selector with mismatched alternatives");

    assert!(
        error.to_string().contains("CHECK constraint failed"),
        "expected a CHECK constraint error, got: {error}"
    );
    Ok(())
}

#[tokio::test]
async fn queue_order_and_priority_updates_preserve_download_progress() -> Result<(), Box<dyn Error>>
{
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let first = item(DownloadId::new(), false)?;
    let second = item(DownloadId::new(), false)?;
    repository.create(&first).await?;
    repository.create(&second).await?;

    let ordered = repository.list().await?;
    assert_eq!(
        ordered.iter().map(DownloadItem::id).collect::<Vec<_>>(),
        [first.id(), second.id()]
    );
    repository.move_to_queue_tail(first.id()).await?;

    let reordered = repository.list().await?;
    assert_eq!(
        reordered.iter().map(DownloadItem::id).collect::<Vec<_>>(),
        [second.id(), first.id()]
    );
    repository
        .set_queue_order(&[first.id(), second.id()])
        .await?;
    assert_eq!(
        repository
            .list()
            .await?
            .iter()
            .map(DownloadItem::id)
            .collect::<Vec<_>>(),
        [first.id(), second.id()]
    );
    assert!(
        repository
            .set_queue_order(&[first.id(), first.id()])
            .await
            .is_err()
    );
    assert_eq!(
        repository
            .list()
            .await?
            .iter()
            .map(DownloadItem::id)
            .collect::<Vec<_>>(),
        [first.id(), second.id()]
    );

    let original = repository
        .get(first.id())
        .await?
        .ok_or("download was not found")?;
    assert!(
        repository
            .set_priority(first.id(), DownloadPriority::Low)
            .await?
    );
    let updated = repository
        .get(first.id())
        .await?
        .ok_or("download was not found")?;
    assert_eq!(updated.priority(), DownloadPriority::Low);
    assert_eq!(updated.progress(), original.progress());
    assert_eq!(updated.updated_at(), original.updated_at());

    Ok(())
}

#[tokio::test]
async fn schedules_round_trip_update_and_delete() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let download = item(DownloadId::new(), false)?;
    repository.create(&download).await?;
    let schedule = DownloadSchedule::new(
        download.id(),
        Timestamp::from_unix_millis(1_800_000_000_000),
        true,
        Timestamp::from_unix_millis(1_700_000_000_000),
    );
    repository.save_schedule(&schedule).await?;
    assert_eq!(
        repository.get_schedule(download.id()).await?,
        Some(schedule)
    );
    assert_eq!(repository.list_schedules().await?, [schedule]);

    let mut disabled = schedule;
    disabled.set_enabled(false, Timestamp::from_unix_millis(1_700_000_000_001))?;
    repository.save_schedule(&disabled).await?;
    assert_eq!(
        repository.get_schedule(download.id()).await?,
        Some(disabled)
    );
    assert!(repository.delete_schedule(download.id()).await?);
    assert!(!repository.delete_schedule(download.id()).await?);
    assert!(repository.list_schedules().await?.is_empty());
    assert_eq!(repository.get(download.id()).await?, Some(download));
    Ok(())
}

#[tokio::test]
async fn schedules_survive_database_reopen_and_deleted_schedules_stay_deleted()
-> Result<(), Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!(
        "FetchX-schedules-{}-{}.db",
        std::process::id(),
        TEMP_DATABASE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let scheduled_item;
    let unscheduled_item;
    let expected_schedule;
    {
        let database = Database::connect_path(&path).await?;
        let repository = database.downloads();
        scheduled_item = item(DownloadId::new(), false)?;
        unscheduled_item = item(DownloadId::new(), false)?;
        repository.create(&scheduled_item).await?;
        repository.create(&unscheduled_item).await?;
        expected_schedule = DownloadSchedule::new(
            scheduled_item.id(),
            Timestamp::from_unix_millis(1_800_000_000_000),
            false,
            Timestamp::from_unix_millis(1_700_000_000_000),
        );
        repository.save_schedule(&expected_schedule).await?;
        drop(repository);
        close_database(database).await;
    }
    {
        let database = Database::connect_path(&path).await?;
        let repository = database.downloads();
        assert_eq!(
            repository.get_schedule(scheduled_item.id()).await?,
            Some(expected_schedule)
        );
        assert_eq!(repository.get_schedule(unscheduled_item.id()).await?, None);
        assert!(repository.delete_schedule(scheduled_item.id()).await?);
        drop(repository);
        close_database(database).await;
    }
    {
        let database = Database::connect_path(&path).await?;
        let repository = database.downloads();
        assert_eq!(repository.get_schedule(scheduled_item.id()).await?, None);
        assert_eq!(
            repository.get(scheduled_item.id()).await?,
            Some(scheduled_item)
        );
        assert_eq!(
            repository.get(unscheduled_item.id()).await?,
            Some(unscheduled_item)
        );
        drop(repository);
        close_database(database).await;
    }
    remove_database_file(&path).await?;
    Ok(())
}

#[tokio::test]
async fn update_reports_missing_items() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let missing = item(DownloadId::new(), false)?;

    assert!(matches!(
        repository.update(&missing).await,
        Err(StorageError::NotFound(id)) if id == missing.id()
    ));
    Ok(())
}

#[tokio::test]
async fn timestamp_conditional_update_rejects_stale_snapshots() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let original = item(DownloadId::new(), false)?;
    repository.create(&original).await?;

    let newest_timestamp = Timestamp::from_unix_millis(original.updated_at().as_unix_millis() + 1);
    let mut newest = original.clone();
    newest.set_progress_at(
        DownloadProgress::new(2048, Some(4096), None, None)?,
        newest_timestamp,
    )?;
    assert!(
        repository
            .update_if_status_and_timestamp_current(
                &newest,
                original.status(),
                original.updated_at(),
            )
            .await?
    );

    let mut stale = original.clone();
    stale.set_progress_at(
        DownloadProgress::new(1600, Some(4096), None, None)?,
        Timestamp::from_unix_millis(newest_timestamp.as_unix_millis() + 1),
    )?;
    assert!(
        !repository
            .update_if_status_and_timestamp_current(
                &stale,
                original.status(),
                original.updated_at(),
            )
            .await?
    );
    assert_eq!(repository.get(original.id()).await?, Some(newest));
    Ok(())
}

#[tokio::test]
async fn schema_rejects_invalid_enum_values() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let download = item(DownloadId::new(), false)?;
    repository.create(&download).await?;

    let update = sqlx::query("UPDATE downloads SET status = 'future_status' WHERE id = ?")
        .bind(download.id().to_string())
        .execute(database.pool())
        .await;

    assert!(matches!(update, Err(sqlx::Error::Database(_))));
    assert_eq!(repository.get(download.id()).await?, Some(download));
    Ok(())
}

#[tokio::test]
async fn values_outside_sqlite_integer_range_are_rejected() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let repository = database.downloads();
    let download = DownloadItem::from_parts(
        DownloadId::new(),
        DownloadSource::new("https://example.test/file", EngineKind::DirectHttp)?,
        FileName::new("file")?,
        PathBuf::from("file"),
        DownloadStatus::Queued,
        DownloadPriority::Normal,
        DownloadProgress::new((i64::MAX as u64) + 1, None, None, None)?,
        Timestamp::from_unix_millis(0),
        Timestamp::from_unix_millis(0),
        None,
    )?;

    assert!(matches!(
        repository.create(&download).await,
        Err(StorageError::IntegerOutOfRange {
            field: "downloaded_bytes"
        })
    ));
    Ok(())
}

// ── TorrentMetadata tests ─────────────────────────────────────────────────

fn torrent_row(download_id: DownloadId) -> TorrentMetadataRow {
    TorrentMetadataRow {
        download_id,
        source_type: TorrentSourceType::TorrentFile,
        magnet_uri: None,
        local_torrent_path: Some(PathBuf::from("/tmp/test.torrent")),
        info_hash: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        torrent_name: "Test Torrent".to_owned(),
        torrent_metadata: None,
        destination: PathBuf::from("/downloads/test"),
        metadata_state: "ready".to_owned(),
        selected_file_indexes: vec![0, 1, 2],
        selected_total_bytes: 1024,
        selection_confirmed: true,
        aria2_gid: None,
        seed_state: TorrentSeedState::Downloading,
        uploaded_bytes: 0,
        upload_speed_bps: 0,
        peer_count: 0,
        seed_count: 0,
        created_at: Timestamp::from_unix_millis(1_700_000_000_000),
        updated_at: Timestamp::from_unix_millis(1_700_000_000_000),
    }
}

#[tokio::test]
async fn torrent_metadata_insert_reload_and_list_active() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl_repo = database.downloads();
    let tm_repo = database.torrent_metadata();

    // Create parent download first (FK constraint).
    let dl = item(DownloadId::new(), false)?;
    dl_repo.create(&dl).await?;

    let row = torrent_row(dl.id());
    tm_repo.create_torrent_metadata(&row).await?;

    let loaded = tm_repo
        .get_torrent_metadata(dl.id())
        .await?
        .ok_or("torrent metadata row missing after insert")?;
    assert_eq!(loaded, row);

    let active = tm_repo.list_active_torrent_downloads().await?;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].download_id, dl.id());

    Ok(())
}

#[tokio::test]
async fn torrent_metadata_lookup_filters_by_download_id() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let downloads = database.downloads();
    let metadata = database.torrent_metadata();
    let first = item(DownloadId::new(), false)?;
    let second = item(DownloadId::new(), false)?;
    downloads.create(&first).await?;
    downloads.create(&second).await?;

    let first_row = torrent_row(first.id());
    let second_row = TorrentMetadataRow {
        torrent_name: "Second torrent".to_owned(),
        selected_file_indexes: vec![1],
        ..torrent_row(second.id())
    };
    metadata.create_torrent_metadata(&first_row).await?;
    metadata.create_torrent_metadata(&second_row).await?;

    assert_eq!(
        metadata.get_torrent_metadata(second.id()).await?,
        Some(second_row)
    );
    assert!(
        metadata
            .get_torrent_metadata(DownloadId::new())
            .await?
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn torrent_metadata_update_and_gid_lookup() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl_repo = database.downloads();
    let tm_repo = database.torrent_metadata();

    let dl = item(DownloadId::new(), false)?;
    dl_repo.create(&dl).await?;
    let row = torrent_row(dl.id());
    tm_repo.create_torrent_metadata(&row).await?;

    let updated = TorrentMetadataRow {
        aria2_gid: Some("aaaaaaaaaaaaaaaa".to_owned()),
        torrent_metadata: Some(TorrentMetadata {
            info_hash: row.info_hash.clone(),
            name: row.torrent_name.clone(),
            total_size: 1024,
            files: vec![TorrentFile {
                path: vec!["root".to_owned(), "file.bin".to_owned()],
                size: 1024,
            }],
            trackers: vec!["https://tracker.test/announce".to_owned()],
            piece_length: 16_384,
            piece_count: 1,
        }),
        uploaded_bytes: 512,
        peer_count: 3,
        seed_count: 7,
        seed_state: TorrentSeedState::Seeding,
        updated_at: Timestamp::from_unix_millis(1_700_000_001_000),
        ..row.clone()
    };
    tm_repo.update_torrent_metadata(&updated).await?;

    let reloaded = tm_repo
        .get_torrent_metadata(dl.id())
        .await?
        .ok_or("row missing after update")?;
    assert_eq!(reloaded.aria2_gid.as_deref(), Some("aaaaaaaaaaaaaaaa"));
    assert_eq!(reloaded.seed_state, TorrentSeedState::Seeding);
    assert_eq!(reloaded.peer_count, 3);
    assert_eq!(reloaded.torrent_metadata, updated.torrent_metadata);

    // Look up by GID.
    let by_gid = tm_repo
        .get_torrent_metadata_by_gid("aaaaaaaaaaaaaaaa")
        .await?
        .ok_or("row missing by GID lookup")?;
    assert_eq!(by_gid.download_id, dl.id());

    Ok(())
}

#[tokio::test]
async fn torrent_gid_update_preserves_concurrent_selection_changes() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl = item(DownloadId::new(), false)?;
    database.downloads().create(&dl).await?;
    let row = torrent_row(dl.id());
    let repository = database.torrent_metadata();
    repository.create_torrent_metadata(&row).await?;

    let mut selected = row.clone();
    selected.selected_file_indexes = vec![0];
    selected.selected_total_bytes = 1024;
    selected.selection_confirmed = true;
    selected.updated_at = Timestamp::from_unix_millis(1_700_000_001_000);
    repository.update_torrent_metadata(&selected).await?;

    assert!(
        repository
            .set_torrent_aria2_gid(
                dl.id(),
                None,
                Timestamp::from_unix_millis(1_700_000_002_000),
            )
            .await?
    );
    let reloaded = repository
        .get_torrent_metadata(dl.id())
        .await?
        .ok_or("torrent metadata row missing after GID update")?;
    assert_eq!(reloaded.selected_file_indexes, [0]);
    assert_eq!(reloaded.selected_total_bytes, 1024);
    assert!(reloaded.selection_confirmed);
    assert_eq!(reloaded.aria2_gid, None);
    assert_eq!(
        reloaded.updated_at,
        Timestamp::from_unix_millis(1_700_000_002_000)
    );
    Ok(())
}

#[tokio::test]
async fn torrent_metadata_magnet_row_insert_and_delete() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl_repo = database.downloads();
    let tm_repo = database.torrent_metadata();

    let dl = item(DownloadId::new(), false)?;
    dl_repo.create(&dl).await?;

    let magnet_row = TorrentMetadataRow {
        download_id: dl.id(),
        source_type: TorrentSourceType::Magnet,
        magnet_uri: Some("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".to_owned()),
        local_torrent_path: None,
        info_hash: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        torrent_name: "Magnet Torrent".to_owned(),
        torrent_metadata: None,
        destination: PathBuf::from("/downloads/magnet"),
        metadata_state: "pending".to_owned(),
        selected_file_indexes: vec![],
        selected_total_bytes: 0,
        selection_confirmed: false,
        aria2_gid: None,
        seed_state: TorrentSeedState::Downloading,
        uploaded_bytes: 0,
        upload_speed_bps: 0,
        peer_count: 0,
        seed_count: 0,
        created_at: Timestamp::from_unix_millis(1_700_000_000_000),
        updated_at: Timestamp::from_unix_millis(1_700_000_000_000),
    };
    tm_repo.create_torrent_metadata(&magnet_row).await?;

    assert!(tm_repo.delete_torrent_metadata(dl.id()).await?);
    assert!(!tm_repo.delete_torrent_metadata(dl.id()).await?);
    assert!(tm_repo.get_torrent_metadata(dl.id()).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn torrent_metadata_stopped_row_not_in_active_list() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl_repo = database.downloads();
    let tm_repo = database.torrent_metadata();

    let dl = item(DownloadId::new(), false)?;
    dl_repo.create(&dl).await?;

    let stopped_row = TorrentMetadataRow {
        seed_state: TorrentSeedState::Stopped,
        ..torrent_row(dl.id())
    };
    tm_repo.create_torrent_metadata(&stopped_row).await?;

    let active = tm_repo.list_active_torrent_downloads().await?;
    assert!(
        active.is_empty(),
        "stopped row should not appear in active list"
    );
    Ok(())
}

#[tokio::test]
async fn torrent_metadata_cascade_deletes_with_download() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let dl_repo = database.downloads();
    let tm_repo = database.torrent_metadata();

    let dl = item(DownloadId::new(), false)?;
    dl_repo.create(&dl).await?;
    tm_repo
        .create_torrent_metadata(&torrent_row(dl.id()))
        .await?;

    // Deleting the parent download should cascade to torrent_metadata.
    dl_repo.delete(dl.id()).await?;
    assert!(tm_repo.get_torrent_metadata(dl.id()).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn torrent_metadata_update_reports_not_found_for_missing_row() -> Result<(), Box<dyn Error>> {
    let database = Database::connect("sqlite::memory:").await?;
    let tm_repo = database.torrent_metadata();

    let ghost_id = DownloadId::new();
    let row = TorrentMetadataRow {
        download_id: ghost_id,
        ..torrent_row(ghost_id)
    };
    assert!(matches!(
        tm_repo.update_torrent_metadata(&row).await,
        Err(StorageError::NotFound(id)) if id == ghost_id
    ));
    Ok(())
}
