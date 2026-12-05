//! Desktop IPC state file reading and shared types.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use fetchx_browser_protocol::BrowserRequest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const APP_DATA_DIR: &str = "com.fetchx.desktop";
const STATE_FILE_NAME: &str = "browser-ipc.json";
const MAX_STATE_FILE_BYTES: u64 = 4096;

/// State file content written by the desktop on startup.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DesktopState {
    /// Loopback TCP port the browser-integration server is listening on.
    pub port: u16,
    /// Per-session opaque token.  Must be sent with every request.
    /// Never logged; never included in responses to the browser.
    pub token: String,
    /// App version string for the handshake.
    pub app_version: String,
}

/// A request forwarded from the native host to the desktop IPC server.
/// The token authenticates the request as originating from the local native host.
#[derive(Debug, Serialize, Deserialize)]
pub struct DesktopIpcRequest {
    /// Session token.  Validated server-side; never echoed to the browser.
    pub token: String,
    /// The original browser request.
    pub request: BrowserRequest,
}

#[derive(Debug, Error)]
pub enum StateFileError {
    #[error("state file not found — is FetchX running?")]
    NotFound,
    #[error("state file could not be read: {0}")]
    Io(#[source] std::io::Error),
    #[error("state file contents are invalid")]
    Invalid,
    #[cfg(unix)]
    #[error("state file permissions are not private")]
    InsecurePermissions,
}

/// Returns the expected path of the desktop browser-IPC state file.
///
/// The file lives in the platform's per-user app-data directory so it is
/// inaccessible to other OS users.
pub fn state_file_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        windows_state_file_path(
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            std::env::var_os("APPDATA").map(PathBuf::from),
            std::env::var_os("USERPROFILE").map(PathBuf::from),
            std::env::var_os("HOME").map(PathBuf::from),
            std::env::temp_dir(),
        )
    }
    #[cfg(target_os = "linux")]
    {
        linux_state_file_path(
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }
    #[cfg(target_os = "macos")]
    {
        macos_state_file_path(std::env::var_os("HOME").map(PathBuf::from))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

fn app_state_file(base_dir: PathBuf) -> PathBuf {
    base_dir.join(APP_DATA_DIR).join(STATE_FILE_NAME)
}

#[cfg(any(target_os = "windows", test))]
fn windows_state_file_path(
    local_app_data: Option<PathBuf>,
    roaming_app_data: Option<PathBuf>,
    user_profile: Option<PathBuf>,
    home: Option<PathBuf>,
    temp_dir: PathBuf,
) -> Option<PathBuf> {
    let candidates = [
        local_app_data.map(app_state_file),
        roaming_app_data.map(app_state_file),
        user_profile.map(|path| path.join(".fetchx").join(STATE_FILE_NAME)),
        home.map(|path| path.join(".fetchx").join(STATE_FILE_NAME)),
        Some(app_state_file(temp_dir)),
    ];
    let mut first_candidate = None;

    for candidate in candidates.into_iter().flatten() {
        if first_candidate.is_none() {
            first_candidate = Some(candidate.clone());
        }
        if candidate.exists() {
            return Some(candidate);
        }
    }

    first_candidate
}

#[cfg(any(target_os = "linux", test))]
fn linux_state_file_path(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base_dir = xdg_data_home
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".local").join("share"))
        })?;
    Some(app_state_file(base_dir))
}

#[cfg(any(target_os = "macos", test))]
fn macos_state_file_path(home: Option<PathBuf>) -> Option<PathBuf> {
    home.map(|path| {
        path.join("Library")
            .join("Application Support")
            .join(APP_DATA_DIR)
            .join(STATE_FILE_NAME)
    })
}

/// Reads and parses the desktop state file.
pub fn read_desktop_state() -> Result<DesktopState, StateFileError> {
    let path = state_file_path().ok_or(StateFileError::NotFound)?;
    let file = open_state_file(&path)?;
    validate_state_file_permissions(&file)?;
    let contents = read_bounded_state_file(file)?;
    parse_desktop_state(&contents)
}

fn open_state_file(path: &Path) -> Result<File, StateFileError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            StateFileError::NotFound
        } else {
            StateFileError::Io(e)
        }
    })?;
    if !metadata.file_type().is_file() {
        return Err(StateFileError::Invalid);
    }

    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            StateFileError::NotFound
        } else {
            StateFileError::Io(e)
        }
    })?;
    if !file.metadata().map_err(StateFileError::Io)?.is_file() {
        return Err(StateFileError::Invalid);
    }
    Ok(file)
}

fn validate_state_file_permissions(file: &File) -> Result<(), StateFileError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let permissions = file.metadata().map_err(StateFileError::Io)?.permissions();
        if permissions.mode() & 0o077 != 0 {
            return Err(StateFileError::InsecurePermissions);
        }
    }
    #[cfg(not(unix))]
    let _ = file;

    Ok(())
}

fn read_bounded_state_file(reader: impl Read) -> Result<String, StateFileError> {
    let mut contents = String::new();
    let mut limited_reader = reader.take(MAX_STATE_FILE_BYTES + 1);
    limited_reader
        .read_to_string(&mut contents)
        .map_err(StateFileError::Io)?;
    if contents.len() as u64 > MAX_STATE_FILE_BYTES {
        return Err(StateFileError::Invalid);
    }
    Ok(contents)
}

fn parse_desktop_state(contents: &str) -> Result<DesktopState, StateFileError> {
    let state: DesktopState =
        serde_json::from_str(contents).map_err(|_| StateFileError::Invalid)?;
    if state.port == 0
        || state.token.len() != 32
        || !state.token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(StateFileError::Invalid);
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, path::PathBuf};

    #[cfg(unix)]
    use std::fs::OpenOptions;

    use super::{
        MAX_STATE_FILE_BYTES, StateFileError, app_state_file, linux_state_file_path,
        macos_state_file_path, open_state_file, parse_desktop_state, read_bounded_state_file,
        windows_state_file_path,
    };

    #[cfg(unix)]
    use super::validate_state_file_permissions;

    #[test]
    fn linux_state_path_uses_app_local_data_directory() {
        let xdg_data_home = std::env::temp_dir().join("fetchx-xdg-data");
        let home = std::env::temp_dir().join("fetchx-home");
        assert_eq!(
            linux_state_file_path(Some(xdg_data_home.clone()), Some(home.clone())),
            Some(app_state_file(xdg_data_home))
        );
        assert_eq!(
            linux_state_file_path(None, Some(home.clone())),
            Some(app_state_file(home.join(".local").join("share")))
        );
        assert_eq!(linux_state_file_path(None, None), None);
    }

    #[test]
    fn linux_state_path_ignores_relative_data_directories() {
        let home = std::env::temp_dir().join("fetchx-home");
        assert_eq!(
            linux_state_file_path(Some(PathBuf::from("relative-data")), Some(home.clone())),
            Some(app_state_file(home.join(".local").join("share")))
        );
        assert_eq!(
            linux_state_file_path(Some(PathBuf::from("relative-data")), None),
            None
        );
    }

    #[test]
    fn macos_state_path_uses_application_support_directory() {
        assert_eq!(
            macos_state_file_path(Some(PathBuf::from("/Users/user"))),
            Some(PathBuf::from(
                "/Users/user/Library/Application Support/com.fetchx.desktop/browser-ipc.json"
            ))
        );
        assert_eq!(macos_state_file_path(None), None);
    }

    #[test]
    fn windows_state_path_matches_desktop_fallback_locations() {
        let root = std::env::temp_dir().join(format!(
            "fetchx-native-host-state-paths-{}",
            std::process::id()
        ));
        let user_profile = root.join("profile");
        let expected = user_profile.join(".fetchx").join("browser-ipc.json");

        assert_eq!(
            windows_state_file_path(None, None, Some(user_profile), None, root.join("temp"),),
            Some(expected)
        );
        assert_eq!(
            windows_state_file_path(None, None, None, None, root.join("temp")),
            Some(
                root.join("temp")
                    .join("com.fetchx.desktop")
                    .join("browser-ipc.json")
            )
        );
    }

    #[test]
    fn state_file_is_bounded_and_validated() {
        let oversized = Cursor::new(vec![b' '; (MAX_STATE_FILE_BYTES + 1) as usize]);
        assert!(matches!(
            read_bounded_state_file(oversized),
            Err(StateFileError::Invalid)
        ));

        assert!(matches!(
            parse_desktop_state(
                r#"{"port":0,"token":"00000000000000000000000000000000","app_version":"1"}"#
            ),
            Err(StateFileError::Invalid)
        ));
        assert!(matches!(
            parse_desktop_state(r#"{"port":1234,"token":"bad","app_version":"1"}"#),
            Err(StateFileError::Invalid)
        ));
        assert!(
            parse_desktop_state(
                r#"{"port":1234,"token":"00000000000000000000000000000000","app_version":"1"}"#
            )
            .is_ok()
        );
    }

    #[test]
    fn state_file_rejects_non_regular_paths() {
        let path = std::env::temp_dir().join(format!(
            "fetchx-native-host-state-file-type-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        assert!(matches!(
            open_state_file(&path),
            Err(StateFileError::Invalid)
        ));
        std::fs::remove_dir_all(path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn state_file_rejects_group_or_world_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!(
            "fetchx-native-host-state-permissions-{}",
            std::process::id()
        ));
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.set_permissions(std::fs::Permissions::from_mode(0o644))
            .unwrap();
        assert!(matches!(
            validate_state_file_permissions(&file),
            Err(StateFileError::InsecurePermissions)
        ));

        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .unwrap();
        assert!(validate_state_file_permissions(&file).is_ok());

        drop(file);
        std::fs::remove_file(path).unwrap();
    }
}
