use serde::Serialize;
use std::{
    io::{self, Write},
    path::Path,
};

/// Replace a single committed document only after a successful write and sync.
pub fn persist(path: &Path, data: &(impl Serialize + ?Sized)) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| io::Error::other("配置目录缺失"))?,
    )?;
    serde_json::to_writer_pretty(file.as_file_mut(), data)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}
