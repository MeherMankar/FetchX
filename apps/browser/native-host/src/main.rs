//! FetchX Native Messaging Host (Phase 17)
//!
//! This binary is registered as a Chrome/Edge native messaging host.
//! The browser launches it as a child process and communicates via:
//!   stdin  → 4-byte LE length + JSON request
//!   stdout ← 4-byte LE length + JSON response
//!
//! The host forwards the request to the running FetchX desktop
//! application via a loopback TCP socket.  Connection details
//! (port + session token) are read from a per-session state file that the
//! desktop writes to its app-data directory on startup.
//!
//! # Stdout discipline
//! Only native-messaging frames are written to stdout.
//! All diagnostic output goes to stderr (captured by the browser for
//! debugging; never shown to users).
//!
//! # Security
//! - Message size is bounded by MAX_MESSAGE_BYTES (64 KiB).
//! - No shell execution.
//! - No arbitrary filesystem access.
//! - Browser cookies and passwords are never accessed.
//! - A remote bearer token is handled only by explicit credential provisioning
//!   and is stored in the operating system credential store.

#![forbid(unsafe_code)]

use std::{
    io::{self, BufReader, BufWriter},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use fetchx_browser_protocol::{
    BrowserErrorCode, BrowserRequest, BrowserRequestBody, BrowserResponse, BrowserRpcTarget,
    MAX_MESSAGE_BYTES, NativeMessagingError, read_frame, write_frame,
};
use fetchx_remote_protocol::DOWNLOAD_CREATE;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};
use tracing::{debug, error, info, warn};

mod ipc;
mod remote;

const DESKTOP_START_TIMEOUT: Duration = Duration::from_secs(20);
const DESKTOP_START_POLL_INTERVAL: Duration = Duration::from_millis(250);
// Media extraction defaults to 30 seconds; keep cold start, request write,
// and response within the extension's 70-second limit.
const DESKTOP_RESPONSE_TIMEOUT: Duration = Duration::from_secs(40);
const DESKTOP_REQUEST_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

fn main() {
    // All diagnostics to stderr — stdout is protocol traffic only.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();

    let result = run();
    if let Err(ref e) = result {
        error!(%e, "native host error");
    }
    std::process::exit(result.map(|_| 0).unwrap_or(1));
}

fn run() -> Result<(), HostError> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    process_frames(&mut reader, &mut writer)
}

fn process_frames<R: io::Read, W: io::Write>(
    reader: &mut R,
    writer: &mut W,
) -> Result<(), HostError> {
    loop {
        let frame = match read_frame(reader) {
            Ok(Some(frame)) => frame,
            Ok(None) => {
                debug!("browser closed native messaging connection");
                return Ok(());
            }
            Err(NativeMessagingError::OversizedFrame { length }) => {
                let response = BrowserResponse::error(
                    None,
                    BrowserErrorCode::InvalidRequest,
                    "Request exceeds the maximum allowed size.",
                );
                write_frame(writer, &response)?;
                warn!(
                    length,
                    "oversized native messaging frame rejected; closing connection"
                );
                return Ok(());
            }
            Err(error) => return Err(HostError::Framing(error)),
        };

        let request = match fetchx_browser_protocol::parse_request(&frame) {
            Ok(request) => request,
            Err(response) => {
                write_frame(writer, &response)?;
                continue;
            }
        };

        info!(version = request.version, "received browser request");

        let BrowserRequest { version, body } = request;
        let response = match body {
            BrowserRequestBody::Rpc(rpc) => match rpc.target {
                BrowserRpcTarget::Local => forward_to_desktop(BrowserRequest {
                    version,
                    body: BrowserRequestBody::Rpc(rpc),
                })?,
                BrowserRpcTarget::Remote {
                    endpoint,
                    credential_id,
                } => remote::forward_rpc(&endpoint, &credential_id, &rpc.request),
            },
            BrowserRequestBody::StoreCredential(credential) => {
                match remote::store_credential(
                    &credential.credential_id,
                    &credential.endpoint,
                    &credential.token,
                ) {
                    Ok(()) => BrowserResponse::credential_stored(None),
                    Err(code) => credential_error(code),
                }
            }
            BrowserRequestBody::DeleteCredential(credential) => {
                match remote::delete_credential(&credential.credential_id, &credential.endpoint) {
                    Ok(()) => BrowserResponse::credential_stored(None),
                    Err(code) => credential_error(code),
                }
            }
            body => forward_to_desktop(BrowserRequest { version, body })?,
        };
        write_frame(writer, &response)?;
    }
}

fn credential_error(code: BrowserErrorCode) -> BrowserResponse {
    let message = match code {
        BrowserErrorCode::InvalidTarget => "The target or credential is invalid.",
        _ => "The operating system credential store is unavailable.",
    };
    BrowserResponse::error(None, code, message)
}

fn forward_to_desktop(request: BrowserRequest) -> Result<BrowserResponse, HostError> {
    let may_have_created_download = request_may_have_created_download(&request);
    let may_launch_desktop = can_launch_desktop_for(&request);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| HostError::Runtime(e.to_string()))?;

    rt.block_on(async {
        let started_at = Instant::now();
        let mut launch_attempted = false;
        let (state, mut stream) = loop {
            match ipc::read_desktop_state() {
                Ok(state) => {
                    match timeout(
                        Duration::from_secs(1),
                        TcpStream::connect(("127.0.0.1", state.port)),
                    )
                    .await
                    {
                        Ok(Ok(stream)) => break (state, stream),
                        Ok(Err(error)) => {
                            warn!(%error, "could not connect to desktop browser endpoint");
                        }
                        Err(_) => {
                            warn!("connection to desktop browser endpoint timed out");
                        }
                    }
                }
                Err(error) => {
                    warn!(%error, "could not read desktop state file");
                }
            }

            if may_launch_desktop && !launch_attempted {
                launch_attempted = true;
                if let Err(error) = launch_desktop() {
                    warn!(%error, "could not start FetchX desktop application");
                    return Ok(BrowserResponse::error(
                        None,
                        BrowserErrorCode::DesktopUnavailable,
                        "Could not start FetchX automatically. Open the FetchX desktop app and try again.",
                    ));
                }
                info!("started FetchX desktop application for browser request");
            }

            if !may_launch_desktop {
                return Ok(BrowserResponse::error(
                    None,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX is not running. Start the desktop app and try again.",
                ));
            }
            if started_at.elapsed() >= DESKTOP_START_TIMEOUT {
                return Ok(BrowserResponse::error(
                    None,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX did not finish starting in time. Open the desktop app and try again.",
                ));
            }
            sleep(DESKTOP_START_POLL_INTERVAL).await;
        };

        // Send token + request as a single JSON message prefixed by 4-byte LE length.
        let ipc_request = ipc::DesktopIpcRequest {
            token: state.token.clone(),
            request,
        };
        let json = match serialize_desktop_ipc_request(&ipc_request) {
            Ok(json) => json,
            Err(response) => return Ok(response),
        };
        match write_desktop_request(&mut stream, &json, DESKTOP_REQUEST_WRITE_TIMEOUT).await {
            Ok(()) => {}
            Err(DesktopRequestWriteError::Oversized(length)) => {
                warn!(length, "desktop IPC request exceeds the maximum frame size");
                return Ok(BrowserResponse::error(
                    None,
                    BrowserErrorCode::InvalidRequest,
                    "Request exceeds the maximum allowed size.",
                ));
            }
            Err(DesktopRequestWriteError::Timeout) => {
                warn!("timed out writing request to desktop");
                return Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX did not accept the request in time.",
                ));
            }
            Err(DesktopRequestWriteError::Io(error)) => {
                warn!(%error, "could not write request to desktop");
                return Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX could not accept the request.",
                ));
            }
        }

        match read_desktop_response(&mut stream, DESKTOP_RESPONSE_TIMEOUT).await {
            Ok(response) => Ok(response),
            Err(DesktopResponseReadError::Length(error)) => {
                warn!(%error, "could not read response from desktop");
                Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX did not return a response.",
                ))
            }
            Err(DesktopResponseReadError::Body(error)) => {
                warn!(%error, "could not read response body from desktop");
                Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX did not return a complete response.",
                ))
            }
            Err(DesktopResponseReadError::Timeout) => {
                warn!("timed out waiting for desktop response");
                Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::DesktopUnavailable,
                    "FetchX did not return a response in time.",
                ))
            }
            Err(DesktopResponseReadError::Oversized(length)) => {
                error!(length, "desktop returned oversized response");
                Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::IncompatibleServer,
                    "FetchX returned an invalid response.",
                ))
            }
            Err(DesktopResponseReadError::Invalid(error)) => {
                error!(%error, "desktop returned unrecognised response");
                Ok(response_error(
                    may_have_created_download,
                    BrowserErrorCode::InternalError,
                    "An internal error occurred.",
                ))
            }
        }
    })
}

fn serialize_desktop_ipc_request(
    request: &ipc::DesktopIpcRequest,
) -> Result<Vec<u8>, BrowserResponse> {
    let json = serde_json::to_vec(request).map_err(|_| {
        BrowserResponse::error(
            None,
            BrowserErrorCode::InternalError,
            "The request could not be encoded.",
        )
    })?;
    if json.len() > MAX_MESSAGE_BYTES as usize {
        return Err(BrowserResponse::error(
            None,
            BrowserErrorCode::InvalidRequest,
            "Request exceeds the maximum allowed size.",
        ));
    }
    Ok(json)
}

#[derive(Debug)]
enum DesktopRequestWriteError {
    Oversized(usize),
    Timeout,
    Io(io::Error),
}

async fn write_desktop_request<W: AsyncWrite + Unpin>(
    stream: &mut W,
    request: &[u8],
    write_timeout: Duration,
) -> Result<(), DesktopRequestWriteError> {
    if request.len() > MAX_MESSAGE_BYTES as usize {
        return Err(DesktopRequestWriteError::Oversized(request.len()));
    }
    let length = u32::try_from(request.len())
        .map_err(|_| DesktopRequestWriteError::Oversized(request.len()))?;
    timeout(write_timeout, async {
        stream.write_all(&length.to_le_bytes()).await?;
        stream.write_all(request).await
    })
    .await
    .map_err(|_| DesktopRequestWriteError::Timeout)?
    .map_err(DesktopRequestWriteError::Io)
}

#[derive(Debug)]
enum DesktopResponseReadError {
    Timeout,
    Length(io::Error),
    Oversized(usize),
    Body(io::Error),
    Invalid(serde_json::Error),
}

async fn read_desktop_response<R: AsyncRead + Unpin>(
    stream: &mut R,
    response_timeout: Duration,
) -> Result<BrowserResponse, DesktopResponseReadError> {
    timeout(response_timeout, async {
        let mut len_buf = [0u8; 4];
        stream
            .read_exact(&mut len_buf)
            .await
            .map_err(DesktopResponseReadError::Length)?;
        let length = u32::from_le_bytes(len_buf) as usize;
        if length > fetchx_browser_protocol::MAX_MESSAGE_BYTES as usize {
            return Err(DesktopResponseReadError::Oversized(length));
        }

        let mut response_buf = vec![0u8; length];
        stream
            .read_exact(&mut response_buf)
            .await
            .map_err(DesktopResponseReadError::Body)?;
        serde_json::from_slice(&response_buf).map_err(DesktopResponseReadError::Invalid)
    })
    .await
    .map_err(|_| DesktopResponseReadError::Timeout)?
}

fn can_launch_desktop_for(request: &BrowserRequest) -> bool {
    match &request.body {
        BrowserRequestBody::Rpc(rpc) => matches!(rpc.target, BrowserRpcTarget::Local),
        BrowserRequestBody::Ping | BrowserRequestBody::AddDownload(_) => true,
        BrowserRequestBody::StoreCredential(_) | BrowserRequestBody::DeleteCredential(_) => false,
    }
}

fn request_may_have_created_download(request: &BrowserRequest) -> bool {
    match &request.body {
        BrowserRequestBody::AddDownload(_) => true,
        BrowserRequestBody::Rpc(rpc) => rpc.request.method == DOWNLOAD_CREATE,
        BrowserRequestBody::Ping
        | BrowserRequestBody::StoreCredential(_)
        | BrowserRequestBody::DeleteCredential(_) => false,
    }
}

fn desktop_executable_candidates(host_executable: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let executable_names = if cfg!(windows) {
        ["FetchX.exe", "fetchx-desktop.exe"]
    } else {
        ["fetchx-desktop", "FetchX"]
    };

    if let Some(host_directory) = host_executable.parent() {
        for name in executable_names {
            candidates.push(host_directory.join(name));
        }
        if host_directory
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("engines"))
            && let Some(resources_directory) = host_directory.parent()
            && resources_directory
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("resources"))
            && let Some(application_directory) = resources_directory.parent()
        {
            for name in executable_names {
                candidates.push(application_directory.join(name));
            }
        }
    }

    #[cfg(windows)]
    {
        let mut bases = vec![
            std::env::var_os("ProgramFiles").map(PathBuf::from),
            std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        ];
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            bases.push(Some(local_app_data.clone()));
            bases.push(Some(local_app_data.join("Programs")));
        }
        for base in bases.into_iter().flatten() {
            for name in executable_names {
                candidates.push(base.join("FetchX").join(name));
            }
        }
    }

    candidates
}

fn launch_desktop() -> Result<(), String> {
    let host_executable = std::env::current_exe()
        .map_err(|error| format!("could not locate native host: {error}"))?;
    let executable = desktop_executable_candidates(&host_executable)
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| "could not locate FetchX desktop executable".to_owned())?;

    let mut command = Command::new(&executable);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .spawn()
        .map_err(|error| format!("could not launch {}: {error}", executable.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use fetchx_browser_protocol::{
        BrowserErrorCode, BrowserRequestBody, BrowserResponse, BrowserResponseBody,
        BrowserRpcRequest, MAX_MESSAGE_BYTES, PROTOCOL_VERSION, read_frame,
    };
    use fetchx_remote_protocol::{RpcId, RpcRequest};
    use tokio::io::AsyncWriteExt;

    use super::{
        DESKTOP_REQUEST_WRITE_TIMEOUT, DESKTOP_RESPONSE_TIMEOUT, DESKTOP_START_TIMEOUT,
        DesktopRequestWriteError, DesktopResponseReadError, can_launch_desktop_for,
        desktop_executable_candidates, process_frames, read_desktop_response,
        request_may_have_created_download, response_error, serialize_desktop_ipc_request,
        write_desktop_request,
    };

    #[test]
    fn keeps_host_open_and_answers_multiple_requests() {
        let payload = b"{}";
        let mut input = Vec::new();
        for _ in 0..2 {
            input.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            input.extend_from_slice(payload);
        }

        let mut reader = Cursor::new(input);
        let mut output = Vec::new();
        process_frames(&mut reader, &mut output).expect("process request stream");

        let mut responses = Cursor::new(output);
        for _ in 0..2 {
            let frame = read_frame(&mut responses)
                .expect("read response frame")
                .expect("response frame exists");
            let response: serde_json::Value =
                serde_json::from_slice(&frame).expect("response is JSON");
            assert_eq!(response["ok"], false);
        }
        assert!(read_frame(&mut responses).expect("read EOF").is_none());
    }

    #[test]
    fn desktop_response_budget_covers_media_extraction_and_cold_start() {
        assert!(DESKTOP_RESPONSE_TIMEOUT > std::time::Duration::from_secs(30));
        assert!(
            DESKTOP_START_TIMEOUT + DESKTOP_REQUEST_WRITE_TIMEOUT + DESKTOP_RESPONSE_TIMEOUT
                < std::time::Duration::from_secs(70)
        );
    }

    #[test]
    fn rejects_ipc_envelope_that_exceeds_limit_when_browser_frame_fits() {
        let mut request = local_rpc("download.create");
        if let BrowserRequestBody::Rpc(rpc) = &mut request.body {
            rpc.request.params = Some(serde_json::json!({"padding": ""}));
        } else {
            panic!("expected an RPC request");
        }

        let max_frame_size = MAX_MESSAGE_BYTES as usize;
        let base_len = serde_json::to_vec(&request)
            .expect("serialize browser request")
            .len();
        assert!(base_len < max_frame_size);

        if let BrowserRequestBody::Rpc(rpc) = &mut request.body {
            rpc.request.params = Some(serde_json::json!({
                "padding": "x".repeat(max_frame_size - base_len)
            }));
        }
        assert_eq!(
            serde_json::to_vec(&request)
                .expect("serialize maximum-sized browser request")
                .len(),
            max_frame_size
        );

        let ipc_request = super::ipc::DesktopIpcRequest {
            token: "t".repeat(32),
            request,
        };
        let Err(response) = serialize_desktop_ipc_request(&ipc_request) else {
            panic!("expected oversized IPC envelope to be rejected");
        };
        let BrowserResponseBody::Err(error) = response.body else {
            panic!("expected an error response");
        };
        assert_eq!(error.error.code, BrowserErrorCode::InvalidRequest);
    }

    #[test]
    fn times_out_if_desktop_stalls_while_receiving_request() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (mut client, _server) = tokio::io::duplex(1);
            let result =
                write_desktop_request(&mut client, &[0; 16], std::time::Duration::from_millis(5))
                    .await;
            assert!(matches!(result, Err(DesktopRequestWriteError::Timeout)));
        });
    }

    #[test]
    fn reads_complete_response_within_timeout_including_delayed_body() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (mut client, mut server) = tokio::io::duplex(256);
            let response = BrowserResponse::pong(None, "test".to_owned());
            let response_bytes = serde_json::to_vec(&response).expect("serialize response");
            let response_length = (response_bytes.len() as u32).to_le_bytes();
            let writer = tokio::spawn(async move {
                server
                    .write_all(&response_length)
                    .await
                    .expect("write response length");
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                server
                    .write_all(&response_bytes)
                    .await
                    .expect("write response body");
            });

            let received =
                read_desktop_response(&mut client, std::time::Duration::from_millis(200))
                    .await
                    .expect("read response");
            writer.await.expect("writer task");
            assert_eq!(received, response);
        });
    }

    #[test]
    fn times_out_if_desktop_stalls_after_response_length() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (mut client, mut server) = tokio::io::duplex(256);
            let response_bytes =
                serde_json::to_vec(&BrowserResponse::pong(None, "test".to_owned()))
                    .expect("serialize response");
            let response_length = (response_bytes.len() as u32).to_le_bytes();
            let writer = tokio::spawn(async move {
                server
                    .write_all(&response_length)
                    .await
                    .expect("write response length");
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                server
                    .write_all(&response_bytes)
                    .await
                    .expect("write response body");
            });

            let result =
                read_desktop_response(&mut client, std::time::Duration::from_millis(5)).await;
            writer.await.expect("writer task");
            assert!(matches!(result, Err(DesktopResponseReadError::Timeout)));
        });
    }

    fn local_rpc(method: &str) -> super::BrowserRequest {
        rpc_request(method, super::BrowserRpcTarget::Local)
    }

    fn remote_rpc(method: &str) -> super::BrowserRequest {
        rpc_request(
            method,
            super::BrowserRpcTarget::Remote {
                endpoint: "https://fetchx.example".to_owned(),
                credential_id: "target-credential".to_owned(),
            },
        )
    }

    fn rpc_request(method: &str, target: super::BrowserRpcTarget) -> super::BrowserRequest {
        super::BrowserRequest {
            version: PROTOCOL_VERSION,
            body: super::BrowserRequestBody::Rpc(BrowserRpcRequest {
                target,
                request: RpcRequest {
                    jsonrpc: "2.0".to_owned(),
                    id: Some(RpcId::Number(1)),
                    method: method.to_owned(),
                    params: None,
                },
            }),
        }
    }

    #[test]
    fn starts_desktop_for_all_local_requests_but_not_remote_requests() {
        assert!(can_launch_desktop_for(&local_rpc("download.create")));
        assert!(can_launch_desktop_for(&local_rpc("media.extractFormats")));
        assert!(can_launch_desktop_for(&local_rpc("media.addFormat")));
        assert!(can_launch_desktop_for(&local_rpc("system.discover")));
        assert!(can_launch_desktop_for(&local_rpc("download.list")));
        assert!(!can_launch_desktop_for(&remote_rpc("system.discover")));
    }

    #[test]
    fn starts_desktop_for_ping_and_legacy_download_requests() {
        let ping = super::BrowserRequest {
            version: PROTOCOL_VERSION,
            body: super::BrowserRequestBody::Ping,
        };
        let add_download = legacy_add_download();
        assert!(can_launch_desktop_for(&ping));
        assert!(can_launch_desktop_for(&add_download));
    }

    #[test]
    fn ambiguous_legacy_download_response_is_marked_unknown() {
        assert!(request_may_have_created_download(&local_rpc(
            "download.create"
        )));

        let legacy_request = legacy_add_download();
        let response = response_error(
            request_may_have_created_download(&legacy_request),
            BrowserErrorCode::DesktopUnavailable,
            "FetchX did not return a response.",
        );
        let BrowserResponseBody::Err(error) = response.body else {
            panic!("expected an error response");
        };
        assert_eq!(error.error.code, BrowserErrorCode::RequestOutcomeUnknown);

        let list_request = local_rpc("download.list");
        let response = response_error(
            request_may_have_created_download(&list_request),
            BrowserErrorCode::DesktopUnavailable,
            "FetchX did not return a response.",
        );
        let BrowserResponseBody::Err(error) = response.body else {
            panic!("expected an error response");
        };
        assert_eq!(error.error.code, BrowserErrorCode::DesktopUnavailable);
    }

    fn legacy_add_download() -> super::BrowserRequest {
        super::BrowserRequest {
            version: PROTOCOL_VERSION,
            body: super::BrowserRequestBody::AddDownload(
                fetchx_browser_protocol::AddDownloadRequest {
                    url: "https://example.com/file.zip".to_owned(),
                    request_id: None,
                    referer: None,
                    user_agent: None,
                    cookies: None,
                },
            ),
        }
    }

    #[test]
    fn finds_install_locations_around_native_host() {
        let host_path = PathBuf::from("FetchX")
            .join("resources")
            .join("engines")
            .join(if cfg!(windows) {
                "fetchx-native-host.exe"
            } else {
                "fetchx-native-host"
            });
        let candidates = desktop_executable_candidates(&host_path);
        let first_executable = if cfg!(windows) {
            "FetchX.exe"
        } else {
            "fetchx-desktop"
        };
        let second_executable = if cfg!(windows) {
            "fetchx-desktop.exe"
        } else {
            "FetchX"
        };
        let expected_directory = PathBuf::from("FetchX");
        assert!(
            candidates
                .iter()
                .any(|path| path == &expected_directory.join(first_executable))
        );
        assert!(
            candidates
                .iter()
                .any(|path| path == &expected_directory.join(second_executable))
        );
    }
}

fn response_error(
    may_have_created_download: bool,
    fallback_code: BrowserErrorCode,
    fallback_message: &'static str,
) -> BrowserResponse {
    if may_have_created_download {
        BrowserResponse::error(
            None,
            BrowserErrorCode::RequestOutcomeUnknown,
            "FetchX may have accepted the download, but confirmation was not received.",
        )
    } else {
        BrowserResponse::error(None, fallback_code, fallback_message)
    }
}

#[derive(Debug, thiserror::Error)]
enum HostError {
    #[error("native messaging framing error: {0}")]
    Framing(#[from] NativeMessagingError),
    #[error("Tokio runtime error: {0}")]
    Runtime(String),
}
