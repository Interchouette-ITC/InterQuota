use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
    path::Path,
};

/// Acquires the single-instance lock, or returns None.
pub fn acquire() -> io::Result<Option<File>> {
    let config = dirs::config_dir()
        .ok_or_else(|| io::Error::other("Could not locate the configuration directory"))?;
    acquire_at(&config.join("InterQuota").join("ui.lock"))
}

fn acquire_at(path: &Path) -> io::Result<Option<File>> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Instance lock path has no parent"))?;
    std::fs::create_dir_all(parent)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_handle_holds_the_lock() {
        let directory = std::env::temp_dir().join(format!(
            "interquota-instance-lock-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = directory.join("ui.lock");
        let first = acquire_at(&path).unwrap().unwrap();
        assert!(acquire_at(&path).unwrap().is_none());
        drop(first);
        assert!(acquire_at(&path).unwrap().is_some());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
