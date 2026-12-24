//! Keep the previous file readable until the replacement is complete.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    stage(path, |file| file.write_all(bytes))
}

fn stage(path: &Path, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent directory"))?;
    fs::create_dir_all(dir)?;
    if path.is_symlink() {
        return Err(io::Error::other("Refusing to replace a symbolic link"));
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    write(temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_write_keeps_the_previous_file_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("presets.json");
        replace(&path, b"previous").unwrap();
        assert!(
            stage(&path, |f| {
                f.write_all(b"partial")?;
                Err(io::Error::other("disk full"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        replace(&path, b"complete").unwrap();
        assert_eq!(fs::read(path).unwrap(), b"complete");
    }
}
