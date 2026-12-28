use crate::adapters::windows::uwp as uwp_helper;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::Mutex,
};
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    },
    UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO},
};

const MAX_LOGO_BYTES: u64 = 512 * 1024;
const EXTRACT_SIZE: i32 = 48;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentIconRequest {
    pub key: String,
    #[serde(default)]
    pub exe_path: String,
    #[serde(default)]
    pub is_uwp: bool,
    #[serde(default)]
    pub uwp_package_name: String,
    #[serde(default)]
    pub uwp_aumid: String,
}

#[derive(Default)]
pub struct IconCache {
    entries: Mutex<HashMap<String, Option<String>>>,
}

impl IconCache {
    pub fn resolve_batch(&self, requests: Vec<AgentIconRequest>) -> HashMap<String, String> {
        let mut results = HashMap::new();
        for req in requests {
            if req.key.trim().is_empty() {
                continue;
            }
            let cache_key = format!(
                "{}|{}|{}|{}",
                req.is_uwp as u8,
                req.exe_path.trim().to_ascii_lowercase(),
                req.uwp_package_name.trim().to_ascii_lowercase(),
                req.uwp_aumid.trim().to_ascii_lowercase(),
            );
            let cached = self
                .entries
                .lock()
                .ok()
                .and_then(|map| map.get(&cache_key).cloned());
            let resolved = match cached {
                Some(hit) => hit,
                None => {
                    let extracted = extract_agent_icon(&req);
                    if let Ok(mut map) = self.entries.lock() {
                        map.insert(cache_key, extracted.clone());
                    }
                    extracted
                }
            };
            if let Some(url) = resolved {
                results.insert(req.key, url);
            }
        }
        results
    }
}

fn extract_agent_icon(req: &AgentIconRequest) -> Option<String> {
    let exe_trimmed = req.exe_path.trim();
    let exe_path = if exe_trimmed.is_empty() {
        None
    } else {
        Some(Path::new(exe_trimmed))
    };

    // Determine UWP package info (from explicit flag, package name, or AppExecLink alias).
    let alias_info = exe_path.and_then(uwp_helper::resolve_app_exec_alias);
    let uwp_family = if !req.uwp_package_name.trim().is_empty() {
        Some(req.uwp_package_name.trim().to_owned())
    } else {
        alias_info
            .as_ref()
            .map(|info| info.package_family_name.clone())
    };

    if req.is_uwp || uwp_family.is_some() {
        if let Some(family) = uwp_family.as_deref() {
            if let Some(pkg) = uwp_helper::resolve_package(family) {
                if let Some(data_url) = extract_uwp_logo(Path::new(&pkg.install_location)) {
                    return Some(data_url);
                }
                let pkg_exe = Path::new(&pkg.executable_path);
                if pkg_exe.is_file() {
                    if let Some(data_url) = extract_exe_icon(pkg_exe) {
                        return Some(data_url);
                    }
                }
            }
        }
        if let Some(alias) = alias_info {
            if alias.executable_path.is_file() {
                if let Some(data_url) = extract_exe_icon(&alias.executable_path) {
                    return Some(data_url);
                }
            }
        }
    }

    if let Some(path) = exe_path {
        if path.is_file() {
            return extract_exe_icon(path);
        }
    }
    None
}

fn extract_uwp_logo(install_dir: &Path) -> Option<String> {
    let manifest_path = install_dir.join("AppxManifest.xml");
    let xml = fs::read_to_string(&manifest_path).ok()?;
    let rel_candidates = parse_manifest_logo_paths(&xml);
    for rel in rel_candidates {
        if let Some(file) = pick_best_uwp_logo_file(install_dir, &rel) {
            let meta = fs::metadata(&file).ok()?;
            if meta.len() == 0 || meta.len() > MAX_LOGO_BYTES {
                continue;
            }
            if let Ok(bytes) = fs::read(&file) {
                if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Some(format!("data:image/png;base64,{}", encode_base64(&bytes)));
                }
            }
        }
    }
    None
}

fn parse_manifest_logo_paths(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    for attr in [
        "Square44x44Logo",
        "Square150x150Logo",
        "Square71x71Logo",
        "Logo",
    ] {
        if let Some(val) = find_xml_attr_value(xml, attr) {
            let clean = val.trim().replace('/', "\\");
            if !clean.is_empty() && !out.contains(&clean) {
                out.push(clean);
            }
        }
    }
    out
}

fn find_xml_attr_value<'a>(xml: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = xml.find(&needle)? + needle.len();
    let rest = &xml[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn pick_best_uwp_logo_file(install_dir: &Path, relative_logo: &str) -> Option<PathBuf> {
    let target = install_dir.join(relative_logo);
    let parent = target.parent()?;
    let stem = target.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let ext = target
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "png".into());

    let mut matches: Vec<(i32, PathBuf)> = Vec::new();
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if file_ext != ext && file_ext != "png" {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if file_name == format!("{stem}.{file_ext}") {
                matches.push((10, path));
                continue;
            }
            let prefix = format!("{stem}.");
            if let Some(rest) = file_name.strip_prefix(&prefix) {
                let score = score_uwp_variant(rest);
                if score > 0 {
                    matches.push((score, path));
                }
            }
        }
    }

    matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    if let Some((_, best)) = matches.into_iter().next() {
        return Some(best);
    }
    if target.is_file() {
        return Some(target);
    }
    None
}

fn score_uwp_variant(variant_with_ext: &str) -> i32 {
    // Reject light-only/contrast variants unless nothing else matches.
    if variant_with_ext.contains("contrast-white") || variant_with_ext.contains("contrast-black") {
        return 1;
    }
    if variant_with_ext.contains("targetsize-48_altform-unplated") {
        return 100;
    }
    if variant_with_ext.contains("targetsize-64_altform-unplated") {
        return 96;
    }
    if variant_with_ext.contains("targetsize-48_altform-lightunplated") {
        return 92;
    }
    if variant_with_ext.contains("targetsize-48") {
        return 90;
    }
    if variant_with_ext.contains("targetsize-64") {
        return 86;
    }
    if variant_with_ext.contains("targetsize-32") {
        return 80;
    }
    if variant_with_ext.contains("targetsize-256") {
        return 75;
    }
    if variant_with_ext.contains("targetsize-96") {
        return 72;
    }
    if variant_with_ext.contains("scale-200") {
        return 68;
    }
    if variant_with_ext.contains("scale-150") {
        return 64;
    }
    if variant_with_ext.contains("scale-125") {
        return 60;
    }
    if variant_with_ext.contains("scale-100") {
        return 56;
    }
    if variant_with_ext.contains("scale-400") {
        return 52;
    }
    if variant_with_ext.contains("targetsize-24") {
        return 44;
    }
    if variant_with_ext.contains("targetsize-16") {
        return 30;
    }
    15
}

struct IconGuard(HICON);
impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

fn extract_exe_icon(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut icon: HICON = null_mut();
    let mut icon_id: u32 = 0;
    let extracted = unsafe {
        PrivateExtractIconsW(
            wide.as_ptr(),
            0,
            EXTRACT_SIZE,
            EXTRACT_SIZE,
            &mut icon,
            &mut icon_id,
            1,
            0,
        )
    };
    if extracted == 0 || extracted == u32::MAX || icon.is_null() {
        return None;
    }
    let _icon_guard = IconGuard(icon);

    let mut info = ICONINFO {
        fIcon: 0,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: null_mut(),
        hbmColor: null_mut(),
    };
    if unsafe { GetIconInfo(icon, &mut info) } == 0 {
        return None;
    }
    let _mask_guard = BitmapGuard(info.hbmMask);
    let _color_guard = BitmapGuard(info.hbmColor);
    if info.hbmColor.is_null() {
        return None;
    }

    let mut bmp = BITMAP {
        bmType: 0,
        bmWidth: 0,
        bmHeight: 0,
        bmWidthBytes: 0,
        bmPlanes: 0,
        bmBitsPixel: 0,
        bmBits: null_mut(),
    };
    if unsafe {
        GetObjectW(
            info.hbmColor,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut bmp as *mut BITMAP).cast(),
        )
    } == 0
    {
        return None;
    }
    let width = bmp.bmWidth;
    let height = bmp.bmHeight;
    if width <= 0 || height <= 0 || width > 256 || height > 256 {
        return None;
    }

    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    if dc.is_null() {
        return None;
    }
    let _dc_guard = DcGuard(dc);

    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [unsafe { std::mem::zeroed() }],
    };

    let pixel_count = (width as usize) * (height as usize);
    let mut bgra = vec![0u8; pixel_count * 4];
    let lines = unsafe {
        GetDIBits(
            dc,
            info.hbmColor,
            0,
            height as u32,
            bgra.as_mut_ptr().cast(),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return None;
    }

    let mut mask_bgra: Option<Vec<u8>> = None;
    let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha && !info.hbmMask.is_null() {
        let mut mask_buf = vec![0u8; pixel_count * 4];
        let mut mask_bi = bi;
        let mask_lines = unsafe {
            GetDIBits(
                dc,
                info.hbmMask,
                0,
                height as u32,
                mask_buf.as_mut_ptr().cast(),
                &mut mask_bi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            mask_bgra = Some(mask_buf);
        }
    }

    let rgba = bgra_to_rgba(bgra, mask_bgra.as_deref());
    let png = encode_rgba_png(width as u32, height as u32, &rgba);
    Some(format!("data:image/png;base64,{}", encode_base64(&png)))
}

fn bgra_to_rgba(mut bgra: Vec<u8>, mask_bgra: Option<&[u8]>) -> Vec<u8> {
    let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    for (idx, px) in bgra.chunks_exact_mut(4).enumerate() {
        px.swap(0, 2); // B <-> R
        if !has_alpha {
            if let Some(mask) = mask_bgra {
                // In Win32 AND masks, black (0) = opaque, white (255) = transparent.
                let mask_offset = idx * 4;
                let transparent = mask.get(mask_offset).copied().unwrap_or(0) > 127;
                px[3] = if transparent { 0 } else { 255 };
            } else {
                px[3] = 255;
            }
        }
    }
    bgra
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + rgba.len() + height as usize);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_png_chunk(&mut out, *b"IHDR", &ihdr);

    let stride = (width as usize) * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in rgba.chunks_exact(stride) {
        raw.push(0); // filter type None
        raw.extend_from_slice(row);
    }

    // Stored zlib stream (RFC 1950 + RFC 1951 non-compressed blocks) — zero extra crates.
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = offset + chunk_len == raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    write_png_chunk(&mut out, *b"IDAT", &zlib);
    write_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &byte in bytes {
        s1 = (s1 + byte as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"Agent"), "QWdlbnQ=");
    }

    #[test]
    fn converts_bgra_with_and_without_alpha_using_mask() {
        // Explicit alpha preserved, B and R swapped.
        let rgba = bgra_to_rgba(vec![10, 20, 30, 128], None);
        assert_eq!(rgba, vec![30, 20, 10, 128]);

        // All-zero alpha falls back to mask: black = opaque, white = transparent.
        let bgra = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let mask = vec![0, 0, 0, 0, 255, 255, 255, 0];
        let rgba = bgra_to_rgba(bgra, Some(&mask));
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 0]);
    }

    #[test]
    fn produces_valid_png_signature_and_chunks() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0,
        ];
        let png = encode_rgba_png(2, 2, &rgba);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn picks_highest_priority_uwp_logo_variant() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("Assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(
            assets.join("Square44x44Logo.scale-100.png"),
            b"\x89PNG\r\n\x1a\n1",
        )
        .unwrap();
        fs::write(
            assets.join("Square44x44Logo.targetsize-48_altform-unplated.png"),
            b"\x89PNG\r\n\x1a\n2",
        )
        .unwrap();
        fs::write(
            assets.join("Square44x44Logo.targetsize-16.png"),
            b"\x89PNG\r\n\x1a\n3",
        )
        .unwrap();

        let picked = pick_best_uwp_logo_file(dir.path(), r"Assets\Square44x44Logo.png").unwrap();
        assert!(picked
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("targetsize-48_altform-unplated"));
    }

    #[test]
    fn extracts_real_powershell_icon_as_png_data_url() {
        let sys_root = std::env::var_os("SystemRoot").unwrap();
        let ps = Path::new(&sys_root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let cache = IconCache::default();
        let map = cache.resolve_batch(vec![AgentIconRequest {
            key: "ps".into(),
            exe_path: ps.to_string_lossy().into_owned(),
            is_uwp: false,
            uwp_package_name: String::new(),
            uwp_aumid: String::new(),
        }]);
        let url = map.get("ps").expect("expected powershell icon data URL");
        assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));
    }
}
