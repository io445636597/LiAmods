//! 压缩包导入库函数（解压、按角色入库、ini 门控改写与元数据写入）。
//! 当前不挂接自动监测；由调用方显式传入 archive 路径调用 `import_archive`。

use crate::{Error, META_FILE, ModMeta, ModSource, Profile, Result, atomic_write};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const OTHER_CHARACTER: &str = "Other";
pub const ARCHIVES_DIR: &str = "_archives";
pub const STAGING_DIR: &str = ".staging";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default, PartialEq, Eq)]
pub struct ZoneIdentifier {
    pub zone_id: String,
    pub host_url: String,
    pub referrer_url: String,
}

impl ZoneIdentifier {
    pub fn is_gamebanana(&self) -> bool {
        self.host_url
            .to_ascii_lowercase()
            .contains("gamebanana.com")
            || self
                .referrer_url
                .to_ascii_lowercase()
                .contains("gamebanana.com")
    }
}

pub fn parse_zone_identifier(text: &str) -> ZoneIdentifier {
    let mut zi = ZoneIdentifier::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_end_matches('\0').trim().to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "zoneid" => zi.zone_id = v,
            "hosturl" => zi.host_url = v,
            "referrerurl" => zi.referrer_url = v,
            _ => {}
        }
    }
    zi
}

/// 读取 NTFS 备用数据流 `<file>:Zone.Identifier`。
#[cfg(windows)]
pub fn read_zone_identifier(path: &Path) -> Option<ZoneIdentifier> {
    use std::ffi::OsString;
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(":Zone.Identifier");
    let text = fs::read_to_string(Path::new(&os)).ok()?;
    Some(parse_zone_identifier(&text))
}

#[cfg(not(windows))]
pub fn read_zone_identifier(_path: &Path) -> Option<ZoneIdentifier> {
    None
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportedMod {
    pub id: String,
    pub name: String,
    pub character: String,
    pub swapvar_id: u32,
}

fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 按非字母数字、camelCase 边界拆成小写词元；中文字符原样保留在词元里。
fn split_words(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut words = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if c.is_uppercase() && !current.is_empty() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                words.push(std::mem::take(&mut current));
            }
        }
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn collect_name_sources(dir: &Path, out: &mut Vec<Vec<String>>) {
    if let Some(name) = dir.file_name() {
        out.push(split_words(&name.to_string_lossy()));
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_name_sources(&path, out);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
            && let Some(stem) = path.file_stem()
        {
            out.push(split_words(&stem.to_string_lossy()));
        }
    }
}

/// `key` 必须完整对齐到词元边界（允许跨相邻词元），避免 `Aria` 命中 `Variant`。
fn contains_key_aligned(tokens: &[String], key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    let joined: String = tokens.concat();
    if joined.len() < key.len() {
        return false;
    }
    let mut boundary = vec![false; joined.len() + 1];
    let mut pos = 0;
    boundary[0] = true;
    for token in tokens {
        pos += token.len();
        boundary[pos] = true;
    }
    joined
        .match_indices(key)
        .any(|(start, _)| boundary[start] && boundary[start + key.len()])
}

/// 只认 wiki 英文名（已去空格连写）：在 mod 文件夹名与 ini 文件名中按词边界找匹配。
/// 多词角色名（如 Remielle Dan → RemielleDan）允许命中其中一个较长词元。
pub fn match_character(mod_dir: &Path, wiki_names: &[String]) -> String {
    let mut sources = Vec::new();
    collect_name_sources(mod_dir, &mut sources);

    let mut best_full: Option<(usize, &str)> = None;
    let mut partial: Vec<(usize, &str)> = Vec::new();
    for wiki in wiki_names {
        let key = alnum_lower(wiki);
        if key.is_empty() {
            continue;
        }
        if sources
            .iter()
            .any(|tokens| contains_key_aligned(tokens, &key))
        {
            if best_full.map(|(len, _)| key.len() > len).unwrap_or(true) {
                best_full = Some((key.len(), wiki.as_str()));
            }
            continue;
        }
        let parts = split_words(wiki);
        if parts.len() < 2 {
            continue;
        }
        let score: usize = parts
            .iter()
            .filter(|part| {
                part.len() >= 4
                    && sources
                        .iter()
                        .any(|tokens| tokens.iter().any(|token| token == *part))
            })
            .map(|part| part.len())
            .sum();
        if score > 0 {
            partial.push((score, wiki.as_str()));
        }
    }
    if let Some((_, name)) = best_full {
        return name.to_string();
    }
    let mut best_partial: Option<(usize, &str)> = None;
    let mut tied = false;
    for (score, name) in partial {
        match best_partial {
            Some((best_score, _)) if score < best_score => {}
            Some((best_score, _)) if score == best_score => tied = true,
            _ => {
                best_partial = Some((score, name));
                tied = false;
            }
        }
    }
    match best_partial {
        Some((_, name)) if !tied => name.to_string(),
        _ => OTHER_CHARACTER.to_string(),
    }
}

fn collect_hash_values(content: &str, out: &mut Vec<String>) {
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
            out.push(value.to_ascii_lowercase());
        }
    }
}

fn collect_hashes_in_dir(dir: &Path, out: &mut std::collections::HashSet<String>) {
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
            collect_hashes_in_dir(&path, out);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
            && !path
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("disabled")
        {
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let content = String::from_utf8_lossy(&bytes);
            let mut values = Vec::new();
            collect_hash_values(&content, &mut values);
            out.extend(values);
        }
    }
}

/// 先按名字匹配；匹配不到时按 ini 中的 `hash =` 与库内已归类 mod 的 hash 比对，
/// 命中同一个角色最多的分类（用于文件夹/ini 名只写 Sunbringer 的挽昼 mod）。
pub fn match_character_with_library(
    mod_dir: &Path,
    wiki_names: &[String],
    library_dir: &Path,
) -> String {
    let direct = match_character(mod_dir, wiki_names);
    if direct != OTHER_CHARACTER {
        return direct;
    }
    let mut target_hashes = std::collections::HashSet::new();
    collect_hashes_in_dir(mod_dir, &mut target_hashes);
    if target_hashes.is_empty() {
        return OTHER_CHARACTER.to_string();
    }
    let canon_mod = fs::canonicalize(mod_dir).unwrap_or_else(|_| mod_dir.to_path_buf());
    let mut scores: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let Ok(groups) = fs::read_dir(library_dir) else {
        return OTHER_CHARACTER.to_string();
    };
    for group in groups.flatten() {
        let group_path = group.path();
        if !group_path.is_dir() {
            continue;
        }
        let group_name = group.file_name().to_string_lossy().to_string();
        if group_name.starts_with('_') || group_name.starts_with('.') {
            continue;
        }
        // 旧/手动顶层 mod 没有角色分类，跳过
        let Ok(children) = fs::read_dir(&group_path) else {
            continue;
        };
        for child in children.flatten() {
            let child_path = child.path();
            if !child_path.is_dir() {
                continue;
            }
            let canon_child =
                fs::canonicalize(&child_path).unwrap_or_else(|_| child_path.to_path_buf());
            if canon_child == canon_mod {
                continue;
            }
            let Some(meta) = crate::read_meta(&child_path) else {
                continue;
            };
            if meta.character == OTHER_CHARACTER {
                continue;
            }
            let mut ref_hashes = std::collections::HashSet::new();
            collect_hashes_in_dir(&child_path, &mut ref_hashes);
            let hits = target_hashes.intersection(&ref_hashes).count();
            if hits > 0 {
                *scores.entry(meta.character).or_insert(0) += hits;
            }
        }
    }
    let mut best: Option<(usize, String)> = None;
    let mut tied = false;
    for (character, score) in scores {
        match &best {
            Some((best_score, _)) if score < *best_score => continue,
            Some((best_score, _)) if score == *best_score => tied = true,
            _ => {
                best = Some((score, character));
                tied = false;
            }
        }
    }
    match best {
        Some((_, character)) if !tied => character,
        _ => OTHER_CHARACTER.to_string(),
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

/// 用 mod 文件夹内容的 SHA-256 派生唯一编号（31 位正整数，避开 0）。
pub fn compute_swapvar_id(dir: &Path) -> Result<u32> {
    let mut files = Vec::new();
    collect_files(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (rel, path) in files {
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        hasher.update(fs::read(&path)?);
        hasher.update([0u8]);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let raw = u32::from_str_radix(&hex[..8], 16)
        .map_err(|e| Error::Archive(format!("SHA 解析失败：{e}")))?;
    let id = raw & 0x7FFF_FFFF;
    Ok(if id == 0 { 1 } else { id })
}

/// 给 ini 中每个 `hash =` 段加 swapvar 门控：
/// 在 hash 行后插入 `if $\<Character>\Master\swapvar==N`，
/// 段内其余行缩进，并在最后一个有意义的行后补 `endif`。
pub fn apply_swapvar_gate(content: &str, character: &str, id: u32) -> String {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_nl = content.ends_with('\n');
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if trailing_nl {
        lines.pop();
    }

    let gate_if = format!("if $\\{character}\\Master\\swapvar=={id}");

    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].clone();
        let trimmed_lower = line.trim_start().to_ascii_lowercase();
        let is_hash = trimmed_lower.starts_with("hash =") || trimmed_lower.starts_with("hash=");
        out.push(line);
        if !is_hash {
            i += 1;
            continue;
        }

        out.push(gate_if.clone());

        // 收集直到下一个 [Section] 或文件末尾
        let mut block: Vec<String> = Vec::new();
        let mut j = i + 1;
        while j < lines.len() && !lines[j].trim_start().starts_with('[') {
            let l = &lines[j];
            if l.trim().is_empty() {
                block.push(String::new());
            } else {
                block.push(format!("\t{l}"));
            }
            j += 1;
        }

        let last_meaningful = block.iter().rposition(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with(';') && !t.starts_with('#')
        });
        match last_meaningful {
            Some(last) => {
                for (idx, l) in block.into_iter().enumerate() {
                    if idx == last {
                        out.push(l);
                        out.push("endif".to_string());
                        out.push(String::new());
                    } else if idx > last && l.trim_start().starts_with(';') {
                        out.push(l.trim_start().to_string());
                    } else {
                        out.push(l);
                    }
                }
            }
            None => {
                out.push("endif".to_string());
                out.push(String::new());
                out.extend(block);
            }
        }
        i = j;
    }

    let mut result = out.join(newline);
    if trailing_nl {
        result.push_str(newline);
    }
    result
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| Error::Archive(format!("无法打开压缩包：{e}")))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| Error::Archive(format!("读取压缩包条目失败：{e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(Error::Archive(
                "压缩包包含不安全的路径（绝对路径或 ..）".into(),
            ));
        };
        if rel
            .components()
            .next()
            .map(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("__MACOSX")
            })
            .unwrap_or(false)
        {
            continue;
        }
        let out_path = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = fs::File::create(&out_path)?;
            io::copy(&mut entry, &mut out_file)?;
        }
    }
    Ok(())
}

fn extract_7z(archive: &Path, dest: &Path) -> Result<()> {
    let limits = sevenz_rust2::ExtractLimits::new()
        .max_total_size(4 * 1024 * 1024 * 1024)
        .max_entries(50_000)
        .max_memory_kb(512 * 1024);
    sevenz_rust2::decompress_file_with_limits(archive, dest, limits)
        .map_err(|e| Error::Archive(format!("解压 7z 失败：{e}")))
}

fn extract_rar(archive: &Path, dest: &Path) -> Result<()> {
    let mut reader = rar_rs::ArchiveReader::open(archive)
        .map_err(|e| Error::Archive(format!("无法打开 RAR：{e}")))?;
    let options = rar_rs::ExtractOptions {
        max_unpacked_bytes: Some(4 * 1024 * 1024 * 1024),
        max_total_unpacked_bytes: Some(4 * 1024 * 1024 * 1024),
        max_metadata_bytes: Some(256 * 1024 * 1024),
        ..Default::default()
    };
    reader
        .extract_all_with_options(dest, options)
        .map_err(|e| Error::Archive(format!("解压 RAR 失败：{e}")))?;
    Ok(())
}

/// 判断是否为支持的压缩包。除普通扩展名外，也识别 Telegram 等来源常见的
/// 单文件 7z 分卷命名 `xxx.7z.001`（内容实际是完整 7z 流）。
pub fn is_archive_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".7z.001") {
        return true;
    }
    path.extension()
        .map(|e| {
            let ext = e.to_string_lossy().to_ascii_lowercase();
            ext == "zip" || ext == "7z" || ext == "rar"
        })
        .unwrap_or(false)
}

fn extract_archive(archive: &Path, dest: &Path) -> Result<()> {
    let name_lower = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name_lower.ends_with(".7z.001") {
        return extract_7z(archive, dest);
    }
    let ext = archive
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "7z" => extract_7z(archive, dest),
        "rar" => extract_rar(archive, dest),
        _ => extract_zip(archive, dest),
    }
}

fn contains_ini_recursive(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if contains_ini_recursive(&path) {
                return true;
            }
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

fn is_disabled_name(path: &Path) -> bool {
    path.file_name()
        .map(|n| {
            n.to_string_lossy()
                .to_ascii_lowercase()
                .contains("disabled")
        })
        .unwrap_or(false)
}

fn has_ini_directly(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ini"))
                .unwrap_or(false)
    })
}

/// 识别“一个顶层文件夹里按角色分成多个子文件夹”的包结构（如挽昼的 EldredaHR / LindverneHR）。
/// 仅当存在至少两个各自含 ini 的直接子文件夹、全部能匹配到已知角色且命中至少两个不同角色时，
/// 返回 `(子文件夹路径, 子文件夹名, 角色)` 列表。
pub fn split_submods(
    mod_dir: &Path,
    wiki_names: &[String],
) -> Option<Vec<(PathBuf, String, String)>> {
    if has_ini_directly(mod_dir) {
        return None;
    }
    let entries = fs::read_dir(mod_dir).ok()?;
    let mut parts: Vec<(PathBuf, String, String)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "__MACOSX" || name.starts_with('.') {
            continue;
        }
        if !contains_ini_recursive(&path) {
            continue;
        }
        let character = match_character(&path, wiki_names);
        if character == OTHER_CHARACTER {
            return None;
        }
        parts.push((path, name, character));
    }
    if parts.len() < 2 {
        return None;
    }
    let first_character = &parts[0].2;
    if !parts.iter().any(|(_, _, c)| c != first_character) {
        return None;
    }
    Some(parts)
}

pub(crate) fn gate_inis_in_dir(dir: &Path, character: &str, id: u32) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let dir_name = path.to_string_lossy().to_ascii_lowercase();
            if dir_name.contains("disabled") {
                continue;
            }
            gate_inis_in_dir(&path, character, id)?;
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
            && !is_disabled_name(&path)
        {
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(content) = String::from_utf8(bytes) else {
                continue; // 非 UTF-8 的 ini 跳过，不冒险改写
            };
            if content.contains("\\Master\\swapvar==") {
                continue; // 已门控过
            }
            let gated = apply_swapvar_gate(&content, character, id);
            if gated != content {
                atomic_write(&path, &gated)?;
            }
        }
    }
    Ok(())
}

fn unique_path(parent: &Path, name: &str) -> PathBuf {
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

fn unique_file_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.to_string());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 2.. {
        let candidate = dir.join(format!("{stem}-{n}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// 把 GameBanana 下载的 zip 导入 mod 库：
/// - 解压到暂存目录；
/// - 每个含 ini 的顶层文件夹成为一个 mod（若 ini 直接在根则整个包算一个）；
/// - 按 wiki 英文名分类（识别不了归 Other）；
/// - 改写 ini 加 swapvar 门控（SHA 派生编号），写入 meta 文件；
/// - 归位到 `library/<Character>/<ModName>/`，原 zip 移到 `library/_archives/`。
pub fn import_archive(
    profile: &Profile,
    archive: &Path,
    source: &ModSource,
    wiki_names: &[String],
    imported_at: &str,
) -> Result<Vec<ImportedMod>> {
    import_path(profile, archive, source, wiki_names, imported_at, None)
}

pub fn import_dropped_mod(
    profile: &Profile,
    path: &Path,
    character: &str,
    imported_at: &str,
) -> Result<Vec<ImportedMod>> {
    let mut components = Path::new(character).components();
    if !matches!(components.next(), Some(std::path::Component::Normal(name)) if name == character)
        || components.next().is_some()
        || character.contains([':', '\0'])
        || character.eq_ignore_ascii_case(ARCHIVES_DIR)
        || character.eq_ignore_ascii_case(STAGING_DIR)
    {
        return Err(Error::Archive("无效的角色目录".into()));
    }
    if !path.is_dir() && !is_archive_file(path) {
        return Err(Error::Archive(
            "请选择模组文件夹或 ZIP、7Z、RAR 压缩包".into(),
        ));
    }
    let zone = read_zone_identifier(path).unwrap_or_default();
    let source = ModSource {
        zone_id: zone.zone_id,
        host_url: zone.host_url,
        referrer_url: zone.referrer_url,
    };
    import_path(profile, path, &source, &[], imported_at, Some(character))
}

fn copy_mod_directory(source: &Path, destination: &Path) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let metadata = entry.path().symlink_metadata()?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(Error::Archive("模组文件夹包含重解析点".into()));
            }
        }
        let target = destination.join(entry.file_name());
        if metadata.is_dir() {
            fs::create_dir(&target)?;
            copy_mod_directory(&entry.path(), &target)?;
        } else if metadata.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            return Err(Error::Archive("模组文件夹包含不支持的文件类型".into()));
        }
    }
    Ok(())
}

fn import_path(
    profile: &Profile,
    archive: &Path,
    source: &ModSource,
    wiki_names: &[String],
    imported_at: &str,
    target_character: Option<&str>,
) -> Result<Vec<ImportedMod>> {
    let directory = target_character.is_some() && archive.is_dir();
    let archive_name = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| Error::Archive("压缩包路径没有文件名".into()))?;
    let stem_source = archive_name.strip_suffix(".001").unwrap_or(&archive_name);
    let archive_stem = Path::new(stem_source)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "mod".to_string());

    fs::create_dir_all(&profile.library_dir)?;
    let staging_root = profile.library_dir.join(STAGING_DIR);
    fs::create_dir_all(&staging_root)?;
    if directory
        && staging_root
            .canonicalize()?
            .starts_with(archive.canonicalize()?)
    {
        return Err(Error::Archive("不能导入包含模组暂存目录的文件夹".into()));
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging = staging_root.join(format!("{}-{nonce}", std::process::id()));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&staging)?;

    let result = (|| -> Result<Vec<ImportedMod>> {
        if directory {
            copy_mod_directory(archive, &staging)?;
        } else {
            extract_archive(archive, &staging)?;
        }

        // 找出顶层 mod 文件夹；若顶层文件夹内按角色分了多个子文件夹则拆成多个 mod
        let mut mod_dirs: Vec<(PathBuf, String)> = Vec::new();
        for entry in fs::read_dir(&staging)?.filter(|_| !directory) {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir()
                && entry.file_name().to_string_lossy() != "__MACOSX"
                && contains_ini_recursive(&path)
            {
                let outer = entry.file_name().to_string_lossy().to_string();
                if let Some(parts) = split_submods(&path, wiki_names) {
                    for (sub_path, sub_name, _) in parts {
                        mod_dirs.push((sub_path, format!("{outer}-{sub_name}")));
                    }
                } else {
                    mod_dirs.push((path, outer));
                }
            }
        }
        if mod_dirs.is_empty() {
            if !contains_ini_recursive(&staging) {
                return Err(Error::Archive("导入内容没有 .ini 文件".into()));
            }
            mod_dirs.push((
                staging.clone(),
                if directory {
                    archive_name.clone()
                } else {
                    archive_stem.clone()
                },
            ));
        }

        let mut imported = Vec::new();
        for (mod_dir, raw_name) in &mod_dirs {
            let inner = profile
                .is_endfield()
                .then(|| crate::endfield::wrapped_eff(mod_dir))
                .flatten();
            let mod_dir = inner.as_ref().unwrap_or(mod_dir);
            let character = target_character.map(str::to_owned).unwrap_or_else(|| {
                match_character_with_library(mod_dir, wiki_names, &profile.library_dir)
            });
            let swapvar_id = compute_swapvar_id(mod_dir)?;

            let framework = crate::endfield::framework(profile, mod_dir, None);
            if framework != Some(crate::Framework::Eff) {
                gate_inis_in_dir(mod_dir, &character, swapvar_id)?;
            }

            let meta = ModMeta {
                framework,
                character: character.clone(),
                swapvar_id,
                source: source.clone(),
                archive: if directory {
                    String::new()
                } else {
                    archive_name.clone()
                },
                imported_at: imported_at.to_string(),
            };
            fs::write(
                mod_dir.join(META_FILE),
                serde_json::to_string_pretty(&meta)?,
            )?;

            let character_dir = profile.library_dir.join(&character);
            fs::create_dir_all(&character_dir)?;
            let dest = unique_path(&character_dir, raw_name);
            fs::rename(mod_dir, &dest)?;
            let final_name = dest
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| raw_name.clone());
            imported.push(ImportedMod {
                id: format!("{character}/{final_name}"),
                name: final_name,
                character,
                swapvar_id,
            });
        }
        Ok(imported)
    })();

    // 清理暂存目录
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir(&staging_root);
    let imported = result?;
    if target_character.is_some() {
        return Ok(imported);
    }

    // 把原压缩包移入库（保留来源）；移动失败时先复制成功再删除原文件，
    // 复制也失败则保留原文件并返回错误，绝不直接删除用户文件。
    let archives_dir = profile.library_dir.join(ARCHIVES_DIR);
    fs::create_dir_all(&archives_dir)?;
    let dest = unique_file_path(&archives_dir, &archive_name);
    if fs::rename(archive, &dest).is_err() {
        fs::copy(archive, &dest).map_err(|e| {
            Error::Archive(format!(
                "mod 已导入，但无法归档原压缩包（已保留原文件 {}）：{e}",
                archive.display()
            ))
        })?;
        if let Err(e) = fs::remove_file(archive) {
            eprintln!(
                "[import] 压缩包已复制到 {}，但清理原文件失败（原文件保留）：{e}",
                dest.display()
            );
        }
    }

    Ok(imported)
}
