#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const UPDATES_DIR: &str = "updates";
pub const PENDING_DIR: &str = "pending";
pub const PENDING_META_FILE: &str = "pending.json";
pub const INSTALL_RESULT_FILE: &str = "update-result.json";
pub const INSTALL_LOG_FILE: &str = "update-install.log";
pub const HELPER_EXE_NAME: &str = "aph-updater.exe";
pub const SINGLE_INSTANCE_MUTEX_NAME: &str = r"Local\AgentProxyHub.SingleInstance";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffMode {
    ImmediateRestart,
    SilentOnExit,
}

impl HandoffMode {
    pub fn as_arg(self) -> &'static str {
        match self {
            Self::ImmediateRestart => "restart",
            Self::SilentOnExit => "silent-on-exit",
        }
    }

    pub fn from_arg(value: &str) -> Option<Self> {
        match value {
            "restart" => Some(Self::ImmediateRestart),
            "silent-on-exit" => Some(Self::SilentOnExit),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingUpdateRecord {
    pub version: String,
    pub current_version: String,
    pub installer_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub notes: String,
    pub pub_date: Option<String>,
    pub release_url: String,
    pub install_on_exit: bool,
    pub downloaded_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallResult {
    pub version: String,
    pub exit_code: Option<i32>,
    pub message: String,
    pub log_path: String,
    pub created_at: u64,
}

// Published bundles use three numeric release components. Reject anything
// else, including ambiguous leading zeroes, before staging or launching.
pub fn strictly_newer(current: &str, target: &str) -> bool {
    fn release(text: &str) -> Option<[u64; 3]> {
        let mut fields = text.split('.');
        let mut components = [0; 3];
        for slot in &mut components {
            let part = fields.next()?;
            if part.is_empty()
                || (part.len() > 1 && part.starts_with('0'))
                || !part.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        fields.next().is_none().then_some(components)
    }
    matches!((release(current),release(target)),(Some(from),Some(to)) if to>from)
}

pub fn updates_root(data_dir: &Path) -> PathBuf {
    data_dir.join(UPDATES_DIR)
}

pub fn pending_dir(data_dir: &Path) -> PathBuf {
    updates_root(data_dir).join(PENDING_DIR)
}

pub fn pending_meta_path(data_dir: &Path) -> PathBuf {
    updates_root(data_dir).join(PENDING_META_FILE)
}

pub fn install_result_path(data_dir: &Path) -> PathBuf {
    updates_root(data_dir).join(INSTALL_RESULT_FILE)
}

pub fn install_log_path(data_dir: &Path) -> PathBuf {
    updates_root(data_dir).join(INSTALL_LOG_FILE)
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("更新目录缺失"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(temp.as_file_mut(), value)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

pub fn read_pending_record(data_dir: &Path) -> Option<PendingUpdateRecord> {
    let raw = fs::read(pending_meta_path(data_dir)).ok()?;
    serde_json::from_slice(&raw).ok()
}

pub fn write_pending_record(data_dir: &Path, record: &PendingUpdateRecord) -> io::Result<()> {
    write_json_atomic(&pending_meta_path(data_dir), record)
}

pub fn clear_pending_artifacts(data_dir: &Path) {
    let _ = fs::remove_file(pending_meta_path(data_dir));
    let _ = fs::remove_dir_all(pending_dir(data_dir));
}

pub fn write_install_result(data_dir: &Path, result: &UpdateInstallResult) -> io::Result<()> {
    write_json_atomic(&install_result_path(data_dir), result)
}

pub fn consume_install_result(data_dir: &Path) -> Option<UpdateInstallResult> {
    let path = install_result_path(data_dir);
    let raw = fs::read(&path).ok()?;
    let _ = fs::remove_file(&path);
    serde_json::from_slice(&raw).ok()
}

/// Pure-Rust FIPS 180-4 SHA-256 implementation so `aph-updater` stays zero-extra-dependency
/// and `Cargo.lock` remains untouched.
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_bits: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buffer_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, mut input: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((input.len() as u64) * 8);
        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(input.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&input[..take]);
            self.buffer_len += take;
            input = &input[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffer_len = 0;
            }
        }
        while input.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&input[..64]);
            self.compress(&block);
            input = &input[64..];
        }
        if !input.is_empty() {
            self.buffer[..input.len()].copy_from_slice(input);
            self.buffer_len = input.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        let total_bits = self.total_bits;
        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;
        if self.buffer_len > 56 {
            for b in &mut self.buffer[self.buffer_len..64] {
                *b = 0;
            }
            let block = self.buffer;
            self.compress(&block);
            self.buffer_len = 0;
        }
        for b in &mut self.buffer[self.buffer_len..56] {
            *b = 0;
        }
        self.buffer[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write as _;
            let _ = write!(out, "{word:08x}");
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        let next = [a, b, c, d, e, f, g, h];
        for (slot, delta) in self.state.iter_mut().zip(next) {
            *slot = slot.wrapping_add(delta);
        }
    }
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize_hex()
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

#[cfg(test)]
mod tests {
    #[test]
    fn upgrade_targets_are_strict_numeric_releases() {
        for bad in [
            "",
            "3.9.0",
            "3.8.99",
            "2.0.0",
            "v4.0.0",
            "4.0",
            "04.0.0",
            "4.0.0-rc.1",
            "4.0.0.0",
            "4.0.0/..",
            "18446744073709551616.0.0",
        ] {
            assert!(!super::strictly_newer("3.9.0", bad));
        }
        assert!(super::strictly_newer("3.9.0", "3.10.0"));
        assert!(!super::strictly_newer("3.10.0", "3.10.0"));
        assert!(!super::strictly_newer("broken", "3.10.0"));
    }

    use super::*;

    #[test]
    fn sha256_matches_nist_standard_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn pending_record_and_install_result_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let record = PendingUpdateRecord {
            version: "2.3.0".into(),
            current_version: "2.2.1".into(),
            installer_path: r"C:\Temp\setup.exe".into(),
            sha256: "deadbeef".into(),
            size_bytes: 12345,
            notes: "release notes".into(),
            pub_date: Some("2026-12-22T00:00:00Z".into()),
            release_url: "https://github.com/UDisLying/AgentProxyHub/releases/tag/v2.3.0".into(),
            install_on_exit: true,
            downloaded_at: 1_700_000_000,
        };
        write_pending_record(dir.path(), &record).unwrap();
        assert_eq!(read_pending_record(dir.path()), Some(record));

        let result = UpdateInstallResult {
            version: "2.3.0".into(),
            exit_code: Some(1),
            message: "安装已取消".into(),
            log_path: install_log_path(dir.path()).to_string_lossy().into_owned(),
            created_at: 1_700_000_010,
        };
        write_install_result(dir.path(), &result).unwrap();
        assert_eq!(consume_install_result(dir.path()), Some(result));
        assert_eq!(consume_install_result(dir.path()), None);
    }
}
