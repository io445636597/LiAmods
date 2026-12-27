use mods_core::Profile;
use serde::Serialize;
use std::path::{Path, PathBuf};

const IMPORTERS: [(&str, &str); 6] = [
    ("ZZMI", "绝区零"),
    ("GIMI", "原神"),
    ("SRMI", "崩坏：星穹铁道"),
    ("WWMI", "鸣潮"),
    ("EFMI", "终末地"),
    ("HIMI", "崩坏3"),
];

#[derive(Debug, Clone, Serialize)]
pub struct GameImporter {
    pub id: String,
    pub name: String,
    pub root: String,
    pub mods_dir: String,
    pub library_dir: String,
    pub configured: bool,
    pub active: bool,
}

pub fn is_supported(importer: &str) -> bool {
    IMPORTERS
        .iter()
        .any(|(id, _)| id.eq_ignore_ascii_case(importer))
}

pub fn importer_ids() -> Vec<&'static str> {
    IMPORTERS.iter().map(|(id, _)| *id).collect()
}

pub fn game_name(importer: &str) -> Option<&'static str> {
    IMPORTERS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(importer))
        .map(|(_, name)| *name)
}

pub fn importer_id(profile: &Profile) -> Option<String> {
    let name = profile.migoto_root.file_name()?.to_string_lossy();
    let name = name.to_ascii_uppercase();
    IMPORTERS
        .iter()
        .find(|(id, _)| *id == name)
        .map(|(id, _)| (*id).to_string())
}

pub fn discover(
    root: Option<&Path>,
    configured: &[String],
    active: Option<&str>,
) -> Vec<GameImporter> {
    let Some(root) = root else {
        return Vec::new();
    };

    IMPORTERS
        .iter()
        .filter_map(|(id, name)| {
            let importer_root = root.join(id);
            if !importer_root.is_dir() {
                return None;
            }
            let id = (*id).to_string();
            let mods_dir = importer_root.join("Mods");
            let library_dir = mods_core::default_library_dir(&mods_dir);
            Some(GameImporter {
                configured: configured
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(&id)),
                active: active.is_some_and(|value| value.eq_ignore_ascii_case(&id)),
                id,
                name: (*name).to_string(),
                root: importer_root.to_string_lossy().into_owned(),
                mods_dir: mods_dir.to_string_lossy().into_owned(),
                library_dir: library_dir.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

#[cfg(windows)]
pub fn install_root() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let key: Vec<u16> = "SOFTWARE\\SpectrumQT\\XXMI Launcher"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value: Vec<u16> = "Path".encode_utf16().chain(std::iter::once(0)).collect();
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size < 2 {
        return None;
    }

    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }

    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let root = PathBuf::from(OsString::from_wide(&buffer[..end]));
    root.is_dir().then_some(root)
}

#[cfg(not(windows))]
pub fn install_root() -> Option<PathBuf> {
    None
}

pub fn root_for_profile(profile: Option<&Profile>) -> Option<PathBuf> {
    install_root().or_else(|| profile.and_then(|p| p.migoto_root.parent().map(Path::to_path_buf)))
}
