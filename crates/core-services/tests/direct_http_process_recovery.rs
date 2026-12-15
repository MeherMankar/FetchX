use fetchx_core_services::{CoreServices, CoreServicesConfig};
use fetchx_models::{
    DownloadId, DownloadItem, DownloadSource, DownloadStatus, EngineKind, FileName, Timestamp,
};
use fetchx_storage::{Database, DownloadRepository};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    time::{Instant, sleep, timeout},
};

const WORKER_PHASE: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_PHASE";
const DATABASE_PATH: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_DATABASE";
const DOWNLOAD_ID: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_ID";
const PARTIAL_MARKER: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_PARTIAL";
const DISPATCH_MARKER: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_DISPATCHED";
const COMPLETE_MARKER: &str = "FETCHX_CORE_SERVICES_HTTP_RECOVERY_COMPLETED";
const TEST_NAME: &str = "core_services_direct_http_recovers_after_process_death";
const BODY_LENGTH: usize = 3 * 1024 * 1024;
const INITIAL_RESPONSE_LENGTH: usize = 1_500_000;

#[test]
fn core_services_direct_http_recovers_after_process_death()
-> Result<(), Box<dyn Error + Send + Sync>> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(8 * 1024 * 1024)
        .enable_all()
        .build()?
        .block_on(async {
            tokio::spawn(async {
                if std::env::var_os(WORKER_PHASE).is_some() {
                    run_worker().await
                } else {
                    run_process_recovery_test().await
                }
            })
            .await?
        })
}

async fn run_process_recovery_test() -> Result<(), Box<dyn Error + Send + Sync>> {
    let root = tempfile::tempdir()?;
    let root_path = root.path();
    let paths = service_config(root_path);
    let destination = paths.downloads_dir.join("process-recovery.bin");
    let partial_path = PathBuf::from(format!("{}.part", destination.display()));
    let body: Vec<u8> = (0..BODY_LENGTH).map(|index| (index % 251) as u8).collect();
    let expected_hash = Sha256::digest(&body);
    let (url, server, continue_server) = start_http_fixture(body.clone()).await?;

    let database = Database::connect_path(&paths.database_path).await?;
    let repository = database.downloads();
    let id = DownloadId::new();
    let item = DownloadItem::new(
        id,
        DownloadSource::new(&url, EngineKind::DirectHttp)?,
        FileName::new("process-recovery.bin")?,
        destination.clone(),
        Timestamp::now()?,
    );
    repository.create(&item).await?;
    drop(repository);
    database.close().await;

    let mut first_process = spawn_worker("initial", root_path, id)?;
    let partial_result = timeout(
        Duration::from_secs(30),
        wait_for_marker(&mut first_process, &root_path.join("partial.txt")),
    )
    .await;
    let partial_evidence = match partial_result {
        Ok(result) => result?,
        Err(_) => {
            let database = Database::connect_path(&paths.database_path).await?;
            let item = database
                .downloads()
                .get(id)
                .await?
                .ok_or("timed-out CoreServices download disappeared")?;
            let partial_size = tokio::fs::metadata(&partial_path)
                .await
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            return Err(io::Error::other(format!(
                "timed out waiting for partial marker; subprocess status={:?}, download status={:?}, progress={}, partial size={}, error={:?}",
                first_process.try_wait(),
                item.status(),
                item.progress().downloaded_bytes(),
                partial_size,
                item.error()
            ))
            .into());
        }
    };
    let (observed_partial, persisted_progress) = parse_partial_evidence(&partial_evidence)?;
    assert!(observed_partial > 0 && observed_partial < body.len() as u64);
    assert!(persisted_progress > 0 && persisted_progress <= observed_partial);

    first_process.kill().await?;
    let first_status = first_process.wait().await?;
    assert!(
        !first_status.success(),
        "the first CoreServices process should be terminated abruptly"
    );
    let _ = continue_server.send(());

    let persisted_partial = tokio::fs::metadata(&partial_path).await?.len();
    assert!(
        persisted_partial >= observed_partial && persisted_partial < body.len() as u64,
        "the partial file must remain incomplete after process termination"
    );
    let database = Database::connect_path(&paths.database_path).await?;
    let repository = database.downloads();
    let interrupted = repository
        .get(id)
        .await?
        .ok_or("interrupted HTTP download disappeared from SQLite")?;
    assert_eq!(interrupted.status(), DownloadStatus::Downloading);
    assert!(interrupted.progress().downloaded_bytes() > 0);
    drop(repository);
    database.close().await;

    let mut restart_process = spawn_worker("restart", root_path, id)?;
    let dispatch = timeout(
        Duration::from_secs(40),
        wait_for_marker(&mut restart_process, &root_path.join("dispatched.txt")),
    )
    .await??;
    assert!(
        matches!(dispatch.as_str(), "active" | "completed"),
        "unexpected recovery dispatch marker: {dispatch}"
    );

    let completion = timeout(
        Duration::from_secs(60),
        wait_for_marker(&mut restart_process, &root_path.join("completed.txt")),
    )
    .await??;
    assert_eq!(completion, "completed");
    let restart_status = timeout(Duration::from_secs(10), restart_process.wait()).await??;
    assert!(
        restart_status.success(),
        "CoreServices restart process failed: {restart_status}"
    );

    let requests = timeout(Duration::from_secs(10), server).await???;
    assert_eq!(requests.len(), 4);
    assert!(requests[0].starts_with("HEAD "));
    assert!(requests[1].starts_with("GET "));
    assert_eq!(range_header(&requests[1]), None);
    assert!(requests[2].starts_with("HEAD "));
    assert!(requests[3].starts_with("GET "));
    assert_eq!(
        range_header(&requests[3]),
        Some(format!("bytes={persisted_partial}-").as_str())
    );

    let actual_body = tokio::fs::read(&destination).await?;
    assert_eq!(actual_body, body);
    assert_eq!(Sha256::digest(&actual_body), expected_hash);
    let database = Database::connect_path(&paths.database_path).await?;
    let completed = database
        .downloads()
        .get(id)
        .await?
        .ok_or("completed HTTP download disappeared from SQLite")?;
    assert_eq!(completed.status(), DownloadStatus::Completed);
    assert_eq!(completed.progress().downloaded_bytes(), body.len() as u64);
    assert_eq!(completed.progress().total_bytes(), Some(body.len() as u64));
    database.close().await;

    Ok(())
}

async fn run_worker() -> Result<(), Box<dyn Error + Send + Sync>> {
    let phase = std::env::var(WORKER_PHASE)?;
    let database_path =
        PathBuf::from(std::env::var_os(DATABASE_PATH).ok_or("missing CoreServices database path")?);
    let root = PathBuf::from(
        std::env::var_os("FETCHX_CORE_SERVICES_HTTP_RECOVERY_ROOT")
            .ok_or("missing CoreServices test root")?,
    );
    let id = std::env::var(DOWNLOAD_ID)?.parse::<DownloadId>()?;
    let paths = service_config(&root);
    let destination = paths.downloads_dir.join("process-recovery.bin");
    let partial_path = PathBuf::from(format!("{}.part", destination.display()));

    let services = CoreServices::start(paths).await?;
    let database = Database::connect_path(database_path).await?;
    let repository = database.downloads();

    match phase.as_str() {
        "initial" => {
            let deadline = Instant::now() + Duration::from_secs(45);
            loop {
                let item = repository
                    .get(id)
                    .await?
                    .ok_or("CoreServices startup lost the queued HTTP download")?;
                if item.status() == DownloadStatus::Failed {
                    return Err(format!(
                        "DirectHTTP failed before the interruption checkpoint: {:?}",
                        item.error()
                    )
                    .into());
                }
                if item.status() == DownloadStatus::Downloading
                    && item.progress().downloaded_bytes() > 0
                    && let Ok(metadata) = tokio::fs::metadata(&partial_path).await
                    && metadata.len() > 0
                    && metadata.len() < BODY_LENGTH as u64
                {
                    let evidence =
                        format!("{}:{}", metadata.len(), item.progress().downloaded_bytes());
                    tokio::fs::write(
                        std::env::var_os(PARTIAL_MARKER).ok_or("missing partial marker path")?,
                        evidence,
                    )
                    .await?;
                    std::future::pending::<()>().await;
                }
                if Instant::now() >= deadline {
                    return Err("CoreServices did not persist partial HTTP progress".into());
                }
                sleep(Duration::from_millis(20)).await;
            }
        }
        "restart" => {
            let dispatch_deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let item = repository
                    .get(id)
                    .await?
                    .ok_or("CoreServices restart lost the persisted HTTP download")?;
                if item.status() == DownloadStatus::Failed {
                    return Err(format!(
                        "DirectHTTP failed after CoreServices restart: {:?}",
                        item.error()
                    )
                    .into());
                }
                let snapshot = services.queue().snapshot().await?;
                if snapshot.active.iter().any(|active| active.item.id() == id) {
                    tokio::fs::write(
                        std::env::var_os(DISPATCH_MARKER).ok_or("missing dispatch marker path")?,
                        "active",
                    )
                    .await?;
                    break;
                }
                if item.status() == DownloadStatus::Completed {
                    tokio::fs::write(
                        std::env::var_os(DISPATCH_MARKER).ok_or("missing dispatch marker path")?,
                        "completed",
                    )
                    .await?;
                    break;
                }
                if Instant::now() >= dispatch_deadline {
                    let queued = snapshot.queued.contains(&id);
                    return Err(format!(
                        "CoreServices did not dispatch the recovered HTTP download: status={:?}, queued={queued}, active={}, paused={}, dispatch_paused={}, schedule_dispatch_paused={}, resource_pressure={:?}",
                        item.status(),
                        snapshot.active.len(),
                        snapshot.paused.contains(&id),
                        snapshot.dispatch_paused,
                        snapshot.schedule_dispatch_paused,
                        snapshot.resource_pressure,
                    )
                    .into());
                }
                sleep(Duration::from_millis(20)).await;
            }

            let completion_deadline = Instant::now() + Duration::from_secs(45);
            loop {
                let item = repository
                    .get(id)
                    .await?
                    .ok_or("recovered HTTP download disappeared before completion")?;
                match item.status() {
                    DownloadStatus::Completed => {
                        drop(repository);
                        database.close().await;
                        services.shutdown().await?;
                        tokio::fs::write(
                            std::env::var_os(COMPLETE_MARKER)
                                .ok_or("missing completion marker path")?,
                            "completed",
                        )
                        .await?;
                        return Ok(());
                    }
                    DownloadStatus::Failed => {
                        return Err(format!(
                            "CoreServices-recovered DirectHTTP download failed: {:?}",
                            item.error()
                        )
                        .into());
                    }
                    _ => {}
                }
                if Instant::now() >= completion_deadline {
                    return Err("CoreServices-recovered HTTP download did not complete".into());
                }
                sleep(Duration::from_millis(20)).await;
            }
        }
        _ => Err(format!("invalid CoreServices test phase: {phase}").into()),
    }
}

fn service_config(root: &Path) -> CoreServicesConfig {
    CoreServicesConfig {
        database_path: root.join("fetchx.sqlite"),
        downloads_dir: root.join("downloads"),
        runtime_dir: root.join("runtime"),
        bundled_engines_dir: None,
        ffmpeg_config: Default::default(),
        defer_queued_on_start: false,
    }
}

fn spawn_worker(
    phase: &str,
    root: &Path,
    id: DownloadId,
) -> Result<Child, Box<dyn Error + Send + Sync>> {
    Ok(Command::new(std::env::current_exe()?)
        .args(["--exact", TEST_NAME, "--nocapture"])
        .env(WORKER_PHASE, phase)
        .env(DATABASE_PATH, service_config(root).database_path)
        .env(DOWNLOAD_ID, id.to_string())
        .env(PARTIAL_MARKER, root.join("partial.txt"))
        .env(DISPATCH_MARKER, root.join("dispatched.txt"))
        .env(COMPLETE_MARKER, root.join("completed.txt"))
        .env("FETCHX_CORE_SERVICES_HTTP_RECOVERY_ROOT", root)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?)
}

async fn wait_for_marker(
    child: &mut Child,
    marker: &Path,
) -> Result<String, Box<dyn Error + Send + Sync>> {
    loop {
        if tokio::fs::try_exists(marker).await? {
            return Ok(tokio::fs::read_to_string(marker).await?);
        }
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "CoreServices subprocess exited before writing {}: {status}",
                marker.display()
            ))
            .into());
        }
        sleep(Duration::from_millis(20)).await;
    }
}

fn parse_partial_evidence(evidence: &str) -> Result<(u64, u64), Box<dyn Error + Send + Sync>> {
    let (partial, progress) = evidence
        .split_once(':')
        .ok_or("invalid partial-progress evidence")?;
    Ok((partial.parse()?, progress.parse()?))
}

async fn start_http_fixture(
    body: Vec<u8>,
) -> Result<
    (
        String,
        tokio::task::JoinHandle<io::Result<Vec<String>>>,
        tokio::sync::oneshot::Sender<()>,
    ),
    io::Error,
> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let (continue_server, wait_for_continue) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let (mut probe_stream, _) = listener.accept().await?;
        let probe_request = read_request(&mut probe_stream).await?;
        if !probe_request.starts_with("HEAD ") {
            return Err(io::Error::other(
                "DirectHTTP prepare did not begin with its expected HEAD probe",
            ));
        }
        let probe_headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"fetchx-process-recovery-v1\"\r\nConnection: close\r\n\r\n",
            body.len()
        );
        probe_stream.write_all(probe_headers.as_bytes()).await?;
        probe_stream.flush().await?;
        drop(probe_stream);

        let (mut initial_stream, _) = listener.accept().await?;
        let initial_request = read_request(&mut initial_stream).await?;
        if !initial_request.starts_with("GET ") {
            return Err(io::Error::other(
                "DirectHTTP did not send its initial GET after the HEAD probe",
            ));
        }
        if range_header(&initial_request).is_some() {
            return Err(io::Error::other(
                "initial DirectHTTP request unexpectedly included a Range header",
            ));
        }
        let initial_headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"fetchx-process-recovery-v1\"\r\nConnection: close\r\n\r\n",
            body.len()
        );
        initial_stream.write_all(initial_headers.as_bytes()).await?;
        initial_stream
            .write_all(&body[..INITIAL_RESPONSE_LENGTH])
            .await?;
        initial_stream.flush().await?;
        let _ = wait_for_continue.await;
        drop(initial_stream);

        let (mut resume_probe_stream, _) = listener.accept().await?;
        let resume_probe_request = read_request(&mut resume_probe_stream).await?;
        if !resume_probe_request.starts_with("HEAD ") {
            return Err(io::Error::other(
                "restarted DirectHTTP prepare did not send its expected HEAD probe",
            ));
        }
        let resume_probe_headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"fetchx-process-recovery-v1\"\r\nConnection: close\r\n\r\n",
            body.len()
        );
        resume_probe_stream
            .write_all(resume_probe_headers.as_bytes())
            .await?;
        resume_probe_stream.flush().await?;
        drop(resume_probe_stream);

        let (mut resumed_stream, _) = listener.accept().await?;
        let resumed_request = read_request(&mut resumed_stream).await?;
        let start = range_header(&resumed_request)
            .and_then(|value| {
                value
                    .strip_prefix("bytes=")
                    .and_then(|value| value.strip_suffix('-'))
            })
            .ok_or_else(|| {
                io::Error::other("restarted DirectHTTP request did not include a valid Range")
            })?
            .parse::<usize>()
            .map_err(io::Error::other)?;
        if start >= body.len() {
            return Err(io::Error::other(
                "resume offset is outside the response body",
            ));
        }

        let remaining = &body[start..];
        let resumed_headers = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: \"fetchx-process-recovery-v1\"\r\nConnection: close\r\n\r\n",
            remaining.len(),
            start,
            body.len() - 1,
            body.len()
        );
        resumed_stream.write_all(resumed_headers.as_bytes()).await?;
        resumed_stream.write_all(remaining).await?;
        resumed_stream.flush().await?;

        Ok(vec![
            probe_request,
            initial_request,
            resume_probe_request,
            resumed_request,
        ])
    });

    Ok((
        format!("http://{address}/process-recovery.bin"),
        task,
        continue_server,
    ))
}

async fn read_request(stream: &mut TcpStream) -> Result<String, io::Error> {
    const MAX_REQUEST_HEADER_BYTES: usize = 64 * 1024;
    let mut request = Vec::new();
    let mut buffer = [0_u8; 1024];
    loop {
        let count = stream.read(&mut buffer).await?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed before receiving the HTTP request headers",
            ));
        }
        request.extend_from_slice(&buffer[..count]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            return Ok(String::from_utf8_lossy(&request).into_owned());
        }
        if request.len() > MAX_REQUEST_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP request headers exceeded the fixture limit",
            ));
        }
    }
}

fn range_header(request: &str) -> Option<&str> {
    request.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("range").then(|| value.trim())
    })
}
