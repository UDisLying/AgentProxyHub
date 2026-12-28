use std::path::{Path, PathBuf};

pub fn config(root: &Path) -> PathBuf {
    root.join("v3/config")
}
pub fn runtime(root: &Path) -> PathBuf {
    root.join("v3/runtime")
}
