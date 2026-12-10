//! Timestamps and a size cap for the log files launchd gives kb's background jobs.
//!
//! launchd only appends what a job prints, so the job does this itself. It is on only when
//! stdout or stderr *is* one of those files. systemd jobs log to the journal, which does both.

/// `text` with `stamp` at the start of each line; `line_start` carries over between writes.
#[cfg_attr(not(unix), allow(dead_code))]
fn stamped(text: &[u8], stamp: &str, line_start: &mut bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for part in text.split_inclusive(|byte| *byte == b'\n') {
        if *line_start {
            out.extend_from_slice(stamp.as_bytes());
        }
        out.extend_from_slice(part);
        *line_start = part.ends_with(b"\n");
    }
    out
}

#[cfg(unix)]
mod attached {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::thread::JoinHandle;

    use crate::config;

    const JOBS: &[&str] = &["kb-web", "kb-sync", "kb-remind"];
    const MAX_BYTES: u64 = 1024 * 1024;

    /// One redirected stream; dropping it puts the stream back and finishes writing.
    pub struct Stream {
        fd: RawFd,
        original: File,
        writer: Option<JoinHandle<()>>,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            let _ = std::io::stdout().flush();
            // SAFETY: both descriptors are open; this also closes our end of the pipe
            unsafe { libc::dup2(self.original.as_raw_fd(), self.fd) };
            if let Some(writer) = self.writer.take() {
                let _ = writer.join();
            }
        }
    }

    /// Keep the end of a full log in <log>.1 and start it again in place: launchd holds the file.
    fn rotate(log: &mut File, path: &Path) -> std::io::Result<()> {
        let size = log.metadata()?.len();
        if size < MAX_BYTES {
            return Ok(());
        }
        let mut tail = Vec::new();
        let mut whole = File::open(path)?;
        whole.seek(SeekFrom::Start(size - MAX_BYTES))?;
        whole.read_to_end(&mut tail)?;
        let mut aside = path.as_os_str().to_owned();
        aside.push(".1");
        std::fs::write(aside, tail)?;
        log.set_len(0)?;
        log.seek(SeekFrom::Start(0))?;
        Ok(())
    }

    fn log_of(stream: BorrowedFd, suffix: &str) -> Option<(File, PathBuf)> {
        let file = File::from(stream.try_clone_to_owned().ok()?);
        let info = file.metadata().ok()?;
        let logs = config::home().join("Library/Logs");
        let path = JOBS
            .iter()
            .map(|job| logs.join(format!("{job}{suffix}")))
            .find(|path| {
                std::fs::metadata(path)
                    .is_ok_and(|other| (other.dev(), other.ino()) == (info.dev(), info.ino()))
            })?;
        Some((file, path))
    }

    fn redirect(stream: BorrowedFd, suffix: &str) -> Option<Stream> {
        let (original, path) = log_of(stream, suffix)?;
        let mut log = original.try_clone().ok()?;
        let (mut reader, pipe) = std::io::pipe().ok()?;
        let fd = stream.as_raw_fd();
        // SAFETY: both descriptors are open
        if unsafe { libc::dup2(pipe.as_raw_fd(), fd) } < 0 {
            return None;
        }
        let writer = std::thread::spawn(move || {
            let (mut chunk, mut line_start) = ([0; 4096], true);
            while let Ok(read @ 1..) = reader.read(&mut chunk) {
                let stamp = chrono::Local::now()
                    .format("%Y-%m-%dT%H:%M:%S%:z ")
                    .to_string();
                // a log that cannot be rotated or written must not stop the job
                let _ = rotate(&mut log, &path);
                let _ = log.write_all(&super::stamped(&chunk[..read], &stamp, &mut line_start));
            }
        });
        Some(Stream {
            fd,
            original,
            writer: Some(writer),
        })
    }

    pub fn attach() -> Vec<Stream> {
        let out = redirect(std::io::stdout().as_fd(), ".log");
        let err = redirect(std::io::stderr().as_fd(), ".err.log");
        [out, err].into_iter().flatten().collect()
    }
}

#[cfg(unix)]
pub use attached::attach;

#[cfg(not(unix))]
pub fn attach() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_each_line_once_however_it_is_written() {
        let mut start = true;
        let mut out = stamped(b"one\ntw", "T ", &mut start);
        out.extend(stamped(b"o\nthree\n", "T ", &mut start));
        assert_eq!(out, b"T one\nT two\nT three\n");
        assert!(start);
    }
}
