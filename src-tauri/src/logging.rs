//! Persistent log file for release builds. A `windows_subsystem = "windows"` binary has
//! no console, so without this every `tracing` message is lost.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const LOG_FILE_NAME: &str = "packing-cam.log";
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Renames `packing-cam.log` to `packing-cam.log.1` (replacing the previous backup)
/// once it grows past 5 MB, so at most ~10 MB of logs are kept.
pub fn rotate_if_large(log_dir: &Path) {
    rotate_if_large_at(log_dir, MAX_LOG_BYTES);
}

fn rotate_if_large_at(log_dir: &Path, max_bytes: u64) {
    let current = log_dir.join(LOG_FILE_NAME);
    let too_large = fs::symlink_metadata(&current)
        .map(|m| m.is_file() && m.len() > max_bytes)
        .unwrap_or(false);
    if too_large {
        let _ = fs::rename(&current, log_dir.join(format!("{LOG_FILE_NAME}.1")));
    }
}

struct RotatingLogWriter {
    log_dir: PathBuf,
    file: File,
    written: u64,
    max_bytes: u64,
}

impl RotatingLogWriter {
    fn open(log_dir: &Path, max_bytes: u64) -> std::io::Result<Self> {
        fs::create_dir_all(log_dir)?;
        rotate_if_large_at(log_dir, max_bytes);
        let path = log_dir.join(LOG_FILE_NAME);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            log_dir: log_dir.to_path_buf(),
            file,
            written,
            max_bytes,
        })
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        let _ = self.file.flush();
        let current = self.log_dir.join(LOG_FILE_NAME);
        let backup = self.log_dir.join(format!("{LOG_FILE_NAME}.1"));
        let placeholder = OpenOptions::new().create(true).append(true).open(&current)?;
        let old = std::mem::replace(&mut self.file, placeholder);
        drop(old);
        let _ = fs::rename(&current, &backup);
        self.file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&current)?;
        self.written = 0;
        Ok(())
    }
}

impl Write for RotatingLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(buf)?;
        self.written = self.written.saturating_add(n as u64);
        if self.written > self.max_bytes {
            let _ = self.rotate();
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

pub fn init(log_dir: &Path) {
    if cfg!(debug_assertions) {
        let _ = tracing_subscriber::fmt().try_init();
        return;
    }

    match RotatingLogWriter::open(log_dir, MAX_LOG_BYTES) {
        Ok(writer) => {
            let _ = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(Mutex::new(writer))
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

    #[test]
    fn rotating_log_writer_rotates_during_runtime() {
        let dir = std::env::temp_dir().join(format!("packing-cam-log-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let mut writer = RotatingLogWriter::open(&dir, 32).unwrap();
        writer.write_all(&[b'a'; 20]).unwrap();
        assert!(!dir.join(format!("{LOG_FILE_NAME}.1")).exists());

        writer.write_all(&[b'b'; 20]).unwrap();
        assert!(dir.join(format!("{LOG_FILE_NAME}.1")).exists());
        assert_eq!(fs::metadata(dir.join(LOG_FILE_NAME)).unwrap().len(), 0);

        writer.write_all(b"fresh").unwrap();
        writer.flush().unwrap();
        assert_eq!(fs::read(dir.join(LOG_FILE_NAME)).unwrap(), b"fresh");

        let _ = fs::remove_dir_all(&dir);
    }
}
