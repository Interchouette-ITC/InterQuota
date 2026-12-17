//! Application data paths shared by the desktop, CLI, and MCP surfaces.

use std::path::{Path, PathBuf};

/// Environment override for the application data directory.
pub const HOME_ENV: &str = "INTERQUOTA_HOME";

/// Environment override for the SQLite database file.
pub const DATABASE_ENV: &str = "INTERQUOTA_DATABASE";

/// Resolves the application data directory, creating it when needed.
///
/// # Errors
/// Returns an error when the data directory cannot be located or created.
pub fn data_dir() -> Result<PathBuf, PathError> {
    resolve_data_dir(
        std::env::var_os(HOME_ENV).map(PathBuf::from),
        dirs::data_dir(),
    )
}

/// Resolves the SQLite database path used for accounts and history.
///
/// # Errors
/// Returns an error when the data directory cannot be located or created.
pub fn database_path() -> Result<PathBuf, PathError> {
    resolve_database_path(
        std::env::var_os(DATABASE_ENV).map(PathBuf::from),
        std::env::var_os(HOME_ENV).map(PathBuf::from),
        dirs::data_dir(),
    )
}

/// Restricts a database file to owner read/write on Unix (`0o600`).
///
/// No-op when the path is missing or the platform has no Unix modes.
///
/// # Errors
/// Returns an error when existing permissions cannot be changed.
pub fn restrict_database_file(path: &Path) -> Result<(), PathError> {
    if path.exists() {
        restrict_mode(path, 0o600)?;
    }
    Ok(())
}

/// Returns whether `path` exists on disk.
#[must_use]
pub fn path_exists(path: &Path) -> bool {
    path.exists()
}

fn resolve_data_dir(
    home_override: Option<PathBuf>,
    platform_data: Option<PathBuf>,
) -> Result<PathBuf, PathError> {
    if let Some(path) = home_override {
        std::fs::create_dir_all(&path).map_err(PathError::Create)?;
        restrict_mode(&path, 0o700)?;
        return Ok(path);
    }
    let path = platform_data
        .ok_or(PathError::MissingDataDir)?
        .join("InterQuota");
    std::fs::create_dir_all(&path).map_err(PathError::Create)?;
    restrict_mode(&path, 0o700)?;
    Ok(path)
}

fn resolve_database_path(
    database_override: Option<PathBuf>,
    home_override: Option<PathBuf>,
    platform_data: Option<PathBuf>,
) -> Result<PathBuf, PathError> {
    if let Some(path) = database_override {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(PathError::Create)?;
        }
        restrict_database_file(&path)?;
        return Ok(path);
    }
    let path = resolve_data_dir(home_override, platform_data)?.join("interquota.sqlite");
    restrict_database_file(&path)?;
    Ok(path)
}

fn restrict_mode(path: &Path, mode: u32) -> Result<(), PathError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path).map_err(PathError::Create)?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(mode);
        std::fs::set_permissions(path, permissions).map_err(PathError::Create)?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
    Ok(())
}

/// Errors raised while resolving `InterQuota` paths.
#[derive(Debug, thiserror::Error)]
pub enum PathError {
    /// The platform data directory could not be determined.
    #[error("could not locate the application data directory")]
    MissingDataDir,
    /// A required directory could not be created.
    #[error("could not create the application data directory: {0}")]
    Create(#[source] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_override_wins_over_home() {
        let path = resolve_database_path(
            Some(PathBuf::from("/tmp/custom.sqlite")),
            Some(PathBuf::from("/tmp/home")),
            None,
        )
        .unwrap();
        assert_eq!(path, PathBuf::from("/tmp/custom.sqlite"));
    }

    #[test]
    fn home_override_places_sqlite_under_home() {
        let home = std::env::temp_dir().join("interquota-paths-home");
        let _ = std::fs::remove_dir_all(&home);
        let path = resolve_database_path(None, Some(home.clone()), None).unwrap();
        assert_eq!(path, home.join("interquota.sqlite"));
        assert!(home.is_dir());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn data_dir_rejects_group_and_other_access() {
        use std::os::unix::fs::PermissionsExt;

        let home = std::env::temp_dir().join("interquota-paths-mode");
        let _ = std::fs::remove_dir_all(&home);
        let path = resolve_data_dir(Some(home.clone()), None).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn database_file_rejects_group_and_other_access() {
        use std::os::unix::fs::PermissionsExt;

        let home = std::env::temp_dir().join("interquota-paths-db-mode");
        let _ = std::fs::remove_dir_all(&home);
        let db = home.join("interquota.sqlite");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(&db, []).unwrap();
        std::fs::set_permissions(&db, PermissionsExt::from_mode(0o644)).unwrap();
        restrict_database_file(&db).unwrap();
        let mode = std::fs::metadata(&db).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&home);
    }
}
