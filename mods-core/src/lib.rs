//! LiAmods 核心逻辑：profile、角色（Master<name>.ini）、mod 库扫描、
//! GameBanana 导入与 mod 启停（junction + swapvar 编号）。

mod endfield;
pub use endfield::Framework;
pub mod import;

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use import::{
    ImportedMod, OTHER_CHARACTER, ZoneIdentifier, apply_swapvar_gate, import_archive,
    is_archive_file, match_character, parse_zone_identifier, read_zone_identifier,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("配置文件解析错误：{0}")]
    Json(#[from] serde_json::Error),
    #[error("角色名不合法：{0}")]
    InvalidName(String),
    #[error("按键必须是单个字母")]
    InvalidKey,
    #[error("角色已存在：{0}")]
    CharacterExists(String),
    #[error("角色不存在：{0}")]
    CharacterNotFound(String),
    #[error("角色 Master 文件不存在，请先创建角色：{0}")]
    MasterMissing(String),
    #[error("Master 文件中找不到 $swapvar 行：{0}")]
    SwapvarLineMissing(String),
    #[error("mod 库中找不到文件夹：{0}")]
    ModNotFound(String),
    #[error("mod 名不合法：{0}")]
    InvalidModName(String),
    #[error("mod 已处于开启状态（该链接指向别处）：{0}")]
    LinkTargetMismatch(String),
    #[error("mods 目录下已存在同名真实文件/文件夹，拒绝覆盖：{0}")]
    TargetNotLink(String),
    #[error("mod 未开启：{0}")]
    ModNotEnabled(String),
    #[error("创建/删除 junction 失败：{0}")]
    Junction(String),
    #[error("压缩包导入失败：{0}")]
    Archive(String),
    #[error("封面导入失败：{0}")]
    Cover(String),
    #[error("mod 缺少元数据，无法重新分类：{0}")]
    MetaMissing(String),
    #[error("启动游戏失败：{0}")]
    Launch(String),
    #[error("配置不合法：{0}")]
    InvalidProfile(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub game: String,
    /// 3DMigoto 根目录（含 d3dx.ini）
    pub migoto_root: PathBuf,
    /// 3DMigoto 实际读取的 mods 目录
    pub mods_dir: PathBuf,
    /// mod 原件库目录
    pub library_dir: PathBuf,
    /// 全局前进键（KeySwap key），所有角色的 Master 文件共用
    #[serde(default = "default_forward_key")]
    pub forward_key: String,
    #[serde(default)]
    pub exclusive_character_mods: bool,
}

pub const MANAGED_MODS_DIRNAME: &str = "LiAmodsManager";
pub const DEFAULT_LIBRARY_DIRNAME: &str = "ModLibrary";

/// Mods 目录本身是否已经是管理器的 `LiAmodsManager` 子目录。
fn is_managed_mods_dir_name(mods_dir: &Path) -> bool {
    mods_dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(MANAGED_MODS_DIRNAME))
}

/// 管理器创建 junction 的目录。若配置的 mods_dir 本身已是 `LiAmodsManager`
/// （例如用户直接把它设为 3DMigoto 的 Mods 子目录），则直接使用该目录，不再嵌套一层。
pub fn managed_mods_dir(mods_dir: &Path) -> PathBuf {
    if is_managed_mods_dir_name(mods_dir) {
        mods_dir.to_path_buf()
    } else {
        mods_dir.join(MANAGED_MODS_DIRNAME)
    }
}

/// 默认 Mod 库：与 Mods 同级的 `ModLibrary` 文件夹。
pub fn default_library_dir(mods_dir: &Path) -> PathBuf {
    // 若 mods_dir 已指向 Mods/LiAmodsManager，默认库仍取真正 Mods 目录的上一级。
    let mods_root = if is_managed_mods_dir_name(mods_dir) {
        mods_dir.parent().unwrap_or(mods_dir)
    } else {
        mods_dir
    };
    mods_root
        .parent()
        .unwrap_or(mods_root)
        .join(DEFAULT_LIBRARY_DIRNAME)
}

pub fn default_forward_key() -> String {
    "k".to_string()
}

impl Profile {
    pub fn is_endfield(&self) -> bool {
        importer_name(self, &self.migoto_root) == "EFMI"
    }

    /// 把 profile 中可能为空的路径收紧为去空格后的原样字符串。
    pub fn normalized(mut self) -> Self {
        self.game = self.game.trim().to_string();
        self.migoto_root = PathBuf::from(self.migoto_root.to_string_lossy().trim());
        self.mods_dir = PathBuf::from(self.mods_dir.to_string_lossy().trim());
        self.library_dir = PathBuf::from(self.library_dir.to_string_lossy().trim());
        if self.library_dir.as_os_str().is_empty() && !self.mods_dir.as_os_str().is_empty() {
            self.library_dir = default_library_dir(&self.mods_dir);
        }
        self.forward_key = self.forward_key.trim().to_ascii_lowercase();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharacterInfo {
    pub name: String,
    /// Mods 目录下的 Master 文件名，或无 Master 模式下的角色分类目录名。
    pub file_name: String,
    pub key: Option<String>,
    pub back: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<Framework>,
    /// 库内相对路径（正斜杠），如 `EllenJoe/ModA` 或旧布局 `DemoMod`
    pub id: String,
    pub name: String,
    /// 角色分类（英文名）或 `Other`
    pub character: String,
    /// 源文件夹的绝对路径
    pub source: String,
    /// mods 目录下是否存在指向该源文件夹的 junction
    pub enabled: bool,
    pub swapvar_id: Option<u32>,
    pub host_url: Option<String>,
    pub has_cover: bool,
}

pub const META_FILE: &str = "modsmanager.meta.json";
pub const COVER_PREFIX: &str = "modsmanager.cover.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ModSource {
    pub host_url: String,
    pub referrer_url: String,
    pub zone_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<Framework>,
    pub character: String,
    pub swapvar_id: u32,
    pub source: ModSource,
    pub archive: String,
    pub imported_at: String,
}

pub fn read_meta(mod_dir: &Path) -> Option<ModMeta> {
    let text = fs::read_to_string(mod_dir.join(META_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

// ---------------------------------------------------------------------------
// profile 持久化
// ---------------------------------------------------------------------------

pub fn load_profile(path: &Path) -> Result<Option<Profile>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save_profile(path: &Path, profile: &Profile) -> Result<()> {
    validate_key(&profile.forward_key)?;
    if profile.mods_dir.as_os_str().is_empty() || profile.library_dir.as_os_str().is_empty() {
        return Err(Error::InvalidProfile(
            "Mods 目录和 Mod 库目录不能为空".into(),
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(profile)?;
    atomic_write(path, &json)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub work_dir: Option<PathBuf>,
}

fn importer_name(profile: &Profile, migoto_root: &Path) -> String {
    const KNOWN: [&str; 6] = ["ZZMI", "GIMI", "SRMI", "WWMI", "EFMI", "HIMI"];
    if let Some(name) = migoto_root.file_name().and_then(|n| n.to_str()) {
        let upper = name.to_uppercase();
        if KNOWN.contains(&upper.as_str()) {
            return upper;
        }
    }
    let game = profile.game.to_uppercase();
    if game.contains("ZZZ") || game.contains("ZENLESS") || game.contains("绝区零") {
        "ZZMI".to_string()
    } else if game.contains("GENSHIN") || game.contains("原神") {
        "GIMI".to_string()
    } else if game.contains("STAR") || game.contains("SRMI") || game.contains("星穹") {
        "SRMI".to_string()
    } else if game.contains("WUTHERING") || game.contains("WWMI") || game.contains("鸣潮") {
        "WWMI".to_string()
    } else if game.contains("ENDFIELD") || game.contains("EFMI") || game.contains("终末地") {
        "EFMI".to_string()
    } else if game.contains("IMPACT") || game.contains("HIMI") || game.contains("崩坏") {
        "HIMI".to_string()
    } else {
        migoto_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("ZZMI")
            .to_uppercase()
    }
}

fn parse_d3dx_loader_value(ini_path: &Path, wanted_key: &str) -> Option<String> {
    let text = fs::read_to_string(ini_path).ok()?;
    let mut in_loader = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_loader = trimmed
                .trim_start_matches('[')
                .split(']')
                .next()
                .map(|s| s.trim().eq_ignore_ascii_case("Loader"))
                .unwrap_or(false);
            continue;
        }
        if !in_loader || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=')
            && key.trim().eq_ignore_ascii_case(wanted_key)
        {
            let value = value.trim().trim_matches('"').trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn parse_d3dx_launch(ini_path: &Path) -> Option<PathBuf> {
    let value = parse_d3dx_loader_value(ini_path, "launch")?;
    let path = PathBuf::from(value);
    if path.is_relative() {
        Some(ini_path.parent()?.join(path))
    } else {
        Some(path)
    }
}

/// 原神使用 GIML 自动启动。其他游戏优先调用 XXMI Launcher 的
/// `--nogui --xxmi <importer>` 以正确注入 3DMigoto，其次使用经典
/// 3DMigoto Loader，最后回退到 d3dx.ini 中的 `launch =` 游戏路径。
pub fn resolve_game_launch(profile: &Profile) -> Result<GameLaunch> {
    let game = profile.game.to_uppercase();
    if game == "GIMI" || game.contains("GENSHIN") || game.contains("原神") {
        let launcher = std::env::var_os("GIML_PATH")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| option_env!("GIML_PATH").map(PathBuf::from))
            .unwrap_or_else(|| profile.migoto_root.join("GIML.exe"));
        if !launcher.is_file() {
            return Err(Error::Launch(format!(
                "找不到 GIML.exe，请设置 GIML_PATH 或检查 3DMigoto 根目录：{}",
                launcher.display()
            )));
        }
        return Ok(GameLaunch {
            work_dir: launcher.parent().map(Path::to_path_buf),
            program: launcher,
            args: vec!["--auto-launch".to_string()],
        });
    }

    let root = &profile.migoto_root;
    if root.as_os_str().is_empty() {
        return Err(Error::Launch("尚未配置 3DMigoto 根目录".into()));
    }

    if let Some(xxmi_root) = root.parent() {
        let launcher = xxmi_root
            .join("Resources")
            .join("Bin")
            .join("XXMI Launcher.exe");
        if launcher.is_file() {
            let importer = importer_name(profile, root);
            return Ok(GameLaunch {
                program: launcher,
                args: vec!["--nogui".to_string(), "--xxmi".to_string(), importer],
                work_dir: Some(xxmi_root.to_path_buf()),
            });
        }
    }

    let classic_loader = root.join("3DMigoto Loader.exe");
    if classic_loader.is_file() {
        return Ok(GameLaunch {
            program: classic_loader,
            args: Vec::new(),
            work_dir: Some(root.clone()),
        });
    }

    if let Some(game_exe) = parse_d3dx_launch(&root.join("d3dx.ini")) {
        if game_exe.is_file() {
            let work_dir = game_exe.parent().map(Path::to_path_buf);
            return Ok(GameLaunch {
                program: game_exe,
                args: Vec::new(),
                work_dir,
            });
        }
        return Err(Error::Launch(format!(
            "d3dx.ini 中的游戏路径不存在：{}",
            game_exe.display()
        )));
    }

    Err(Error::Launch(format!(
        "找不到 XXMI Launcher 或 3DMigoto Loader（根目录：{}）",
        root.display()
    )))
}

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 写临时文件后原子 rename，临时文件名带进程号与序号避免并发互相覆盖。
pub fn atomic_write(path: &Path, content: &str) -> Result<()> {
    atomic_write_bytes(path, content.as_bytes())
}

pub fn atomic_write_bytes(path: &Path, content: &[u8]) -> Result<()> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{file_name}.{}.{}.tmp", std::process::id(), seq));
    if let Err(e) = fs::write(&tmp, content) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// junction 封装
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod link {
    use super::{Error, Result};
    use std::path::{Path, PathBuf};

    pub fn create(target: &Path, junction: &Path) -> Result<()> {
        junction::create(target, junction).map_err(|e| Error::Junction(e.to_string()))
    }

    pub fn exists(junction: &Path) -> bool {
        junction::exists(junction).unwrap_or(false)
    }

    pub fn target(junction: &Path) -> Option<PathBuf> {
        junction::get_target(junction).ok()
    }

    pub fn delete(junction: &Path) -> Result<()> {
        // FSCTL_DELETE_REPARSE_POINT 只去掉重解析点，原 junction 目录会变成空普通目录，需要再删掉目录本身。
        junction::delete(junction).map_err(|e| Error::Junction(e.to_string()))?;
        match std::fs::remove_dir(junction) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::Junction(e.to_string())),
        }
    }
}

#[cfg(not(windows))]
mod link {
    use super::{Error, Result};
    use std::path::{Path, PathBuf};

    pub fn create(_target: &Path, _link: &Path) -> Result<()> {
        Err(Error::Junction("当前平台未实现 junction".into()))
    }
    pub fn exists(_link: &Path) -> bool {
        false
    }
    pub fn target(_link: &Path) -> Option<PathBuf> {
        None
    }
    pub fn delete(_link: &Path) -> Result<()> {
        Err(Error::Junction("当前平台未实现 junction".into()))
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| -> String {
        let canonical = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        canonical.to_string_lossy().to_lowercase()
    };
    norm(a) == norm(b)
}

// ---------------------------------------------------------------------------
// 角色（Master<name>.ini）
// ---------------------------------------------------------------------------

pub fn validate_character_name(name: &str) -> Result<String> {
    let name = name.trim();
    let bad_chars = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || bad_chars.contains(&c))
        || name == "."
        || name == ".."
    {
        return Err(Error::InvalidName(name.to_string()));
    }
    Ok(name.to_string())
}

fn validate_key(key: &str) -> Result<char> {
    let key = key.trim();
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_lowercase()),
        _ => Err(Error::InvalidKey),
    }
}

fn validate_mod_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty()
        || name.contains(['/', '\\'])
        || name == "."
        || name == ".."
        || name.chars().any(|c| c.is_control())
    {
        return Err(Error::InvalidModName(name.to_string()));
    }
    Ok(name.to_string())
}

/// 生成 `Master<name>.ini` 内容。Position hash 按约定先留空，后退键留空。
pub fn master_ini_content(name: &str, key: char) -> String {
    format!(
        "; Master toggle for {name} (generated by LiAmods)\n\
namespace = {name}\\Master\n\
\n\
; Constants ---------------------------\n\
\n\
[Constants]\n\
global persist $swapvar = 0\n\
global $active\n\
global $creditinfo = 0\n\
global $swapvar_ok\n\
\n\
[KeySwap]\n\
condition = $active == 1\n\
key = {key}\n\
back =\n\
type = cycle\n\
$swapvar =\n\
$creditinfo = 0\n\
\n\
[Present]\n\
post $active = 0\n\
\n\
[TextureOverride{name}Position]\n\
; hash = \n\
$active = 1\n"
    )
}

fn swapvar_guard_lines(ids: &[u32]) -> Vec<String> {
    let Some(first) = ids.first() else {
        return Vec::new();
    };
    let mut out = vec![
        "; swapvar-guard-start".to_string(),
        "$swapvar_ok = 0".to_string(),
    ];
    for id in ids {
        out.push(format!("if $swapvar == {id}"));
        out.push("\t$swapvar_ok = 1".to_string());
        out.push("endif".to_string());
    }
    out.push("if $swapvar_ok == 0".to_string());
    out.push(format!("\t$swapvar = {first}"));
    out.push("endif".to_string());
    out.push("; swapvar-guard-end".to_string());
    out
}

/// 让 Master 在载入/F10 重载后自动把不在 `$swapvar` 列表里的当前值纠正为第一个有效编号
/// （例如没有原皮时当前值还是 0 或已移除的旧编号），避免必须手动切换一次才显示皮肤。
/// 同时把 `global persist $swapvar` 的初始值更新为第一个有效编号。
fn apply_swapvar_guard(lines: &mut Vec<String>, ids: &[u32]) {
    let initial = ids.first().copied().unwrap_or(0);
    for line in lines.iter_mut() {
        let trimmed = line.trim_start();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("global persist") && lower.contains("swapvar") {
            *line = format!("global persist $swapvar = {initial}");
            break;
        }
    }
    let has_ok_var = lines
        .iter()
        .any(|l| l.trim().eq_ignore_ascii_case("global $swapvar_ok"));
    if !has_ok_var
        && let Some(start) = lines
            .iter()
            .position(|l| l.trim().eq_ignore_ascii_case("[constants]"))
    {
        let mut insert_at = lines
            .iter()
            .enumerate()
            .skip(start + 1)
            .find(|(_, l)| l.trim_start().starts_with('['))
            .map(|(i, _)| i)
            .unwrap_or(lines.len());
        while insert_at > start + 1 && lines[insert_at - 1].trim().is_empty() {
            insert_at -= 1;
        }
        lines.insert(insert_at, "global $swapvar_ok".to_string());
    }
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "; swapvar-guard-start" {
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim() != "; swapvar-guard-end" {
                j += 1;
            }
            let end = if j < lines.len() { j + 1 } else { j };
            lines.drain(i..end);
        } else {
            i += 1;
        }
    }
    if ids.is_empty() {
        return;
    }
    let Some(sec_start) = lines.iter().position(|l| is_position_section_header(l)) else {
        return;
    };
    let sec_end = lines
        .iter()
        .enumerate()
        .skip(sec_start + 1)
        .find(|(_, l)| l.trim_start().starts_with('['))
        .map(|(i, _)| i)
        .unwrap_or(lines.len());
    let guard = swapvar_guard_lines(ids);
    match (sec_start + 1..sec_end).find(|&idx| lines[idx].trim() == "$active = 1") {
        Some(idx) => {
            lines.splice(idx..idx, guard);
        }
        None => {
            lines.splice(sec_end..sec_end, guard);
        }
    }
}

/// 解析 ini 中的 `namespace = <name>\Master`，返回角色名。
fn parse_master_namespace(content: &str) -> Option<String> {
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if !k.trim().eq_ignore_ascii_case("namespace") {
            continue;
        }
        let v = v.trim();
        let (name, suffix) = v.rsplit_once('\\')?;
        if suffix.eq_ignore_ascii_case("master") && !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

fn parse_key_value(content: &str, wanted: &str) -> Option<String> {
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(wanted)
        {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn parse_swapvar_rhs(line: &str) -> Option<&str> {
    let (lhs, rhs) = line.trim_start().split_once('=')?;
    if lhs.trim().eq_ignore_ascii_case("$swapvar") {
        Some(rhs)
    } else {
        None
    }
}

fn parse_swapvar_ids(content: &str) -> Option<Vec<u32>> {
    for line in content.lines() {
        if let Some(rhs) = parse_swapvar_rhs(line) {
            return Some(
                rhs.split(',')
                    .filter_map(|s| s.trim().parse::<u32>().ok())
                    .collect(),
            );
        }
    }
    None
}

/// 扫描 Mods 目录（仅顶层 ini）中带 `namespace = <name>\Master` 的文件，即角色列表基准。
pub fn scan_characters(mods_dir: &Path) -> Result<Vec<CharacterInfo>> {
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }
    let mut chars = Vec::new();
    for entry in fs::read_dir(mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.to_ascii_lowercase().ends_with(".ini")
            || file_name.to_ascii_lowercase().contains("disabled")
        {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes);
        let Some(name) = parse_master_namespace(&content) else {
            continue;
        };
        chars.push(CharacterInfo {
            name,
            file_name,
            key: parse_key_value(&content, "key"),
            back: parse_key_value(&content, "back"),
        });
    }
    chars.sort_by_key(|c| c.name.to_lowercase());
    Ok(chars)
}

/// 在 Mods 目录下创建 `Master<name>.ini`。
pub fn create_character(mods_dir: &Path, name: &str, key: &str) -> Result<CharacterInfo> {
    let name = validate_character_name(name)?;
    let key = validate_key(key)?;
    fs::create_dir_all(mods_dir)?;
    let file_name = format!("Master{name}.ini");
    let path = mods_dir.join(&file_name);
    if path.exists() {
        return Err(Error::CharacterExists(name));
    }
    atomic_write(&path, &master_ini_content(&name, key))?;
    Ok(CharacterInfo {
        name,
        file_name,
        key: Some(key.to_string()),
        back: None,
    })
}

/// 删除角色对应的 namespace 文件（只删文件，不动其他内容）。
pub fn delete_character(mods_dir: &Path, name: &str) -> Result<()> {
    let name = validate_character_name(name)?;
    let chars = scan_characters(mods_dir)?;
    let found = chars
        .into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| Error::CharacterNotFound(name.clone()))?;
    let path = mods_dir.join(&found.file_name);
    // 二次确认它确实是 namespace 文件
    let content = String::from_utf8_lossy(&fs::read(&path)?).to_string();
    if parse_master_namespace(&content).as_deref() != Some(name.as_str()) {
        return Err(Error::CharacterNotFound(name));
    }
    fs::remove_file(&path)?;
    Ok(())
}

fn validate_category_name(name: &str) -> Result<String> {
    let name = validate_character_name(name)?;
    if name.starts_with(['.', '_'])
        || name.ends_with('.')
        || name.eq_ignore_ascii_case(OTHER_CHARACTER)
    {
        return Err(Error::InvalidName(name));
    }
    Ok(name)
}

pub fn scan_character_categories(library_dir: &Path) -> Result<Vec<CharacterInfo>> {
    if !library_dir.exists() {
        return Ok(Vec::new());
    }
    let mut characters = Vec::new();
    for entry in fs::read_dir(library_dir)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if validate_category_name(name).as_deref().ok() == Some(name)
            && entry.file_type()?.is_dir()
            && !dir_has_ini_directly(&entry.path())
        {
            characters.push(category_info(name.to_string()));
        }
    }
    characters.sort_by_key(|character| character.name.to_lowercase());
    Ok(characters)
}

fn category_info(name: String) -> CharacterInfo {
    CharacterInfo {
        file_name: name.clone(),
        name,
        key: None,
        back: None,
    }
}

pub fn create_character_category(library_dir: &Path, name: &str) -> Result<CharacterInfo> {
    let name = validate_category_name(name)?;
    fs::create_dir_all(library_dir)?;
    match fs::create_dir(library_dir.join(&name)) {
        Ok(()) => Ok(category_info(name)),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(Error::CharacterExists(name))
        }
        Err(error) => Err(error.into()),
    }
}

pub fn delete_character_category(library_dir: &Path, name: &str) -> Result<()> {
    let name = validate_category_name(name)?;
    let category = scan_character_categories(library_dir)?
        .into_iter()
        .find(|character| character.name == name)
        .ok_or(Error::CharacterNotFound(name))?;
    fs::remove_dir(library_dir.join(category.file_name))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// mod 扫描与启停（junction）
// ---------------------------------------------------------------------------

fn link_matches(link_path: &Path, expected_target: &Path) -> bool {
    link::exists(link_path)
        && link::target(link_path)
            .map(|t| same_path(&t, expected_target))
            .unwrap_or(false)
}

/// 新的管理器链接路径（Mods/LiAmodsManager/<mod名>）。
fn managed_link_path(mods_dir: &Path, leaf: &str) -> PathBuf {
    managed_mods_dir(mods_dir).join(leaf)
}

/// 兼容旧版直接放在 Mods 根目录的链接。
fn legacy_link_path(mods_dir: &Path, leaf: &str) -> PathBuf {
    mods_dir.join(leaf)
}

fn deployed(
    profile: &Profile,
    leaf: &str,
    expected_target: &Path,
    framework: Option<Framework>,
) -> bool {
    if framework == Some(Framework::Eff)
        && endfield::link_path(profile, leaf).is_ok_and(|p| link_matches(&p, expected_target))
    {
        return true;
    }
    link_matches(&managed_link_path(&profile.mods_dir, leaf), expected_target)
        || link_matches(&legacy_link_path(&profile.mods_dir, leaf), expected_target)
}

fn dir_has_ini_directly(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|it| {
            it.flatten().any(|entry| {
                let path = entry.path();
                path.is_file()
                    && path
                        .extension()
                        .map(|e| e.eq_ignore_ascii_case("ini"))
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn mod_info(
    profile: &Profile,
    dir: &Path,
    id: String,
    name: String,
    fallback_character: String,
) -> ModInfo {
    let meta = read_meta(dir);
    let framework = endfield::framework(profile, dir, meta.as_ref());
    ModInfo {
        framework,
        id,
        name: name.clone(),
        character: meta
            .as_ref()
            .map(|m| m.character.clone())
            .unwrap_or(fallback_character),
        source: dir.to_string_lossy().to_string(),
        enabled: deployed(profile, &name, dir, framework),
        swapvar_id: meta
            .as_ref()
            .filter(|_| framework != Some(Framework::Eff))
            .map(|m| m.swapvar_id),
        host_url: meta
            .as_ref()
            .map(|m| m.source.host_url.clone())
            .filter(|s| !s.is_empty()),
        has_cover: find_mod_cover(dir).is_some(),
    }
}

/// 扫描 mod 库。支持两种布局：
/// - `library/<Character>/<ModName>/`（导入的标准布局）
/// - `library/<ModName>/`（旧/手动放入的顶层 mod，归类为 Other）
pub fn scan_mods(profile: &Profile) -> Result<Vec<ModInfo>> {
    if !profile.library_dir.exists() {
        return Ok(Vec::new());
    }
    let mut mods = Vec::new();
    for entry in fs::read_dir(&profile.library_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let top_name = entry.file_name().to_string_lossy().to_string();
        if top_name.starts_with('_') || top_name.starts_with('.') {
            continue;
        }
        let top_path = entry.path();
        if dir_has_ini_directly(&top_path) {
            mods.push(mod_info(
                profile,
                &top_path,
                top_name.clone(),
                top_name,
                OTHER_CHARACTER.to_string(),
            ));
            continue;
        }
        for sub in fs::read_dir(&top_path)? {
            let sub = sub?;
            if !sub.file_type()?.is_dir() {
                continue;
            }
            let sub_name = sub.file_name().to_string_lossy().to_string();
            if sub_name.starts_with('.') {
                continue;
            }
            let id = format!("{top_name}/{sub_name}");
            mods.push(mod_info(
                profile,
                &sub.path(),
                id,
                sub_name,
                top_name.clone(),
            ));
        }
    }
    mods.sort_by_key(|m| (m.character.to_lowercase(), m.name.to_lowercase()));
    Ok(mods)
}

fn cover_extension_mime(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        _ => None,
    }
}

fn detect_image_kind(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else if bytes.starts_with(b"BM") {
        Some(("bmp", "image/bmp"))
    } else {
        None
    }
}

/// 查找 mod 文件夹里的封面文件（`modsmanager.cover.<ext>`）。
pub fn find_mod_cover(mod_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(mod_dir).ok()?;
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| {
                        n.starts_with(COVER_PREFIX)
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .and_then(cover_extension_mime)
                                .is_some()
                    })
                    .unwrap_or(false)
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

const THUMB_FILE: &str = "modsmanager.thumb.jpg";
const THUMB_MAX_EDGE: u32 = 720;
const THUMB_QUALITY: u8 = 80;

fn cover_thumb_fresh(cover: &Path, thumb: &Path) -> bool {
    let Ok(thumb_meta) = fs::metadata(thumb) else {
        return false;
    };
    if !thumb_meta.is_file() || thumb_meta.len() == 0 {
        return false;
    }
    let Ok(cover_meta) = fs::metadata(cover) else {
        return false;
    };
    match (cover_meta.modified(), thumb_meta.modified()) {
        (Ok(c), Ok(t)) => t >= c,
        _ => false,
    }
}

fn build_cover_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(THUMB_MAX_EDGE, THUMB_MAX_EDGE);
    let rgb = thumb.to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, THUMB_QUALITY);
    encoder.encode_image(&rgb).ok()?;
    Some(out.into_inner())
}

/// 读取 mod 封面图片（返回供 UI 展示的缩略图，原图保留在 `modsmanager.cover.*`）。
pub fn read_mod_cover(profile: &Profile, id: &str) -> Result<Option<CoverImage>> {
    let mod_dir = resolve_mod_dir(profile, id)?;
    let Some(path) = find_mod_cover(&mod_dir) else {
        return Ok(None);
    };
    let thumb_path = mod_dir.join(THUMB_FILE);
    if cover_thumb_fresh(&path, &thumb_path)
        && let Ok(thumb) = fs::read(&thumb_path)
        && !thumb.is_empty()
    {
        return Ok(Some(CoverImage {
            mime: "image/jpeg".to_string(),
            bytes: thumb,
        }));
    }
    let bytes = fs::read(&path)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let mime = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(cover_extension_mime)
        .or_else(|| detect_image_kind(&bytes).map(|(_, mime)| mime))
        .unwrap_or("application/octet-stream")
        .to_string();
    if let Some(thumb) = build_cover_thumbnail(&bytes) {
        let _ = atomic_write_bytes(&thumb_path, &thumb);
        return Ok(Some(CoverImage {
            mime: "image/jpeg".to_string(),
            bytes: thumb,
        }));
    }
    Ok(Some(CoverImage { mime, bytes }))
}

/// 把选定图片文件复制到 mod 文件夹作为封面；旧封面移入 `library/_trash/covers/` 备份。
pub fn import_mod_cover(profile: &Profile, id: &str, source: &Path) -> Result<CoverImage> {
    if !source.is_file() {
        return Err(Error::Cover("选择的文件不存在".to_string()));
    }
    let bytes = fs::read(source)?;
    save_mod_cover(profile, id, &bytes)
}

/// 把图片字节保存为 mod 封面；旧封面移入 `library/_trash/covers/` 备份。
pub fn save_mod_cover(profile: &Profile, id: &str, bytes: &[u8]) -> Result<CoverImage> {
    if bytes.is_empty() {
        return Err(Error::Cover("图片为空".to_string()));
    }
    if bytes.len() > 25 * 1024 * 1024 {
        return Err(Error::Cover("图片过大（上限 25 MB）".to_string()));
    }
    let Some((ext, mime)) = detect_image_kind(bytes) else {
        return Err(Error::Cover(
            "不支持的图片格式（支持 PNG / JPEG / WebP / GIF / BMP）".to_string(),
        ));
    };
    let mod_dir = resolve_mod_dir(profile, id)?;
    let dest = mod_dir.join(format!("{COVER_PREFIX}{ext}"));
    let tmp = mod_dir.join(format!("{COVER_PREFIX}{ext}.tmp"));
    fs::write(&tmp, bytes)?;

    let trash_dir = profile.library_dir.join("_trash").join("covers");
    let leaf = mod_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "mod".to_string());
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut old_covers: Vec<PathBuf> = fs::read_dir(&mod_dir)
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p != &dest
                        && p != &tmp
                        && p.is_file()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| n.starts_with(COVER_PREFIX))
                            .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    old_covers.sort();
    for old in old_covers {
        if old == dest {
            continue;
        }
        fs::create_dir_all(&trash_dir)?;
        let old_ext = old.extension().and_then(|e| e.to_str()).unwrap_or("img");
        let backup = unique_dir_path(&trash_dir, &format!("{millis}-{leaf}-cover.{old_ext}"));
        fs::rename(&old, &backup)?;
    }
    // 同扩展名的旧封面也要备份（备份后再写新文件）
    if dest.exists() {
        fs::create_dir_all(&trash_dir)?;
        let backup = unique_dir_path(&trash_dir, &format!("{millis}-{leaf}-cover.{ext}"));
        fs::rename(&dest, &backup)?;
    }
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    let _ = fs::remove_file(mod_dir.join(THUMB_FILE));
    Ok(CoverImage {
        mime: mime.to_string(),
        bytes: bytes.to_vec(),
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReclassifiedMod {
    pub old_id: String,
    pub new_id: String,
    pub name: String,
    pub old_character: String,
    pub new_character: String,
}

fn unique_dir_path(parent: &Path, name: &str) -> PathBuf {
    let candidate = parent.join(name);
    if !candidate.exists() {
        return candidate;
    }
    for n in 2.. {
        let candidate = parent.join(format!("{name}-{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn replace_bytes_all(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Option<Vec<u8>> {
    if needle.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    let mut replaced = false;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
            replaced = true;
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    replaced.then_some(out)
}

fn rewrite_swapvar_gate_in_dir(
    dir: &Path,
    old_character: &str,
    old_id: u32,
    new_character: &str,
    new_id: u32,
) -> Result<()> {
    let old_gate = format!("$\\{old_character}\\Master\\swapvar=={old_id}");
    let new_gate = format!("$\\{new_character}\\Master\\swapvar=={new_id}");
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if path
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("disabled")
            {
                continue;
            }
            rewrite_swapvar_gate_in_dir(&path, old_character, old_id, new_character, new_id)?;
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
        {
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            // 门控是 ASCII 文本，直接按字节替换以保留原文件编码与换行风格
            if let Some(updated) =
                replace_bytes_all(&bytes, old_gate.as_bytes(), new_gate.as_bytes())
            {
                atomic_write_bytes(&path, &updated)?;
            }
        }
    }
    Ok(())
}

/// 按最新的 wiki 角色名单重新归类库内已导入的 mod（带 meta 的）：
/// 把分类不准（如先导入、后补上角色的）的 mod 移到正确角色目录，
/// 同步更新 meta 和 ini 里的 swapvar 门控命名空间。
/// 已开启的 mod 会先关闭，归类后若目标角色 Master 存在则重新开启。
pub fn reclassify_library(
    profile: &Profile,
    wiki_names: &[String],
) -> Result<Vec<ReclassifiedMod>> {
    if !profile.library_dir.exists() {
        return Ok(Vec::new());
    }
    let mut candidates: Vec<(PathBuf, String, PathBuf, String)> = Vec::new();
    for entry in fs::read_dir(&profile.library_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let top_name = entry.file_name().to_string_lossy().to_string();
        if top_name.starts_with('_') || top_name.starts_with('.') {
            continue;
        }
        let top_path = entry.path();
        if dir_has_ini_directly(&top_path) {
            // 旧/手动放入的顶层 mod 保持原样
            continue;
        }
        for sub in fs::read_dir(&top_path)? {
            let sub = sub?;
            if !sub.file_type()?.is_dir() {
                continue;
            }
            let sub_name = sub.file_name().to_string_lossy().to_string();
            if sub_name.starts_with('.') {
                continue;
            }
            candidates.push((top_path.clone(), top_name.clone(), sub.path(), sub_name));
        }
    }

    let mut changed = Vec::new();
    for (top_path, top_name, mod_dir, mod_name) in candidates {
        let Some(meta) = read_meta(&mod_dir) else {
            continue;
        };
        let old_id = format!("{top_name}/{mod_name}");
        let framework = endfield::framework(profile, &mod_dir, Some(&meta));
        let was_enabled = deployed(profile, &mod_name, &mod_dir, framework);

        // 一个 mod 文件夹里按角色分成多个子文件夹（挽昼的 EldredaHR / LindverneHR 等）：
        // 拆成多个独立 mod，各自归类到对应角色并重新计算 swapvar 编号。
        if framework != Some(Framework::Eff)
            && let Some(parts) = import::split_submods(&mod_dir, wiki_names)
        {
            if was_enabled && disable_mod(profile, &old_id).is_err() {
                continue;
            }
            for (sub_dir, sub_name, sub_character) in parts {
                let dest_base = format!("{mod_name}-{sub_name}");
                let character_dir = profile.library_dir.join(&sub_character);
                fs::create_dir_all(&character_dir)?;
                let dest = unique_dir_path(&character_dir, &dest_base);
                fs::rename(&sub_dir, &dest)?;
                let mut new_meta = meta.clone();
                new_meta.swapvar_id = import::compute_swapvar_id(&dest)?;
                rewrite_swapvar_gate_in_dir(
                    &dest,
                    &meta.character,
                    meta.swapvar_id,
                    &sub_character,
                    new_meta.swapvar_id,
                )?;
                new_meta.character = sub_character.clone();
                atomic_write(
                    &dest.join(META_FILE),
                    &serde_json::to_string_pretty(&new_meta)?,
                )?;
                let new_name = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or(dest_base);
                let new_id = format!("{sub_character}/{new_name}");
                if was_enabled {
                    let _ = enable_mod(profile, &new_id);
                }
                changed.push(ReclassifiedMod {
                    old_id: old_id.clone(),
                    new_id,
                    name: new_name,
                    old_character: meta.character.clone(),
                    new_character: sub_character,
                });
            }
            let _ = fs::remove_file(mod_dir.join(META_FILE));
            let _ = fs::remove_dir(&mod_dir);
            let _ = fs::remove_dir(&top_path);
            continue;
        }

        let detected =
            import::match_character_with_library(&mod_dir, wiki_names, &profile.library_dir);
        if detected == OTHER_CHARACTER || detected.eq_ignore_ascii_case(&meta.character) {
            continue;
        }
        if was_enabled && disable_mod(profile, &old_id).is_err() {
            continue;
        }
        let character_dir = profile.library_dir.join(&detected);
        fs::create_dir_all(&character_dir)?;
        let dest = unique_dir_path(&character_dir, &mod_name);
        fs::rename(&mod_dir, &dest)?;
        if framework != Some(Framework::Eff) {
            rewrite_swapvar_gate_in_dir(
                &dest,
                &meta.character,
                meta.swapvar_id,
                &detected,
                meta.swapvar_id,
            )?;
        }
        let mut new_meta = meta.clone();
        new_meta.character = detected.clone();
        let _ = fs::remove_dir(&top_path);
        atomic_write(
            &dest.join(META_FILE),
            &serde_json::to_string_pretty(&new_meta)?,
        )?;
        let new_name = dest
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(mod_name);
        let new_id = format!("{detected}/{new_name}");
        if was_enabled {
            let _ = enable_mod(profile, &new_id);
        }
        changed.push(ReclassifiedMod {
            old_id,
            new_id,
            name: new_name,
            old_character: meta.character,
            new_character: detected,
        });
    }
    Ok(changed)
}

/// 手动把已导入的 mod 分类到指定角色：移动文件夹、更新 meta 和 ini 门控命名空间。
/// 若原本处于开启状态会先关闭，归类成功后在新角色 Master 存在时重新开启。
/// 返回新的 mod id。
pub fn classify_mod(profile: &Profile, id: &str, character: &str) -> Result<String> {
    let character = validate_character_name(character)?;
    if character.eq_ignore_ascii_case(OTHER_CHARACTER) {
        return Err(Error::InvalidName(character));
    }
    let mod_dir = resolve_mod_dir(profile, id)?;
    let Some(meta) = read_meta(&mod_dir) else {
        return Err(Error::MetaMissing(id.to_string()));
    };
    if meta.character == character {
        return Ok(id.to_string());
    }
    let leaf = mod_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| Error::InvalidModName(id.to_string()))?;
    let leaf = validate_mod_name(&leaf)?;
    let framework = endfield::framework(profile, &mod_dir, Some(&meta));
    let was_enabled = deployed(profile, &leaf, &mod_dir, framework);
    if was_enabled && framework != Some(Framework::Eff) {
        let existing = scan_characters(&profile.mods_dir)?;
        if !existing
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&character))
        {
            return Err(Error::MasterMissing(character));
        }
    }

    let character_dir = profile.library_dir.join(&character);
    fs::create_dir_all(&character_dir)?;
    let dest = unique_dir_path(&character_dir, &leaf);
    if was_enabled {
        disable_mod(profile, id)?;
    }
    if let Err(e) = fs::rename(&mod_dir, &dest) {
        if was_enabled {
            let _ = enable_mod(profile, id);
        }
        return Err(e.into());
    }

    let update = (|| -> Result<()> {
        if framework != Some(Framework::Eff) {
            rewrite_swapvar_gate_in_dir(
                &dest,
                &meta.character,
                meta.swapvar_id,
                &character,
                meta.swapvar_id,
            )?;
        }
        let mut new_meta = meta.clone();
        new_meta.character = character.clone();
        atomic_write(
            &dest.join(META_FILE),
            &serde_json::to_string_pretty(&new_meta)?,
        )?;
        Ok(())
    })();
    if let Err(e) = update {
        let _ = fs::rename(&dest, &mod_dir);
        if was_enabled {
            let _ = enable_mod(profile, id);
        }
        return Err(e);
    }

    let new_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(leaf);
    let new_id = format!("{character}/{new_name}");
    if was_enabled && let Err(e) = enable_mod(profile, &new_id) {
        let _ = disable_mod(profile, &new_id);
        if framework != Some(Framework::Eff) {
            let _ = rewrite_swapvar_gate_in_dir(
                &dest,
                &character,
                meta.swapvar_id,
                &meta.character,
                meta.swapvar_id,
            );
        }
        if let Ok(json) = serde_json::to_string_pretty(&meta) {
            let _ = atomic_write(&dest.join(META_FILE), &json);
        }
        if let Some(parent) = mod_dir.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&dest, &mod_dir).is_ok() {
            let _ = enable_mod(profile, id);
        }
        return Err(e);
    }

    if let Some(parent) = mod_dir.parent() {
        remove_unused_category(profile, parent);
    }
    Ok(new_id)
}

fn remove_unused_category(profile: &Profile, path: &Path) {
    if path != profile.library_dir {
        let _ = fs::remove_dir(path);
    }
}

pub fn resolve_mod_dir(profile: &Profile, id: &str) -> Result<PathBuf> {
    let rel = Path::new(id);
    if rel.as_os_str().is_empty() || rel.is_absolute() {
        return Err(Error::InvalidModName(id.to_string()));
    }
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(Error::InvalidModName(id.to_string()));
    }
    let dir = profile.library_dir.join(rel);
    if !dir.is_dir() {
        return Err(Error::ModNotFound(id.to_string()));
    }
    Ok(dir)
}

/// 在角色的 Master<name>.ini 中把某个 swapvar 编号加入或移出 `$swapvar` 列表。
pub fn set_swapvar_member(mods_dir: &Path, character: &str, id: u32, add: bool) -> Result<()> {
    let chars = scan_characters(mods_dir)?;
    let found = chars
        .into_iter()
        .find(|c| c.name.eq_ignore_ascii_case(character))
        .ok_or_else(|| Error::MasterMissing(character.to_string()))?;
    let path = mods_dir.join(&found.file_name);
    let text = String::from_utf8_lossy(&fs::read(&path)?).to_string();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing = text.ends_with('\n');
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if trailing {
        lines.pop();
    }
    let mut updated = false;
    let mut final_ids: Vec<u32> = Vec::new();
    for line in lines.iter_mut() {
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        if !lhs.trim().eq_ignore_ascii_case("$swapvar") {
            continue;
        }
        let lhs = lhs.trim_end();
        let mut ids: Vec<u32> = rhs
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .collect();
        if add {
            if !ids.contains(&id) {
                ids.push(id);
            }
        } else {
            ids.retain(|x| *x != id);
        }
        let joined = ids
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",");
        *line = if joined.is_empty() {
            format!("{lhs} =")
        } else {
            format!("{lhs} = {joined}")
        };
        final_ids = ids;
        updated = true;
        break;
    }
    if !updated {
        return Err(Error::SwapvarLineMissing(found.file_name));
    }
    apply_swapvar_guard(&mut lines, &final_ids);
    let mut out = lines.join(newline);
    if trailing {
        out.push_str(newline);
    }
    atomic_write(&path, &out)
}

/// 为已有的 `Master<name>.ini` 补齐/同步 swapvar 守卫块（启动时调用）。
/// 同时移除历史遗留的 0（原皮开关默认关闭）。
pub fn sync_master_guards(mods_dir: &Path) -> Result<()> {
    if !mods_dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.to_ascii_lowercase().ends_with(".ini")
            || file_name.to_ascii_lowercase().contains("disabled")
        {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if parse_master_namespace(&text).is_none() {
            continue;
        }
        let Some(raw_ids) = parse_swapvar_ids(&text) else {
            continue;
        };
        let had_zero = raw_ids.contains(&0);
        let ids: Vec<u32> = raw_ids.into_iter().filter(|id| *id != 0).collect();
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let trailing = text.ends_with('\n');
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
            .collect();
        if trailing {
            lines.pop();
        }
        if had_zero
            && let Some(line) = lines.iter_mut().find(|line| {
                let trimmed = line.trim_start();
                trimmed
                    .split_once('=')
                    .is_some_and(|(lhs, _)| lhs.trim().eq_ignore_ascii_case("$swapvar"))
            })
            && let Some((lhs, _)) = line.split_once('=')
        {
            let lhs = lhs.trim_end();
            let joined = ids
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(",");
            *line = if joined.is_empty() {
                format!("{lhs} =")
            } else {
                format!("{lhs} = {joined}")
            };
        }
        apply_swapvar_guard(&mut lines, &ids);
        let mut new_text = lines.join(newline);
        if trailing {
            new_text.push_str(newline);
        }
        if new_text != text {
            atomic_write(&path, &new_text)?;
        }
    }
    Ok(())
}

/// 把所有 `Master<name>.ini` 的前进键同步为全局设置，后退键统一留空。
/// 返回实际发生改动的文件数，保留原换行风格。
pub fn apply_global_forward_key(mods_dir: &Path, key: &str) -> Result<usize> {
    let key = validate_key(key)?;
    if !mods_dir.exists() {
        return Ok(0);
    }
    let mut changed = 0;
    for entry in fs::read_dir(mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let lower = file_name.to_ascii_lowercase();
        if !lower.ends_with(".ini") || lower.contains("disabled") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).to_string();
        if parse_master_namespace(&text).is_none() {
            continue;
        }
        let Some(sec_start) = lines_find_header(&text, "[keyswap]") else {
            continue;
        };
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let trailing = text.ends_with('\n');
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
            .collect();
        if trailing {
            lines.pop();
        }
        let sec_end = lines
            .iter()
            .enumerate()
            .skip(sec_start + 1)
            .find(|(_, l)| l.trim_start().starts_with('['))
            .map(|(i, _)| i)
            .unwrap_or(lines.len());
        let mut key_idx = None;
        let mut back_idx = None;
        for (idx, line) in lines.iter().enumerate().take(sec_end).skip(sec_start + 1) {
            let trimmed = line.trim();
            if trimmed.starts_with(';') || trimmed.starts_with('#') {
                continue;
            }
            if let Some((lhs, _)) = line.split_once('=')
                && lhs.trim().eq_ignore_ascii_case("key")
                && key_idx.is_none()
            {
                key_idx = Some(idx);
            } else if let Some((lhs, _)) = line.split_once('=')
                && lhs.trim().eq_ignore_ascii_case("back")
                && back_idx.is_none()
            {
                back_idx = Some(idx);
            }
        }
        if key_idx.is_none() {
            let insert_at = sec_start + 1;
            lines.insert(insert_at, format!("key = {key}"));
            if let Some(idx) = back_idx.as_mut()
                && *idx >= insert_at
            {
                *idx += 1;
            }
            key_idx = Some(insert_at);
        }
        if let Some(idx) = key_idx {
            let old = &lines[idx];
            let lhs = old
                .split_once('=')
                .map(|(l, _)| l.trim_end())
                .unwrap_or("key");
            lines[idx] = format!("{lhs} = {key}");
        }
        if back_idx.is_none() {
            let insert_at = key_idx.unwrap_or(sec_start + 1) + 1;
            lines.insert(insert_at, "back =".to_string());
            back_idx = Some(insert_at);
        }
        if let Some(idx) = back_idx {
            let old = &lines[idx];
            let lhs = old
                .split_once('=')
                .map(|(l, _)| l.trim_end())
                .unwrap_or("back");
            lines[idx] = format!("{lhs} =");
        }
        let mut out = lines.join(newline);
        if trailing {
            out.push_str(newline);
        }
        if out != text {
            atomic_write(&path, &out)?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn lines_find_header(text: &str, header_lower: &str) -> Option<usize> {
    text.lines()
        .position(|line| line.trim().eq_ignore_ascii_case(header_lower))
}

fn mod_ini_paths(mod_dir: &Path) -> Vec<PathBuf> {
    fn collect_inis(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("disabled")
                {
                    continue;
                }
                collect_inis(&path, out);
            } else if path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ini"))
                .unwrap_or(false)
                && !path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("disabled")
            {
                out.push(path);
            }
        }
    }

    let mut inis = Vec::new();
    collect_inis(mod_dir, &mut inis);
    inis.sort();
    inis
}

/// 从 mod 文件夹里的 ini 截取第一个有效 `hash = <hex>`（跳过注释与 disabled 文件）。
pub fn extract_first_hash(mod_dir: &Path) -> Option<String> {
    for ini in mod_ini_paths(mod_dir) {
        let Ok(bytes) = fs::read(&ini) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes);
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with(';') || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            if !key.trim().eq_ignore_ascii_case("hash") {
                continue;
            }
            let value = value.trim();
            if !value.is_empty() && value.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn is_position_section_header(line: &str) -> bool {
    let trimmed = line.trim();
    if !(trimmed.starts_with('[') && trimmed.ends_with(']')) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("textureoverride") && lower.contains("position")
}

/// 角色 Master 的 `[TextureOverride<name>Position]` 还没有生效的 hash 时，
/// 写入从第一个启用的 mod 提取出的 hash；已有有效 hash 则不改。
pub fn fill_master_position_hash(mods_dir: &Path, character: &str, hash: &str) -> Result<bool> {
    let chars = scan_characters(mods_dir)?;
    let Some(found) = chars
        .into_iter()
        .find(|c| c.name.eq_ignore_ascii_case(character))
    else {
        return Ok(false);
    };
    let path = mods_dir.join(&found.file_name);
    let text = String::from_utf8_lossy(&fs::read(&path)?).to_string();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing = text.ends_with('\n');
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if trailing {
        lines.pop();
    }

    let Some(sec_start) = lines.iter().position(|l| is_position_section_header(l)) else {
        lines.push(String::new());
        lines.push(format!("[TextureOverride{}Position]", found.name));
        lines.push(format!("hash = {hash}"));
        lines.push("$active = 1".to_string());
        let mut out = lines.join(newline);
        if trailing {
            out.push_str(newline);
        }
        atomic_write(&path, &out)?;
        return Ok(true);
    };
    let sec_end = lines
        .iter()
        .enumerate()
        .skip(sec_start + 1)
        .find(|(_, l)| l.trim_start().starts_with('['))
        .map(|(i, _)| i)
        .unwrap_or(lines.len());

    let has_active_hash = lines[sec_start + 1..sec_end].iter().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with(';') || trimmed.starts_with('#') {
            return false;
        }
        trimmed.split_once('=').is_some_and(|(key, value)| {
            key.trim().eq_ignore_ascii_case("hash") && !value.trim().is_empty()
        })
    });
    if has_active_hash {
        return Ok(false);
    }

    let placeholder = (sec_start + 1..sec_end).find(|&i| {
        let trimmed = lines[i].trim_start();
        (trimmed.starts_with(';') || trimmed.starts_with('#'))
            && trimmed.to_ascii_lowercase().contains("hash")
    });
    match placeholder {
        Some(i) => lines[i] = format!("hash = {hash}"),
        None => lines.insert(sec_start + 1, format!("hash = {hash}")),
    }
    let mut out = lines.join(newline);
    if trailing {
        out.push_str(newline);
    }
    atomic_write(&path, &out)?;
    Ok(true)
}

fn master_has_active_position_hash(mods_dir: &Path, character: &str) -> Result<bool> {
    let chars = scan_characters(mods_dir)?;
    let Some(found) = chars
        .into_iter()
        .find(|c| c.name.eq_ignore_ascii_case(character))
    else {
        return Ok(false);
    };
    let path = mods_dir.join(&found.file_name);
    let text = String::from_utf8_lossy(&fs::read(&path)?).to_string();
    let lines: Vec<&str> = text.lines().collect();
    let Some(sec_start) = lines.iter().position(|l| is_position_section_header(l)) else {
        return Ok(false);
    };
    let sec_end = lines
        .iter()
        .enumerate()
        .skip(sec_start + 1)
        .find(|(_, l)| l.trim_start().starts_with('['))
        .map(|(i, _)| i)
        .unwrap_or(lines.len());
    Ok(lines[sec_start + 1..sec_end].iter().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with(';') || trimmed.starts_with('#') {
            return false;
        }
        trimmed.split_once('=').is_some_and(|(key, value)| {
            key.trim().eq_ignore_ascii_case("hash") && !value.trim().is_empty()
        })
    }))
}

/// 只有角色 Master 的 Position 还没有生效 hash 时才扫描 mod 文件夹，
/// 避免每次开启大 mod 都递归遍历所有子目录。
fn ensure_master_position_hash(mods_dir: &Path, source: &Path, meta: &ModMeta) -> Result<()> {
    if master_has_active_position_hash(mods_dir, &meta.character)? {
        return Ok(());
    }
    let Some(hash) = extract_first_hash(source) else {
        return Ok(());
    };
    fill_master_position_hash(mods_dir, &meta.character, &hash)?;
    Ok(())
}

/// 开启 mod 时若对应角色的 Master<name>.ini 还不存在，按全局前进键自动创建。
fn ensure_character_master(mods_dir: &Path, character: &str, forward_key: &str) -> Result<()> {
    let chars = scan_characters(mods_dir)?;
    if chars.iter().any(|c| c.name.eq_ignore_ascii_case(character)) {
        return Ok(());
    }
    let key = validate_key(forward_key).unwrap_or('k');
    match create_character(mods_dir, character, &key.to_string()) {
        Ok(_) | Err(Error::CharacterExists(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

/// 开启 mod：在 Mods/LiAmodsManager 下创建指向库中的 junction。
/// 可选择对已归类的角色实行互斥。若 mod 有元数据，则更新 Master 的循环列表，
/// 并在该角色还没有 Position hash 时截取此 mod 的第一个 hash 写入 Master。
/// 对应角色尚未创建时自动生成 Master 文件。
pub fn enable_mod(profile: &Profile, id: &str) -> Result<()> {
    if !profile.exclusive_character_mods {
        return enable_mod_with_master(profile, id);
    }
    let source = resolve_mod_dir(profile, id)?;
    let character = read_meta(&source)
        .map(|meta| meta.character)
        .unwrap_or_else(|| {
            let mut parts = Path::new(id).components();
            let category = parts.next();
            if let (Some(category), Some(_)) = (category, parts.next()) {
                category.as_os_str().to_string_lossy().into_owned()
            } else {
                OTHER_CHARACTER.to_string()
            }
        });
    if !is_exclusive_character(&character) {
        return enable_mod_with_master(profile, id);
    }

    let mut disabled = Vec::new();
    let result = (|| {
        for item in scan_mods(profile)? {
            if item.enabled
                && item.character.eq_ignore_ascii_case(&character)
                && !same_path(Path::new(&item.source), &source)
            {
                disable_mod(profile, &item.id)?;
                disabled.push(item.id);
            }
        }
        enable_mod_with_master(profile, id)
    })();
    if result.is_err() {
        for peer in disabled {
            let _ = enable_mod_with_master(profile, &peer);
        }
    }
    result
}

fn enable_mod_with_master(profile: &Profile, id: &str) -> Result<()> {
    let source = resolve_mod_dir(profile, id)?;
    let leaf = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| Error::InvalidModName(id.to_string()))?;
    let leaf = validate_mod_name(&leaf)?;
    let meta = read_meta(&source);
    if endfield::framework(profile, &source, meta.as_ref()) == Some(Framework::Eff) {
        return endfield::enable(profile, &source, &leaf, meta.as_ref());
    }
    fs::create_dir_all(managed_mods_dir(&profile.mods_dir))?;
    let link_path = managed_link_path(&profile.mods_dir, &leaf);
    let legacy_path = legacy_link_path(&profile.mods_dir, &leaf);
    let sync_master = |meta: &ModMeta| {
        if profile.is_endfield() {
            import::gate_inis_in_dir(&source, &meta.character, meta.swapvar_id)?;
        }
        ensure_character_master(&profile.mods_dir, &meta.character, &profile.forward_key)?;
        if profile.is_endfield()
            && let Some(master) = scan_characters(&profile.mods_dir)?
                .into_iter()
                .find(|c| c.name.eq_ignore_ascii_case(&meta.character))
        {
            endfield::repair_position(
                &profile.mods_dir.join(master.file_name),
                [source.as_path()],
            )?;
        } else {
            ensure_master_position_hash(&profile.mods_dir, &source, meta)?;
        }
        set_swapvar_member(&profile.mods_dir, &meta.character, meta.swapvar_id, true)
    };

    if link::exists(&link_path) {
        if !link_matches(&link_path, &source) {
            return Err(Error::LinkTargetMismatch(id.to_string()));
        }
        if let Some(meta) = &meta {
            sync_master(meta)?;
        }
        return Ok(());
    }
    if link_path.exists() {
        return Err(Error::TargetNotLink(id.to_string()));
    }

    let legacy_matching = link::exists(&legacy_path) && link_matches(&legacy_path, &source);
    if legacy_path.exists() && !legacy_matching {
        if link::exists(&legacy_path) {
            return Err(Error::LinkTargetMismatch(id.to_string()));
        }
        return Err(Error::TargetNotLink(id.to_string()));
    }

    let source_abs = fs::canonicalize(&source)?;
    if let Some(meta) = &meta {
        sync_master(meta)?;
    }
    if let Err(e) = link::create(&source_abs, &link_path) {
        if let Some(meta) = &meta {
            let _ = set_swapvar_member(&profile.mods_dir, &meta.character, meta.swapvar_id, false);
        }
        return Err(e);
    }
    if legacy_matching && let Err(e) = link::delete(&legacy_path) {
        let _ = link::delete(&link_path);
        if let Some(meta) = &meta {
            let _ = set_swapvar_member(&profile.mods_dir, &meta.character, meta.swapvar_id, false);
        }
        return Err(e);
    }
    Ok(())
}

fn matching_mod_links(profile: &Profile, leaf: &str, source: &Path) -> Vec<PathBuf> {
    let managed = managed_link_path(&profile.mods_dir, leaf);
    let legacy = legacy_link_path(&profile.mods_dir, leaf);
    let mut paths = Vec::new();
    if link_matches(&managed, source) {
        paths.push(managed.clone());
    }
    if legacy != managed && link_matches(&legacy, source) {
        paths.push(legacy);
    }
    paths
}

fn is_exclusive_character(character: &str) -> bool {
    !character.is_empty() && !character.eq_ignore_ascii_case(OTHER_CHARACTER)
}

pub fn sync_active_mods(profile: &Profile) -> Result<Vec<String>> {
    let endfield = profile.is_endfield();
    if (!endfield && !profile.exclusive_character_mods)
        || profile.mods_dir.as_os_str().is_empty()
        || profile.library_dir.as_os_str().is_empty()
    {
        return Ok(Vec::new());
    }
    let mut active = std::collections::HashSet::new();
    let mut keep = Vec::new();
    let mut disabled: Vec<ModInfo> = Vec::new();
    let result = (|| {
        let mods = scan_mods(profile)?;
        if endfield {
            endfield::repair_masters(&profile.mods_dir, &mods)?;
        }
        for item in mods.into_iter().filter(|item| item.enabled) {
            if profile.exclusive_character_mods
                && is_exclusive_character(&item.character)
                && !active.insert(item.character.to_ascii_lowercase())
            {
                disable_mod(profile, &item.id)?;
                disabled.push(item);
            } else if item.swapvar_id.is_some() || item.framework == Some(Framework::Eff) {
                keep.push(item);
            }
        }
        for item in keep {
            if endfield
                || disabled.iter().any(|other| {
                    other.swapvar_id == item.swapvar_id
                        && other.character.eq_ignore_ascii_case(&item.character)
                })
            {
                enable_mod_with_master(profile, &item.id)?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for item in disabled {
            let _ = enable_mod_with_master(profile, &item.id);
        }
        return Err(error);
    }
    Ok(disabled.into_iter().map(|item| item.id).collect())
}

/// 关闭 mod：只删除 Mods/LiAmodsManager 下指向库中该 mod 的 junction，
/// 并兼容清理旧版直接放在 Mods 根目录的链接；同时从 Master 的 `$swapvar` 移除其编号。
pub fn disable_mod(profile: &Profile, id: &str) -> Result<()> {
    let source = resolve_mod_dir(profile, id)?;
    let leaf = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| Error::InvalidModName(id.to_string()))?;
    let leaf = validate_mod_name(&leaf)?;
    let link_path = managed_link_path(&profile.mods_dir, &leaf);
    let legacy_path = legacy_link_path(&profile.mods_dir, &leaf);
    let paths = matching_mod_links(profile, &leaf, &source);
    let meta = read_meta(&source);
    if endfield::framework(profile, &source, meta.as_ref()) == Some(Framework::Eff) {
        match endfield::link_path(profile, &leaf) {
            Ok(path) if link_matches(&path, &source) => {
                link::delete(&path)?;
                if paths.is_empty() {
                    return Ok(());
                }
            }
            Ok(path) if paths.is_empty() => return Err(endfield::conflict(&path, id)),
            Err(e) if paths.is_empty() => return Err(e),
            _ => {}
        }
    }
    if !paths.is_empty() {
        for path in paths {
            link::delete(&path)?;
        }
        if let Some(meta) = read_meta(&source) {
            let _ = set_swapvar_member(&profile.mods_dir, &meta.character, meta.swapvar_id, false);
        }
        return Ok(());
    }
    if link::exists(&link_path) || link::exists(&legacy_path) {
        return Err(Error::LinkTargetMismatch(id.to_string()));
    }
    if link_path.exists() || legacy_path.exists() {
        return Err(Error::TargetNotLink(id.to_string()));
    }
    Err(Error::ModNotEnabled(id.to_string()))
}

/// 把旧版直接放在 Mods 根目录、且指向本 Mod 库的 junction 迁移到 Mods/LiAmodsManager。
pub fn migrate_legacy_links(profile: &Profile) -> Result<usize> {
    if !profile.mods_dir.is_dir() || !profile.library_dir.is_dir() {
        return Ok(0);
    }
    // mods_dir 本身就是 LiAmodsManager 时，目录内的链接已经是最终位置，不能再“迁移”到自己里面。
    if managed_mods_dir(&profile.mods_dir) == profile.mods_dir {
        return Ok(0);
    }
    let Ok(library_abs) = fs::canonicalize(&profile.library_dir) else {
        return Ok(0);
    };
    let mut migrated = 0;
    for entry in fs::read_dir(&profile.mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !link::exists(&path) {
            continue;
        }
        let Some(target) = link::target(&path) else {
            continue;
        };
        let Ok(target_abs) = fs::canonicalize(&target) else {
            continue;
        };
        if !target_abs.starts_with(&library_abs) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(name) = validate_mod_name(&name) else {
            continue;
        };
        let dest = managed_link_path(&profile.mods_dir, &name);
        if dest.exists() {
            if link_matches(&dest, &target_abs) {
                link::delete(&path)?;
                migrated += 1;
            }
            continue;
        }
        fs::create_dir_all(managed_mods_dir(&profile.mods_dir))?;
        link::create(&target_abs, &dest)?;
        link::delete(&path)?;
        migrated += 1;
    }
    Ok(migrated)
}

pub const TRASH_DIR: &str = "_trash";

/// 删除 mod：若已开启则先关闭（删 junction 并移出 Master 的 `$swapvar`），
/// 然后把 mod 文件夹移入库内 `_trash/` 备份目录（可手动恢复），返回备份相对路径。
pub fn delete_mod(profile: &Profile, id: &str) -> Result<String> {
    let source = resolve_mod_dir(profile, id)?;
    let leaf = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| Error::InvalidModName(id.to_string()))?;
    let leaf = validate_mod_name(&leaf)?;
    if deployed(
        profile,
        &leaf,
        &source,
        endfield::framework(profile, &source, read_meta(&source).as_ref()),
    ) {
        disable_mod(profile, id)?;
    }
    let trash_dir = profile.library_dir.join(TRASH_DIR);
    fs::create_dir_all(&trash_dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest = unique_dir_path(&trash_dir, &format!("{stamp}-{leaf}"));
    fs::rename(&source, &dest)?;
    if let Some(parent) = source.parent() {
        remove_unused_category(profile, parent);
    }
    let backup_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| leaf.clone());
    Ok(format!("{TRASH_DIR}/{backup_name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_profile(dir: &Path) -> Profile {
        Profile {
            game: "ZZZ".into(),
            migoto_root: dir.join("3dm"),
            mods_dir: dir.join("3dm").join("Mods"),
            library_dir: dir.join("library"),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        }
    }

    #[test]
    fn master_content_matches_expected() {
        let content = master_ini_content("Raiden", 'k');
        assert!(content.contains("namespace = Raiden\\Master\n"));
        assert!(content.contains(
            "[Constants]\nglobal persist $swapvar = 0\nglobal $active\nglobal $creditinfo = 0\nglobal $swapvar_ok\n"
        ));
        assert!(content.contains("[KeySwap]\ncondition = $active == 1\nkey = k\nback =\ntype = cycle\n$swapvar =\n$creditinfo = 0\n"));
        assert!(content.contains("[Present]\npost $active = 0\n"));
        assert!(content.contains("[TextureOverrideRaidenPosition]\n"));
        assert!(!content.contains("; swapvar-guard-start"));
        assert!(content.contains("$active = 1\n"));
    }

    #[test]
    fn swapvar_guard_follows_cycle_list() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "EllenJoe", "k").unwrap();
        let master_path = profile.mods_dir.join("MasterEllenJoe.ini");

        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("type = cycle\n$swapvar =\n"));
        assert!(!master.contains("; swapvar-guard-start"));
        assert!(!master.contains("$swapvar_ok = 0"));

        set_swapvar_member(&profile.mods_dir, "EllenJoe", 444, true).unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("global persist $swapvar = 444\n"));
        assert!(master.contains("type = cycle\n$swapvar = 444\n"));
        assert!(master.contains(
            "; swapvar-guard-start\n$swapvar_ok = 0\nif $swapvar == 444\n\t$swapvar_ok = 1\nendif\nif $swapvar_ok == 0\n\t$swapvar = 444\nendif\n; swapvar-guard-end\n"
        ));
        assert!(!master.contains("if $swapvar == 0\n"));

        set_swapvar_member(&profile.mods_dir, "EllenJoe", 555, true).unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("global persist $swapvar = 444\n"));
        assert!(master.contains("type = cycle\n$swapvar = 444,555\n"));
        assert!(master.contains("if $swapvar == 444\n"));
        assert!(master.contains("if $swapvar == 555\n"));

        // 移除第一个编号后，兜底值顺延到仍有效的下一个编号
        set_swapvar_member(&profile.mods_dir, "EllenJoe", 444, false).unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("global persist $swapvar = 555\n"));
        assert!(master.contains("type = cycle\n$swapvar = 555\n"));
        assert!(!master.contains("if $swapvar == 444\n"));
        assert!(master.contains("if $swapvar == 555\n"));

        // 全部关闭后不保留守卫块，也不写 0
        set_swapvar_member(&profile.mods_dir, "EllenJoe", 555, false).unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("type = cycle\n$swapvar =\n"));
        assert!(!master.contains("; swapvar-guard-start"));
    }

    #[test]
    fn sync_master_guards_upgrades_old_master() {
        let tmp = tempdir().unwrap();
        let mods = tmp.path().join("Mods");
        fs::create_dir_all(&mods).unwrap();
        let old = "; old\r\nnamespace = EllenJoe\\Master\r\n\r\n[Constants]\r\n\
global persist $swapvar = 0\r\nglobal $active\r\nglobal $creditinfo = 0\r\n\r\n\
[KeySwap]\r\ncondition = $active == 1\r\nkey = k\r\nback = j\r\ntype = cycle\r\n\
$swapvar = 123\r\n$creditinfo = 0\r\n\r\n[Present]\r\npost $active = 0\r\n\r\n\
[TextureOverrideEllenJoePosition]\r\nhash = deadbeef\r\n$active = 1\r\n";
        let path = mods.join("MasterEllenJoe.ini");
        fs::write(&path, old).unwrap();
        sync_master_guards(&mods).unwrap();
        let merged = fs::read_to_string(&path).unwrap();
        assert!(merged.contains("global $creditinfo = 0\r\nglobal $swapvar_ok\r\n"));
        assert!(merged.contains(
            "; swapvar-guard-start\r\n$swapvar_ok = 0\r\nif $swapvar == 123\r\n\t$swapvar_ok = 1\r\nendif\r\nif $swapvar_ok == 0\r\n\t$swapvar = 123\r\nendif\r\n; swapvar-guard-end\r\n$active = 1\r\n"
        ));
        // 再次同步不重复插入
        sync_master_guards(&mods).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), merged);
    }

    #[test]
    fn character_create_scan_delete_roundtrip() {
        let tmp = tempdir().unwrap();
        let mods = tmp.path().join("Mods");
        let created = create_character(&mods, "Raiden", "K").unwrap();
        assert_eq!(created.file_name, "MasterRaiden.ini");
        assert_eq!(created.key.as_deref(), Some("k"));
        assert_eq!(created.back, None);

        let chars = scan_characters(&mods).unwrap();
        assert_eq!(chars.len(), 1);
        assert_eq!(chars[0].name, "Raiden");
        assert_eq!(chars[0].key.as_deref(), Some("k"));
        assert_eq!(chars[0].back, None);

        assert!(matches!(
            create_character(&mods, "Raiden", "a"),
            Err(Error::CharacterExists(_))
        ));
        assert!(matches!(
            create_character(&mods, "bad name", "a"),
            Err(Error::InvalidName(_))
        ));
        assert!(matches!(
            create_character(&mods, "Firefly", "ab"),
            Err(Error::InvalidKey)
        ));

        delete_character(&mods, "Raiden").unwrap();
        assert!(scan_characters(&mods).unwrap().is_empty());
        assert!(matches!(
            delete_character(&mods, "Raiden"),
            Err(Error::CharacterNotFound(_))
        ));
    }

    #[test]
    fn ignored_ini_without_master_namespace() {
        let tmp = tempdir().unwrap();
        let mods = tmp.path().join("Mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(
            mods.join("mod.ini"),
            "[TextureOverrideSomething]\nhash = 1234\n",
        )
        .unwrap();
        fs::write(mods.join("MasterBad.ini"), "namespace = Other\\Thing\n").unwrap();
        fs::write(mods.join("DISABLEDMasterX.ini"), "namespace = X\\Master\n").unwrap();
        assert!(scan_characters(&mods).unwrap().is_empty());
    }

    #[test]
    fn mod_enable_disable_junction_roundtrip() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_a = profile.library_dir.join("ModA");
        fs::create_dir_all(&mod_a).unwrap();
        fs::write(mod_a.join("mod.ini"), "[Constants]\n").unwrap();
        fs::write(mod_a.join("tex.dds"), b"fake").unwrap();

        let mods = scan_mods(&profile).unwrap();
        assert_eq!(mods.len(), 1);
        assert!(!mods[0].enabled);

        enable_mod(&profile, "ModA").unwrap();
        let link_path = managed_link_path(&profile.mods_dir, "ModA");
        assert!(link::exists(&link_path));
        assert!(profile.mods_dir.join(MANAGED_MODS_DIRNAME).is_dir());
        let mods = scan_mods(&profile).unwrap();
        assert!(mods[0].enabled);
        // junction 下能读到源文件
        assert!(link_path.join("mod.ini").is_file());

        // 幂等
        enable_mod(&profile, "ModA").unwrap();

        disable_mod(&profile, "ModA").unwrap();
        assert!(!link_path.exists());
        assert!(!link::exists(&link_path));
        assert!(mod_a.join("mod.ini").is_file());
        assert!(mod_a.join("tex.dds").is_file());
        assert!(!scan_mods(&profile).unwrap()[0].enabled);

        assert!(matches!(
            disable_mod(&profile, "ModA"),
            Err(Error::ModNotEnabled(_))
        ));
    }

    #[test]
    fn refuses_to_touch_real_directory_or_foreign_link() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_a = profile.library_dir.join("ModA");
        fs::create_dir_all(&mod_a).unwrap();
        let real_dir = managed_link_path(&profile.mods_dir, "ModA");
        fs::create_dir_all(&real_dir).unwrap();

        assert!(matches!(
            enable_mod(&profile, "ModA"),
            Err(Error::TargetNotLink(_))
        ));
        assert!(matches!(
            disable_mod(&profile, "ModA"),
            Err(Error::TargetNotLink(_))
        ));
        assert!(real_dir.is_dir());

        // 指向别处的 junction 不该被 enable/disable 动
        let other = tmp.path().join("Other");
        fs::create_dir_all(&other).unwrap();
        let mod_b = profile.library_dir.join("ModB");
        fs::create_dir_all(&mod_b).unwrap();
        link::create(&other, &managed_link_path(&profile.mods_dir, "ModB")).unwrap();
        assert!(matches!(
            enable_mod(&profile, "ModB"),
            Err(Error::LinkTargetMismatch(_))
        ));
        assert!(matches!(
            disable_mod(&profile, "ModB"),
            Err(Error::LinkTargetMismatch(_))
        ));
        assert!(link::exists(&managed_link_path(&profile.mods_dir, "ModB")));
    }

    #[test]
    fn profile_roundtrip() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("cfg").join("config.json");
        let mut profile = test_profile(tmp.path());
        profile.game = "终末地".into();
        profile.exclusive_character_mods = true;
        save_profile(&path, &profile).unwrap();
        let loaded = load_profile(&path).unwrap().unwrap();
        assert_eq!(loaded, profile);
        assert!(loaded.exclusive_character_mods);
        assert!(
            load_profile(&tmp.path().join("missing.json"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn profile_normalized_defaults_library_next_to_mods() {
        let tmp = tempdir().unwrap();
        let mods = tmp.path().join("ZZMI").join("Mods");
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: tmp.path().join("ZZMI"),
            mods_dir: mods.clone(),
            library_dir: PathBuf::new(),
            forward_key: " K ".into(),
            exclusive_character_mods: false,
        }
        .normalized();
        assert_eq!(
            profile.library_dir,
            tmp.path().join("ZZMI").join("ModLibrary")
        );
        assert_eq!(
            mods.parent().unwrap().join("ModLibrary"),
            profile.library_dir
        );
        assert_eq!(profile.forward_key, "k");
    }

    #[test]
    fn legacy_root_links_are_migrated_into_managed_dir() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_dir = profile.library_dir.join("EllenJoe/ModA");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = 1\n").unwrap();
        fs::create_dir_all(&profile.mods_dir).unwrap();
        let legacy = legacy_link_path(&profile.mods_dir, "ModA");
        link::create(&mod_dir, &legacy).unwrap();
        assert!(scan_mods(&profile).unwrap()[0].enabled);

        assert_eq!(migrate_legacy_links(&profile).unwrap(), 1);
        assert!(!legacy.exists());
        assert!(link::exists(&managed_link_path(&profile.mods_dir, "ModA")));
        assert!(scan_mods(&profile).unwrap()[0].enabled);
    }

    #[test]
    fn managed_mods_dir_is_not_nested_when_mods_dir_is_already_named() {
        let tmp = tempdir().unwrap();
        let mods_dir = tmp
            .path()
            .join("ZZMI")
            .join("Mods")
            .join(MANAGED_MODS_DIRNAME);
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: tmp.path().join("ZZMI"),
            mods_dir: mods_dir.clone(),
            library_dir: tmp.path().join("ZZMI").join("ModLibrary"),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        };
        let mod_dir = profile.library_dir.join("ModA");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[Constants]\n").unwrap();

        assert_eq!(managed_mods_dir(&mods_dir), mods_dir);
        enable_mod(&profile, "ModA").unwrap();
        let link_path = mods_dir.join("ModA");
        assert!(link::exists(&link_path));
        assert!(!mods_dir.join(MANAGED_MODS_DIRNAME).exists());
        assert!(scan_mods(&profile).unwrap()[0].enabled);

        // 已就位的链接不会再被迁移逻辑当成旧链接删除或嵌套。
        assert_eq!(migrate_legacy_links(&profile).unwrap(), 0);
        assert!(link::exists(&link_path));

        disable_mod(&profile, "ModA").unwrap();
        assert!(!link::exists(&link_path));
        assert!(!mods_dir.join(MANAGED_MODS_DIRNAME).exists());
    }

    #[test]
    fn default_library_stays_sibling_of_mods_for_managed_mods_dir() {
        let tmp = tempdir().unwrap();
        let mods_dir = tmp.path().join("ZZMI").join("Mods").join("liamodsmanager");
        assert_eq!(
            default_library_dir(&mods_dir),
            tmp.path().join("ZZMI").join("ModLibrary")
        );
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: tmp.path().join("ZZMI"),
            mods_dir,
            library_dir: PathBuf::new(),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        }
        .normalized();
        assert_eq!(
            profile.library_dir,
            tmp.path().join("ZZMI").join("ModLibrary")
        );
    }

    #[test]
    fn zone_identifier_parse() {
        let zi = parse_zone_identifier(
            "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://gamebanana.com/\r\nHostUrl=https://filecache46.gamebanana.com/mods/a.zip\0\r\n",
        );
        assert!(zi.is_gamebanana());
        assert_eq!(zi.zone_id, "3");
        assert_eq!(zi.host_url, "https://filecache46.gamebanana.com/mods/a.zip");
        assert!(
            !parse_zone_identifier("[ZoneTransfer]\nHostUrl=https://example.com/a.zip\n")
                .is_gamebanana()
        );
    }

    #[test]
    fn swapvar_gate_wraps_hash_sections() {
        let ini = "[TextureOverrideA]\nhash = 1234\nhandling = skip\n\n; trailing comment\n[TextureOverrideB]\nhash = abcd\n\n[ResourceX]\nfilename = x.dds\n";
        let out = apply_swapvar_gate(ini, "EllenJoe", 555);
        assert!(out.contains(
            "[TextureOverrideA]\nhash = 1234\nif $\\EllenJoe\\Master\\swapvar==555\n\thandling = skip\nendif\n"
        ));
        assert!(out.contains(
            "[TextureOverrideB]\nhash = abcd\nif $\\EllenJoe\\Master\\swapvar==555\nendif\n"
        ));
        assert!(out.contains("[ResourceX]\nfilename = x.dds\n"));
        assert!(!out.contains("match_priority"));
    }

    #[test]
    fn swapvar_gate_preserves_crlf() {
        let ini = "[A]\r\nhash = 1\r\nhandling = skip\r\n";
        let out = apply_swapvar_gate(ini, "EllenJoe", 42);
        assert!(out.contains("endif\r\n"));
        assert!(!out.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn match_character_uses_wiki_names_only() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("EllenJoeOriginalProportions");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("EllenJoeOriginalProportions.ini"), "[A]\n").unwrap();
        let wiki = vec!["EllenJoe".to_string(), "Soldier11".to_string()];
        assert_eq!(match_character(&dir, &wiki), "EllenJoe");

        let other = tmp.path().join("RandomStuff");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("mod.ini"), "[A]\n").unwrap();
        assert_eq!(match_character(&other, &wiki), OTHER_CHARACTER);
    }

    #[test]
    fn match_character_handles_split_remielle_name_and_avoids_variant_false_positive() {
        let tmp = tempdir().unwrap();
        let wiki = vec![
            "Aria".to_string(),
            "RemielleDan".to_string(),
            "EllenJoe".to_string(),
            "Soldier11".to_string(),
        ];

        let floral = tmp
            .path()
            .join("Remielle Floral Love Dance by LunarBun 3.2 FIX");
        fs::create_dir_all(floral.join("Dan")).unwrap();
        fs::write(floral.join("Dan/Dan.ini"), "[A]\n").unwrap();
        assert_eq!(match_character(&floral, &wiki), "RemielleDan");

        let seraphic = tmp.path().join("炽天使之罪");
        fs::create_dir_all(&seraphic).unwrap();
        fs::write(
            seraphic.join("Remielle_OG Variant&Seraphic Sin_Toggle.ini"),
            "[A]\n",
        )
        .unwrap();
        assert_eq!(match_character(&seraphic, &wiki), "RemielleDan");

        let aria = tmp.path().join("[Mushoku] Aria KFC Skin");
        fs::create_dir_all(&aria).unwrap();
        fs::write(aria.join("AriaKfc.ini"), "[A]\n").unwrap();
        assert_eq!(match_character(&aria, &wiki), "Aria");

        let plain_variant = tmp.path().join("VariantSkin");
        fs::create_dir_all(&plain_variant).unwrap();
        fs::write(plain_variant.join("Variant.ini"), "[A]\n").unwrap();
        assert_eq!(match_character(&plain_variant, &wiki), OTHER_CHARACTER);
    }

    #[test]
    fn dropped_mods_use_selected_character_and_preserve_sources() {
        use std::io::Write;

        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let folder = tmp.path().join("Folder.Mod");
        fs::create_dir(&folder).unwrap();
        let ini = "[TextureOverrideMod]\nhash = deadbeef\n";
        fs::write(folder.join("mod.ini"), ini).unwrap();
        let archive = tmp.path().join("Pack.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file("mod.ini", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(ini.as_bytes()).unwrap();
        zip.finish().unwrap();

        for (path, name) in [(&folder, "Folder.Mod"), (&archive, "Pack")] {
            let entries = import::import_dropped_mod(&profile, path, "Belle", "now").unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].id, format!("Belle/{name}"));
            let imported =
                fs::read_to_string(profile.library_dir.join(&entries[0].id).join("mod.ini"))
                    .unwrap();
            assert!(imported.contains(r"$\Belle\Master\swapvar"));
            assert!(path.exists());
        }
        assert_eq!(fs::read_to_string(folder.join("mod.ini")).unwrap(), ini);
        assert!(import::import_dropped_mod(&profile, &folder, "../Other", "now").is_err());
        assert_eq!(scan_mods(&profile).unwrap().len(), 2);
    }

    #[test]
    fn character_categories_use_library_directories_and_keep_mods_safe() {
        let tmp = tempdir().unwrap();
        let library = tmp.path().join("ModLibrary");
        let category = create_character_category(&library, "Perlica").unwrap();
        let category_dir = library.join("Perlica");
        assert!(category_dir.is_dir());
        assert!(fs::read_dir(&category_dir).unwrap().next().is_none());
        assert_eq!(scan_character_categories(&library).unwrap(), vec![category]);

        fs::create_dir(library.join(OTHER_CHARACTER)).unwrap();
        let legacy = library.join("LegacyMod");
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("mod.ini"), "[Constants]\n").unwrap();
        let mod_dir = category_dir.join("DemoMod");
        fs::create_dir(&mod_dir).unwrap();
        assert_eq!(scan_character_categories(&library).unwrap().len(), 1);
        assert!(delete_character_category(&library, "Perlica").is_err());
        assert!(mod_dir.is_dir());
        assert!(delete_character_category(&library, "LegacyMod").is_err());

        fs::remove_dir(&mod_dir).unwrap();
        delete_character_category(&library, "Perlica").unwrap();
        assert!(scan_character_categories(&library).unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn eff_library_and_plugin_lifecycle() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        let folder = tmp.path().join("Plain");
        fs::create_dir(&folder).unwrap();
        let ini = "\u{feff}[Mod]\r\nformat = 3\r\nassembly_version=1\r\n[ReplaceBody]\r\nhash = deadbeef\r\n";
        fs::write(folder.join("mod.ini"), ini).unwrap();
        assert_eq!(endfield::framework(&profile, &folder, None), None);
        profile.game = "终末地".into();
        let wrapper = tmp.path().join("Wrapper");
        fs::create_dir(&wrapper).unwrap();
        fs::rename(&folder, wrapper.join("Inner")).unwrap();
        let imported = import::import_dropped_mod(&profile, &wrapper, "Yvonne", "now").unwrap();
        let id = &imported[0].id;
        let source = profile.library_dir.join(id);
        assert_eq!(read_meta(&source).unwrap().framework, Some(Framework::Eff));
        assert!(matches!(
            enable_mod(&profile, id),
            Err(Error::InvalidProfile(_))
        ));
        let game = tmp.path().join("游戏");
        fs::create_dir(&game).unwrap();
        fs::write(game.join("Endfield.exe"), []).unwrap();
        let cfg = serde_json::json!({"Importers":{"EFMI":{"Importer":{"game_folder":game}}}});
        fs::write(
            tmp.path().join("XXMI Launcher Config.json"),
            cfg.to_string(),
        )
        .unwrap();
        let path = game.join("plugin/mods/Wrapper");
        enable_mod(&profile, id).unwrap();
        sync_active_mods(&profile).unwrap();
        assert!(link_matches(&path, &source));
        assert!(!managed_mods_dir(&profile.mods_dir).exists());
        let item = &scan_mods(&profile).unwrap()[0];
        assert!(item.enabled);
        assert_eq!(item.framework, Some(Framework::Eff));
        assert_eq!(item.swapvar_id, None);
        let changed = classify_mod(&profile, id, "Perlica").unwrap();
        assert!(link_matches(&path, &profile.library_dir.join(&changed)));
        assert_eq!(fs::read_to_string(path.join("mod.ini")).unwrap(), ini);
        disable_mod(&profile, &changed).unwrap();
        assert!(!link::exists(&path));
        assert!(!scan_mods(&profile).unwrap()[0].enabled);
        enable_mod(&profile, &changed).unwrap();
        let backup = delete_mod(&profile, &changed).unwrap();
        assert!(!link::exists(&path));
        assert!(profile.library_dir.join(backup).join("mod.ini").is_file());
        assert!(scan_characters(&profile.mods_dir).unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn eff_legacy_detection_and_conflict() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        profile.game = "EFMI".into();
        let source = profile.library_dir.join("Demo");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("mod.ini"), "[Mod]\nformat=3\n[ReplaceA]").unwrap();
        fs::create_dir_all(&profile.migoto_root).unwrap();
        fs::write(profile.migoto_root.join("Endfield.exe"), []).unwrap();
        fs::write(
            profile.migoto_root.join("d3dx.ini"),
            "[Loader]\nlaunch = Endfield.exe\n",
        )
        .unwrap();
        let dest = profile.migoto_root.join("plugin/mods/Demo");
        fs::create_dir_all(&dest).unwrap();
        assert!(matches!(
            enable_mod(&profile, "Demo"),
            Err(Error::TargetNotLink(_))
        ));
        assert!(dest.is_dir());
        fs::remove_dir(&dest).unwrap();
        let old = managed_link_path(&profile.mods_dir, "Demo");
        fs::create_dir_all(managed_mods_dir(&profile.mods_dir)).unwrap();
        link::create(&source, &old).unwrap();
        sync_active_mods(&profile).unwrap();
        assert!(link_matches(&dest, &source));
        assert!(!link::exists(&old));
        disable_mod(&profile, "Demo").unwrap();
    }

    #[test]
    fn endfield_import_and_reclassification_use_master_gates() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        profile.game = "终末地".into();
        let folder = tmp.path().join("TestMod");
        fs::create_dir(&folder).unwrap();
        let ini = "[TextureOverrideMod]\r\nhash = deadbeef\r\n";
        fs::write(folder.join("mod.ini"), ini).unwrap();

        let imported = import::import_dropped_mod(&profile, &folder, "Yvonne", "now").unwrap();
        let original_id = &imported[0].id;
        assert_eq!(
            scan_mods(&profile).unwrap()[0].framework,
            Some(Framework::Efmi)
        );
        let imported_dir = profile.library_dir.join(original_id);
        let gated = fs::read_to_string(imported_dir.join("mod.ini")).unwrap();
        assert!(gated.contains(r"$\Yvonne\Master\swapvar=="));

        let new_id = classify_mod(&profile, original_id, "Perlica").unwrap();
        let gated = fs::read_to_string(profile.library_dir.join(new_id).join("mod.ini")).unwrap();
        assert!(gated.contains(r"$\Perlica\Master\swapvar=="));
        assert!(!gated.contains(r"$\Yvonne\Master\swapvar=="));
        assert_eq!(fs::read_to_string(folder.join("mod.ini")).unwrap(), ini);
        assert!(scan_characters(&profile.mods_dir).unwrap().is_empty());
    }

    #[test]
    fn efmi_repairs_inactive_master_only_from_matching_section() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        profile.game = "EFMI".into();
        let dir = profile.library_dir.join("Kay/Pack");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mod.ini"), "[TextureOverrideA]\nhash = 12345678\nmatch_index_count = 10\n[TextureOverrideB]\nhash = e344bc5e\n[Other]\nmatch_index_count = 12\n").unwrap();
        create_character(&profile.mods_dir, "Kay", "e").unwrap();
        let path = profile.mods_dir.join("MasterKay.ini");
        let old = master_ini_content("Kay", 'e')
            .replace("; hash = ", "hash = E344BC5E")
            .replace('\n', "\r\n");
        fs::write(&path, &old).unwrap();
        sync_active_mods(&profile).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        fs::write(dir.join("extra.ini"), "[TextureOverrideKay]\nhash=e344bc5e\nif $test\n MATCH_INDEX_COUNT = 43242 ; draw\nendif\n").unwrap();
        sync_active_mods(&profile).unwrap();
        let fixed = old.replace("E344BC5E", "E344BC5E\r\nmatch_index_count = 43242");
        assert_eq!(fs::read_to_string(&path).unwrap(), fixed);
        sync_active_mods(&profile).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), fixed);
        let custom = fixed.replace("43242", "123");
        fs::write(&path, &custom).unwrap();
        sync_active_mods(&profile).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);
    }

    #[cfg(windows)]
    #[test]
    fn endfield_enabling_replaces_only_mods_for_the_same_character() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        profile.migoto_root = tmp.path().join("EFMI");
        profile.mods_dir = profile.migoto_root.join("Mods");
        for (id, character, swapvar_id) in [
            ("Yvonne/First", "Yvonne", 11),
            ("Yvonne/Second", "yvonne", 22),
            ("Perlica/Third", "Perlica", 42),
        ] {
            let dir = profile.library_dir.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("mod.ini"),
                "[ShaderOverrideA]\nhash = 123456789abcdef0\n[TextureOverrideMod]\nhash = deadbeef\nmatch_index_count = 456\n",
            )
            .unwrap();
            let meta = ModMeta {
                framework: None,
                character: character.into(),
                swapvar_id,
                source: ModSource::default(),
                archive: String::new(),
                imported_at: String::new(),
            };
            fs::write(dir.join(META_FILE), serde_json::to_vec(&meta).unwrap()).unwrap();
        }
        fs::create_dir_all(managed_mods_dir(&profile.mods_dir)).unwrap();
        let first_dir = profile.library_dir.join("Yvonne/First");
        link::create(
            &fs::canonicalize(&first_dir).unwrap(),
            &managed_link_path(&profile.mods_dir, "First"),
        )
        .unwrap();
        sync_active_mods(&profile).unwrap();
        let master = fs::read_to_string(profile.mods_dir.join("MasterYvonne.ini")).unwrap();
        assert!(master.contains("hash = deadbeef\nmatch_index_count = 456\n"));
        assert!(
            fs::read_to_string(first_dir.join("mod.ini"))
                .unwrap()
                .contains(r"$\Yvonne\Master\swapvar==11")
        );
        enable_mod(&profile, "Yvonne/Second").unwrap();
        let master_path = profile.mods_dir.join("MasterYvonne.ini");
        let master_ids = || parse_swapvar_ids(&fs::read_to_string(&master_path).unwrap()).unwrap();
        assert_eq!(master_ids(), [11, 22]);

        profile.exclusive_character_mods = true;
        assert_eq!(sync_active_mods(&profile).unwrap(), ["Yvonne/Second"]);
        assert_eq!(master_ids(), [11]);

        let legacy = legacy_link_path(&profile.mods_dir, "First");
        link::create(
            &fs::canonicalize(profile.library_dir.join("Yvonne/First")).unwrap(),
            &legacy,
        )
        .unwrap();
        enable_mod(&profile, "Perlica/Third").unwrap();
        enable_mod(&profile, "Yvonne/Second").unwrap();

        let enabled: Vec<_> = scan_mods(&profile)
            .unwrap()
            .into_iter()
            .filter(|item| item.enabled)
            .map(|item| item.name)
            .collect();
        assert_eq!(enabled, ["Third", "Second"]);
        assert!(!legacy.exists());
        assert_eq!(master_ids(), [22]);
        disable_mod(&profile, "Yvonne/Second").unwrap();
        assert!(!managed_link_path(&profile.mods_dir, "Second").exists());
        assert!(master_ids().is_empty());
        assert!(profile.mods_dir.join("MasterPerlica.ini").exists());
    }

    #[test]
    #[cfg(windows)]
    fn exclusivity_applies_to_other_games_and_can_be_turned_off() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        for id in [
            "EllenJoe/First",
            "EllenJoe/Second",
            "Other/Third",
            "Other/Fourth",
        ] {
            let dir = profile.library_dir.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("mod.ini"),
                "[TextureOverrideMod]\nhash = deadbeef\n",
            )
            .unwrap();
            enable_mod(&profile, id).unwrap();
        }
        let enabled = || {
            scan_mods(&test_profile(tmp.path()))
                .unwrap()
                .into_iter()
                .filter(|item| item.enabled)
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(enabled().len(), 4);

        profile.exclusive_character_mods = true;
        assert_eq!(sync_active_mods(&profile).unwrap(), ["EllenJoe/Second"]);
        assert_eq!(enabled(), ["EllenJoe/First", "Other/Fourth", "Other/Third"]);
        enable_mod(&profile, "EllenJoe/Second").unwrap();
        assert_eq!(
            enabled(),
            ["EllenJoe/Second", "Other/Fourth", "Other/Third"]
        );

        profile.exclusive_character_mods = false;
        enable_mod(&profile, "EllenJoe/First").unwrap();
        assert_eq!(enabled().len(), 4);
    }

    #[test]
    fn import_zip_moves_classifies_and_gates() {
        use std::io::Write;
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let downloads = tmp.path().join("Downloads");
        fs::create_dir_all(&downloads).unwrap();
        let zip_path = downloads.join("pack.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zw.add_directory("EllenJoeOriginalMod/", opts).unwrap();
            zw.start_file("EllenJoeOriginalMod/mod.ini", opts).unwrap();
            zw.write_all(b"[TextureOverrideEllen]\nhash = deadbeef\nhandling = skip\n")
                .unwrap();
            zw.add_directory("IconSticker/", opts).unwrap();
            zw.start_file("IconSticker/mod.ini", opts).unwrap();
            zw.write_all(b"[TextureOverrideIcon]\nhash = cafe\n")
                .unwrap();
            zw.finish().unwrap();
        }
        let source = ModSource {
            host_url: "https://filecache46.gamebanana.com/mods/pack.zip".into(),
            referrer_url: "https://gamebanana.com/".into(),
            zone_id: "3".into(),
        };
        let wiki = vec!["EllenJoe".to_string()];
        let imported =
            import_archive(&profile, &zip_path, &source, &wiki, "2026-12-15 12:00:00").unwrap();
        assert_eq!(imported.len(), 2);

        let ellen = imported
            .iter()
            .find(|m| m.name == "EllenJoeOriginalMod")
            .unwrap();
        assert_eq!(ellen.character, "EllenJoe");
        let other = imported.iter().find(|m| m.name == "IconSticker").unwrap();
        assert_eq!(other.character, OTHER_CHARACTER);

        // 原 zip 被移走
        assert!(!zip_path.exists());
        assert!(profile.library_dir.join("_archives/pack.zip").exists());

        // 元数据与 ini 门控
        let mod_dir = profile.library_dir.join("EllenJoe/EllenJoeOriginalMod");
        let meta = read_meta(&mod_dir).unwrap();
        assert_eq!(meta.character, "EllenJoe");
        assert_eq!(meta.swapvar_id, ellen.swapvar_id);
        assert_eq!(meta.source.host_url, source.host_url);
        assert_eq!(meta.archive, "pack.zip");
        let ini = fs::read_to_string(mod_dir.join("mod.ini")).unwrap();
        assert!(!ini.contains("match_priority"));
        assert!(ini.contains(&format!(
            "if $\\EllenJoe\\Master\\swapvar=={}",
            ellen.swapvar_id
        )));
        assert!(ini.contains("endif"));

        // 库扫描
        let mods = scan_mods(&profile).unwrap();
        assert_eq!(mods.len(), 2);
        assert!(mods.iter().any(|m| m.id == "EllenJoe/EllenJoeOriginalMod"
            && m.character == "EllenJoe"
            && m.host_url.as_deref() == Some(source.host_url.as_str())));
    }

    #[test]
    fn enable_disable_updates_master_swapvar() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "EllenJoe", "k").unwrap();
        let mod_dir = profile.library_dir.join("EllenJoe/ModX");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = 1\n").unwrap();
        let meta = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 123456,
            source: ModSource::default(),
            archive: "x.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();

        enable_mod(&profile, "EllenJoe/ModX").unwrap();
        let master = fs::read_to_string(profile.mods_dir.join("MasterEllenJoe.ini")).unwrap();
        assert!(master.contains("$swapvar = 123456\n"));
        assert!(!master.contains("0,123456"));
        assert!(link::exists(&managed_link_path(&profile.mods_dir, "ModX")));

        disable_mod(&profile, "EllenJoe/ModX").unwrap();
        let master = fs::read_to_string(profile.mods_dir.join("MasterEllenJoe.ini")).unwrap();
        assert!(master.contains("type = cycle\n$swapvar =\n"));
        assert!(!master.contains("123456"));
        assert!(!link::exists(&managed_link_path(&profile.mods_dir, "ModX")));
    }

    #[test]
    fn enable_with_meta_auto_creates_master() {
        let tmp = tempdir().unwrap();
        let mut profile = test_profile(tmp.path());
        profile.forward_key = "e".into();
        let mod_dir = profile.library_dir.join("EllenJoe/ModX");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = 1\n").unwrap();
        let meta = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 9,
            source: ModSource::default(),
            archive: "x.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        enable_mod(&profile, "EllenJoe/ModX").unwrap();
        let master = fs::read_to_string(profile.mods_dir.join("MasterEllenJoe.ini")).unwrap();
        assert!(master.contains("namespace = EllenJoe\\Master\n"));
        assert!(master.contains("key = e\nback =\n"));
        assert!(master.contains("$swapvar = 9\n"));
        assert!(master.contains("hash = 1\n"));
        assert!(link::exists(&managed_link_path(&profile.mods_dir, "ModX")));
        let chars = scan_characters(&profile.mods_dir).unwrap();
        assert_eq!(chars.len(), 1);
        assert_eq!(chars[0].name, "EllenJoe");
        assert_eq!(chars[0].key.as_deref(), Some("e"));

        disable_mod(&profile, "EllenJoe/ModX").unwrap();
        assert!(!link::exists(&managed_link_path(&profile.mods_dir, "ModX")));
    }

    #[test]
    fn enable_first_mod_fills_master_position_hash() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "EllenJoe", "k").unwrap();
        let mod_dir = profile.library_dir.join("EllenJoe/ModA");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(
            mod_dir.join("mod.ini"),
            "; hash = ffffffff\n[TextureOverrideEllen]\nhash = deadbeef\n",
        )
        .unwrap();
        let meta = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 111,
            source: ModSource::default(),
            archive: "a.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        assert_eq!(extract_first_hash(&mod_dir).as_deref(), Some("deadbeef"));

        enable_mod(&profile, "EllenJoe/ModA").unwrap();
        let master_path = profile.mods_dir.join("MasterEllenJoe.ini");
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("[TextureOverrideEllenJoePosition]\nhash = deadbeef\n"));
        assert!(master.contains("; swapvar-guard-end\n$active = 1\n"));
        assert!(!master.contains("; hash ="));

        // 第二个 mod 不会覆盖已有 hash
        let mod_b = profile.library_dir.join("EllenJoe/ModB");
        fs::create_dir_all(&mod_b).unwrap();
        fs::write(
            mod_b.join("mod.ini"),
            "[TextureOverrideB]\nhash = cafe1234\n",
        )
        .unwrap();
        let meta_b = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 222,
            source: ModSource::default(),
            archive: "b.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_b.join(META_FILE),
            serde_json::to_string(&meta_b).unwrap(),
        )
        .unwrap();
        enable_mod(&profile, "EllenJoe/ModB").unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("hash = deadbeef"));
        assert!(!master.contains("cafe1234"));
    }

    #[test]
    fn master_defaults_without_original_skin() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "EllenJoe", "k").unwrap();
        let master_path = profile.mods_dir.join("MasterEllenJoe.ini");
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("type = cycle\n$swapvar =\n"));
        assert!(!master.contains("if $swapvar == 0"));
        assert!(!master.contains("; swapvar-guard-start"));

        let mod_dir = profile.library_dir.join("EllenJoe/ModA");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = deadbeef\n").unwrap();
        let meta = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 444,
            source: ModSource::default(),
            archive: "a.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        enable_mod(&profile, "EllenJoe/ModA").unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("type = cycle\n$swapvar = 444\n"));

        disable_mod(&profile, "EllenJoe/ModA").unwrap();
        let master = fs::read_to_string(&master_path).unwrap();
        assert!(master.contains("type = cycle\n$swapvar =\n"));
        assert!(!master.contains("if $swapvar == 0\n"));

        // 历史 Master 里的 0 在启动同步时被清理
        let legacy = master.replace("type = cycle\n$swapvar =\n", "type = cycle\n$swapvar = 0\n");
        fs::write(&master_path, legacy).unwrap();
        sync_master_guards(&profile.mods_dir).unwrap();
        let synced = fs::read_to_string(&master_path).unwrap();
        assert!(synced.contains("type = cycle\n$swapvar =\n"));
        assert!(!synced.contains("type = cycle\n$swapvar = 0"));
        assert!(!synced.contains("; swapvar-guard-start"));
    }

    #[test]
    fn mod_cover_import_replace_and_backup() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_dir = profile.library_dir.join("Other/ModCover");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = deadbeef\n").unwrap();

        let png = tmp.path().join("shot.png");
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-data".to_vec();
        fs::write(&png, &png_bytes).unwrap();
        let imported = import_mod_cover(&profile, "Other/ModCover", &png).unwrap();
        assert_eq!(imported.mime, "image/png");
        assert_eq!(imported.bytes, png_bytes);
        assert!(mod_dir.join("modsmanager.cover.png").is_file());
        assert!(scan_mods(&profile).unwrap()[0].has_cover);
        let read = read_mod_cover(&profile, "Other/ModCover").unwrap().unwrap();
        assert_eq!(read.bytes, png_bytes);

        let jpg = tmp.path().join("shot.jpg");
        let jpg_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        fs::write(&jpg, &jpg_bytes).unwrap();
        import_mod_cover(&profile, "Other/ModCover", &jpg).unwrap();
        assert!(mod_dir.join("modsmanager.cover.jpg").is_file());
        assert!(!mod_dir.join("modsmanager.cover.png").exists());
        let read = read_mod_cover(&profile, "Other/ModCover").unwrap().unwrap();
        assert_eq!(read.mime, "image/jpeg");
        assert_eq!(read.bytes, jpg_bytes);
        let trash_dir = profile.library_dir.join("_trash/covers");
        let backups: Vec<_> = fs::read_dir(&trash_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), png_bytes);

        let bad = tmp.path().join("bad.txt");
        fs::write(&bad, b"not an image").unwrap();
        assert!(matches!(
            import_mod_cover(&profile, "Other/ModCover", &bad),
            Err(Error::Cover(_))
        ));
    }

    #[test]
    fn cover_read_returns_cached_thumbnail() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_dir = profile.library_dir.join("Other/ModThumb");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = deadbeef\n").unwrap();

        let img = image::RgbImage::from_fn(1200, 800, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        let png_bytes = cursor.into_inner();
        save_mod_cover(&profile, "Other/ModThumb", &png_bytes).unwrap();

        let read = read_mod_cover(&profile, "Other/ModThumb").unwrap().unwrap();
        assert_eq!(read.mime, "image/jpeg");
        assert!(read.bytes.len() < png_bytes.len());
        let decoded = image::load_from_memory(&read.bytes).unwrap();
        assert!(decoded.width() <= THUMB_MAX_EDGE && decoded.height() <= THUMB_MAX_EDGE);
        let thumb_file = mod_dir.join(THUMB_FILE);
        assert!(thumb_file.is_file());
        assert_eq!(fs::read(&thumb_file).unwrap(), read.bytes);

        let read_again = read_mod_cover(&profile, "Other/ModThumb").unwrap().unwrap();
        assert_eq!(read_again.mime, "image/jpeg");
        assert_eq!(read_again.bytes, read.bytes);
    }

    #[test]
    fn delete_mod_disables_and_moves_to_trash() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "EllenJoe", "k").unwrap();
        let mod_dir = profile.library_dir.join("EllenJoe/ModDel");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = deadbeef\n").unwrap();
        let meta = ModMeta {
            framework: None,
            character: "EllenJoe".into(),
            swapvar_id: 333,
            source: ModSource::default(),
            archive: "d.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        enable_mod(&profile, "EllenJoe/ModDel").unwrap();
        assert!(link::exists(&managed_link_path(
            &profile.mods_dir,
            "ModDel"
        )));

        let backup = delete_mod(&profile, "EllenJoe/ModDel").unwrap();
        assert!(backup.starts_with("_trash/"));
        assert!(profile.library_dir.join(&backup).is_dir());
        assert!(!mod_dir.exists());
        assert!(!profile.library_dir.join("EllenJoe").exists());
        assert!(!link::exists(&managed_link_path(
            &profile.mods_dir,
            "ModDel"
        )));
        let master = fs::read_to_string(profile.mods_dir.join("MasterEllenJoe.ini")).unwrap();
        assert!(!master.contains("333"));
        assert!(scan_mods(&profile).unwrap().is_empty());
    }

    #[test]
    fn reclassify_moves_and_rewrites_gate() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_dir = profile
            .library_dir
            .join("Other/DracaeneOriginalProportionsNude");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(
            mod_dir.join("mod.ini"),
            "[A]\nhash = 1\nif $\\Other\\Master\\swapvar==42\n\thash = 2\nendif\n",
        )
        .unwrap();
        let meta = ModMeta {
            framework: None,
            character: "Other".into(),
            swapvar_id: 42,
            source: ModSource::default(),
            archive: "x.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();

        let changed = reclassify_library(&profile, &["Dracaene".to_string()]).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].old_id, "Other/DracaeneOriginalProportionsNude");
        assert_eq!(
            changed[0].new_id,
            "Dracaene/DracaeneOriginalProportionsNude"
        );
        let dest = profile
            .library_dir
            .join("Dracaene/DracaeneOriginalProportionsNude");
        assert!(dest.is_dir());
        assert!(!profile.library_dir.join("Other").exists());
        assert_eq!(read_meta(&dest).unwrap().character, "Dracaene");
        let ini = fs::read_to_string(dest.join("mod.ini")).unwrap();
        assert!(ini.contains("$\\Dracaene\\Master\\swapvar==42"));
        assert!(!ini.contains("$\\Other\\Master\\swapvar==42"));
    }

    #[test]
    fn reclassify_splits_multi_character_package() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let outer = profile
            .library_dir
            .join("Lindverne/Sunbringer-HazekerRedux(Demo)");
        let eld = outer.join("EldredaHR");
        let lind = outer.join("LindverneHR");
        fs::create_dir_all(&eld).unwrap();
        fs::create_dir_all(&lind).unwrap();
        fs::write(
            eld.join("EldredaBHDemo.ini"),
            "[A]\nhash = deadbeef\nif $\\Lindverne\\Master\\swapvar==77\n\thash = 1\nendif\n",
        )
        .unwrap();
        fs::write(
            lind.join("LindverneBHDemo.ini"),
            "[A]\nhash = cafe0001\nif $\\Lindverne\\Master\\swapvar==77\n\thash = 2\nendif\n",
        )
        .unwrap();
        let meta = ModMeta {
            framework: None,
            character: "Lindverne".into(),
            swapvar_id: 77,
            source: ModSource::default(),
            archive: "pack.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(outer.join(META_FILE), serde_json::to_string(&meta).unwrap()).unwrap();

        let names = vec!["Eldreda".to_string(), "Lindverne".to_string()];
        let changed = reclassify_library(&profile, &names).unwrap();
        assert_eq!(changed.len(), 2);
        let eld_dest = profile
            .library_dir
            .join("Eldreda/Sunbringer-HazekerRedux(Demo)-EldredaHR");
        let lind_dest = profile
            .library_dir
            .join("Lindverne/Sunbringer-HazekerRedux(Demo)-LindverneHR");
        assert!(eld_dest.is_dir());
        assert!(lind_dest.is_dir());
        assert!(!outer.exists());
        let eld_meta = read_meta(&eld_dest).unwrap();
        let lind_meta = read_meta(&lind_dest).unwrap();
        assert_eq!(eld_meta.character, "Eldreda");
        assert_eq!(lind_meta.character, "Lindverne");
        assert_ne!(eld_meta.swapvar_id, 77);
        assert!(eld_meta.swapvar_id != lind_meta.swapvar_id);
        let eld_ini = fs::read_to_string(eld_dest.join("EldredaBHDemo.ini")).unwrap();
        assert!(eld_ini.contains(&format!(
            "$\\Eldreda\\Master\\swapvar=={}",
            eld_meta.swapvar_id
        )));
        let lind_ini = fs::read_to_string(lind_dest.join("LindverneBHDemo.ini")).unwrap();
        assert!(lind_ini.contains(&format!(
            "$\\Lindverne\\Master\\swapvar=={}",
            lind_meta.swapvar_id
        )));
    }

    #[test]
    fn classify_moves_mod_updates_gate_and_master_lists() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        create_character(&profile.mods_dir, "Other", "o").unwrap();
        create_character(&profile.mods_dir, "Belle", "b").unwrap();
        let mod_dir = profile.library_dir.join("Other/BelleSkin3Mod");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(
            mod_dir.join("mod.ini"),
            "[A]\nhash = 1\nif $\\Other\\Master\\swapvar==42\n\thash = 2\nendif\n",
        )
        .unwrap();
        let meta = ModMeta {
            framework: None,
            character: "Other".into(),
            swapvar_id: 42,
            source: ModSource::default(),
            archive: "belle.7z".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        enable_mod(&profile, "Other/BelleSkin3Mod").unwrap();

        let new_id = classify_mod(&profile, "Other/BelleSkin3Mod", "Belle").unwrap();
        assert_eq!(new_id, "Belle/BelleSkin3Mod");
        let dest = profile.library_dir.join("Belle/BelleSkin3Mod");
        assert!(dest.is_dir());
        assert!(!profile.library_dir.join("Other").exists());
        assert_eq!(read_meta(&dest).unwrap().character, "Belle");
        let ini = fs::read_to_string(dest.join("mod.ini")).unwrap();
        assert!(ini.contains("$\\Belle\\Master\\swapvar==42"));
        assert!(!ini.contains("$\\Other\\Master\\swapvar==42"));
        let old_master = fs::read_to_string(profile.mods_dir.join("MasterOther.ini")).unwrap();
        let new_master = fs::read_to_string(profile.mods_dir.join("MasterBelle.ini")).unwrap();
        assert!(!old_master.contains("42"));
        assert!(new_master.contains("42"));
        let mods = scan_mods(&profile).unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "Belle/BelleSkin3Mod");
        assert_eq!(mods[0].character, "Belle");
        assert!(mods[0].enabled);
    }

    #[test]
    fn classify_works_for_pending_character_without_master() {
        let tmp = tempdir().unwrap();
        let profile = test_profile(tmp.path());
        let mod_dir = profile.library_dir.join("Other/哲X蕾米完整版");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("mod.ini"), "[A]\nhash = abc\n").unwrap();
        let meta = ModMeta {
            framework: None,
            character: "Other".into(),
            swapvar_id: 99,
            source: ModSource::default(),
            archive: "zhe.zip".into(),
            imported_at: "now".into(),
        };
        fs::write(
            mod_dir.join(META_FILE),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();

        let new_id = classify_mod(&profile, "Other/哲X蕾米完整版", "zhe").unwrap();
        assert_eq!(new_id, "zhe/哲X蕾米完整版");
        let dest = profile.library_dir.join("zhe/哲X蕾米完整版");
        assert_eq!(read_meta(&dest).unwrap().character, "zhe");
        assert!(dest.join("mod.ini").is_file());
    }

    #[test]
    fn apply_global_forward_key_updates_master_files() {
        let tmp = tempdir().unwrap();
        let mods = tmp.path().join("Mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(
            mods.join("MasterEllenJoe.ini"),
            "; old\r\nnamespace = EllenJoe\\Master\r\n\r\n[KeySwap]\r\ncondition = $active == 1\r\nkey = e\r\nback = p\r\ntype = cycle\r\n$swapvar =\r\n",
        )
        .unwrap();
        fs::write(mods.join("other.ini"), "[KeySwap]\nkey = z\nback = x\n").unwrap();

        let changed = apply_global_forward_key(&mods, "Q").unwrap();
        assert_eq!(changed, 1);
        let master = fs::read_to_string(mods.join("MasterEllenJoe.ini")).unwrap();
        assert!(master.contains("key = q\r\nback =\r\ntype = cycle\r\n"));
        assert!(!master.contains("back = p"));
        let other = fs::read_to_string(mods.join("other.ini")).unwrap();
        assert_eq!(other, "[KeySwap]\nkey = z\nback = x\n");

        // 已是同一按键时不再改写文件
        assert_eq!(apply_global_forward_key(&mods, "q").unwrap(), 0);
    }

    #[test]
    fn recognizes_7z_001_archive_name() {
        assert!(is_archive_file(Path::new("Robin_Summeretto.7z.001")));
        assert!(is_archive_file(Path::new("pack.ZIP")));
        assert!(is_archive_file(Path::new("pack.7z")));
        assert!(is_archive_file(Path::new("pack.rar")));
        assert!(!is_archive_file(Path::new("notes.txt")));
        assert!(!is_archive_file(Path::new("pack.7z.002")));
    }

    #[test]
    fn profile_defaults_forward_key_when_missing() {
        let profile: Profile = serde_json::from_str(
            r#"{"game":"ZZZ","migoto_root":"a","mods_dir":"b","library_dir":"c"}"#,
        )
        .unwrap();
        assert_eq!(profile.forward_key, "k");
        assert!(!profile.exclusive_character_mods);
    }

    #[test]
    fn save_profile_rejects_empty_paths() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("config.json");
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: PathBuf::new(),
            mods_dir: PathBuf::new(),
            library_dir: tmp.path().join("library"),
            forward_key: "k".into(),
            exclusive_character_mods: false,
        };
        assert!(matches!(
            save_profile(&path, &profile),
            Err(Error::InvalidProfile(_))
        ));
        assert!(!path.exists());
    }

    #[test]
    fn swapvar_parser_ignores_guard_helper_variable() {
        assert_eq!(parse_swapvar_ids("$swapvar_ok = 0\n"), None);
        assert_eq!(
            parse_swapvar_ids("$swapvar = 12,34\n$swapvar_ok = 0\n"),
            Some(vec![12, 34])
        );
    }

    #[test]
    fn rewrite_gate_preserves_non_utf8_bytes() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("mod");
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("mod.ini");
        let bytes =
            b"; GBK \xD6\xD0\xCE\xC4\r\nif $\\Aria\\Master\\swapvar==5\r\nendif\r\n".to_vec();
        fs::write(&ini, &bytes).unwrap();
        rewrite_swapvar_gate_in_dir(&dir, "Aria", 5, "RemielleDan", 9).unwrap();
        let updated = fs::read(&ini).unwrap();
        assert!(updated.windows(3).any(|w| w == [0xD6, 0xD0, 0xCE]));
        assert!(
            updated
                .windows(b"$\\RemielleDan\\Master\\swapvar==9".len())
                .any(|w| w == b"$\\RemielleDan\\Master\\swapvar==9")
        );
    }

    #[test]
    fn resolve_game_launch_prefers_xxmi_launcher() {
        let tmp = tempdir().unwrap();
        let xxmi_root = tmp.path().join("XXMI");
        let migoto_root = xxmi_root.join("ZZMI");
        let launcher = xxmi_root
            .join("Resources")
            .join("Bin")
            .join("XXMI Launcher.exe");
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        fs::write(&launcher, []).unwrap();
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: migoto_root.clone(),
            mods_dir: migoto_root.join("Mods"),
            library_dir: tmp.path().join("library"),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        };

        let spec = resolve_game_launch(&profile).unwrap();
        assert_eq!(spec.program, launcher);
        assert_eq!(spec.args, vec!["--nogui", "--xxmi", "ZZMI"]);
        assert_eq!(spec.work_dir.as_deref(), Some(xxmi_root.as_path()));
    }

    #[test]
    fn resolve_game_launch_falls_back_to_d3dx_launch_path() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("3dm");
        fs::create_dir_all(&root).unwrap();
        let game_exe = tmp.path().join("Game.exe");
        fs::write(&game_exe, []).unwrap();
        fs::write(
            root.join("d3dx.ini"),
            format!(
                "[Loader]\n; launch = ignored\nlaunch = {}\n",
                game_exe.display()
            ),
        )
        .unwrap();
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: root.clone(),
            mods_dir: root.join("Mods"),
            library_dir: tmp.path().join("library"),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        };

        let spec = resolve_game_launch(&profile).unwrap();
        assert_eq!(spec.program, game_exe);
        assert!(spec.args.is_empty());
    }

    #[test]
    fn resolve_game_launch_resolves_relative_d3dx_launch_path() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("3dm");
        fs::create_dir_all(&root).unwrap();
        let game_exe = tmp.path().join("Game.exe");
        fs::write(&game_exe, []).unwrap();
        fs::write(root.join("d3dx.ini"), "[Loader]\nlaunch = ..\\Game.exe\n").unwrap();
        let profile = Profile {
            game: "ZZZ".into(),
            migoto_root: root.clone(),
            mods_dir: root.join("Mods"),
            library_dir: tmp.path().join("library"),
            forward_key: default_forward_key(),
            exclusive_character_mods: false,
        };
        let spec = resolve_game_launch(&profile).unwrap();
        assert_eq!(
            fs::canonicalize(&spec.program).unwrap(),
            fs::canonicalize(&game_exe).unwrap()
        );
    }
}
