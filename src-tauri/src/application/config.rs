use crate::adapters::storage::settings::{self, AppSettings};
use std::{
    io,
    path::Path,
    sync::{Mutex, MutexGuard},
};

// One application instance. Serialize read-modify-write across commands and background jobs.
// Acquire before manager locks, never while holding a watcher's state or across an await.
static WRITE: Mutex<()> = Mutex::new(());
pub fn lock() -> io::Result<MutexGuard<'static, ()>> {
    WRITE
        .lock()
        .map_err(|_| io::Error::other("配置写入锁异常，请重启应用。"))
}

pub fn update(dir: &Path, change: impl FnOnce(&mut AppSettings)) -> io::Result<()> {
    let _guard = lock()?;
    let mut next = settings::load(dir)?;
    change(&mut next);
    settings::save(dir, &next)
}
