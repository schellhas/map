//! Positional file I/O that does not touch a shared cursor, so one `File` can be used by many threads.

use std::fs::File;
use std::io;

/// Fill `buf` from `file` starting at `offset`.
///
/// # Errors
/// I/O failures, including a file that ends before `buf` is full.
#[cfg(unix)]
pub fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
}

/// Write all of `buf` to `file` starting at `offset`.
///
/// # Errors
/// I/O failures.
#[cfg(unix)]
pub fn write_all_at(file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, buf, offset)
}

/// Fill `buf` from `file` starting at `offset`.
///
/// # Errors
/// I/O failures, including a file that ends before `buf` is full.
#[cfg(windows)]
pub fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;

    let mut done = 0;
    while done < buf.len() {
        let read = file.seek_read(&mut buf[done..], offset + done as u64)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        done += read;
    }
    Ok(())
}

/// Write all of `buf` to `file` starting at `offset`.
///
/// # Errors
/// I/O failures.
#[cfg(windows)]
pub fn write_all_at(file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;

    let mut done = 0;
    while done < buf.len() {
        let written = file.seek_write(&buf[done..], offset + done as u64)?;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        done += written;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn writes_and_reads_at_offsets() {
        let dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("positional.bin");
        let mut file = File::create(&path).unwrap();
        file.write_all(&[0; 16]).unwrap();
        drop(file);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        write_all_at(&file, &[1, 2, 3], 5).unwrap();
        let mut buf = [0; 5];
        read_exact_at(&file, &mut buf, 4).unwrap();
        assert_eq!(buf, [0, 1, 2, 3, 0]);
        assert!(read_exact_at(&file, &mut [0; 4], 14).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
