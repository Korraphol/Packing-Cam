//! Persistent log file for release builds. A `windows_subsystem = "windows"` binary has
//! no console, so without this every `tracing` message is lost.

use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::Mutex;

pub const LOG_FILE_NAME: &str = "packing-cam.log";
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Renames `packing-cam.log` to `packing-cam.log.1` (replacing the previous backup)
/// once it grows past 5 MB, so at most ~10 MB of logs are kept.
pub fn rotate_if_large(log_dir: &Path) {
    let current = log_dir.join(LOG_FILE_NAME);
    let too_large = fs::symlink_metadata(&current)
        .map(|m| m.is_file() && m.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    if too_large {
        let _ = fs::rename(&current, log_dir.join(format!("{LOG_FILE_NAME}.1")));
    }
}

pub fn init(log_dir: &Path) {
    if cfg!(debug_assertions) {
        let _ = tracing_subscriber::fmt().try_init();
        return;
    }

    let _ = fs::create_dir_all(log_dir);
    rotate_if_large(log_dir);
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_dir.join(LOG_FILE_NAME))
    {
        Ok(file) => {
            let _ = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(Mutex::new(file))
                .try_init();
        }
        Err(_) => {
            let _ = tracing_subscriber::fmt().try_init();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_if_large_keeps_one_backup() {
        let dir = std::env::temp_dir().join(format!("packing-cam-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(dir.join(LOG_FILE_NAME), b"small").unwrap();
        rotate_if_large(&dir);
        assert!(dir.join(LOG_FILE_NAME).exists());

        let big = vec![b'x'; (MAX_LOG_BYTES + 1) as usize];
        fs::write(dir.join(LOG_FILE_NAME), &big).unwrap();
        rotate_if_large(&dir);
        assert!(!dir.join(LOG_FILE_NAME).exists());
        assert_eq!(
            fs::metadata(dir.join(format!("{LOG_FILE_NAME}.1"))).unwrap().len(),
            big.len() as u64
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
