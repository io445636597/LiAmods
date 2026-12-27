use super::*;

fn setting<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (name, value) = line.split([';', '#']).next()?.split_once('=')?;
    (name.trim().eq_ignore_ascii_case(key) && !value.trim().is_empty()).then(|| value.trim())
}

// EFMI 开启区域哈希后，XXMI 先按绘制数量筛选，再查哈希。两项必须来自同一个段。
fn position_pair(dir: &Path, wanted: Option<&str>) -> Option<(String, u32)> {
    for ini in mod_ini_paths(dir) {
        let Ok(bytes) = fs::read(ini) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.trim_start_matches('\u{feff}').lines().peekable();
        while let Some(header) = lines.next() {
            if !header
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("[textureoverride")
            {
                continue;
            }
            let mut hash = None;
            let mut count = None;
            while let Some(line) = lines.next_if(|l| !l.trim_start().starts_with('[')) {
                if let Some(value) = setting(line, "hash") {
                    hash = Some(value);
                }
                if let Some(value) = setting(line, "match_index_count") {
                    count = value.parse::<u32>().ok();
                }
            }
            if let (Some(hash), Some(count)) = (hash, count)
                && count > 0
                && hash.len() == 8
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
                && wanted.is_none_or(|h| h.eq_ignore_ascii_case(hash))
            {
                return Some((hash.to_owned(), count));
            }
        }
    }
    None
}

pub(super) fn repair_position<'a>(
    path: &Path,
    sources: impl IntoIterator<Item = &'a Path>,
) -> Result<()> {
    let bytes = fs::read(path)?;
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(());
    };
    let mut lines: Vec<_> = text.lines().collect();
    let Some(start) = lines.iter().position(|l| is_position_section_header(l)) else {
        return Ok(());
    };
    let mut hash_line = None;
    let mut placeholder = None;
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        if line.trim_start().starts_with('[') {
            break;
        }
        if setting(line, "match_index_count").is_some() {
            return Ok(());
        }
        if let Some(hash) = setting(line, "hash") {
            hash_line = Some((i, hash));
        } else if line.trim_start().starts_with(';') && line.contains("hash =") {
            placeholder = Some(i);
        }
    }
    let wanted = hash_line.map(|(_, hash)| hash);
    let Some((hash, count)) = sources
        .into_iter()
        .find_map(|dir| position_pair(dir, wanted))
    else {
        return Ok(());
    };
    let hash_text = format!("hash = {hash}");
    let index = if let Some((i, _)) = hash_line {
        i
    } else if let Some(i) = placeholder {
        lines[i] = &hash_text;
        i
    } else {
        lines.insert(start + 1, &hash_text);
        start + 1
    };
    let count_text = format!("match_index_count = {count}");
    lines.insert(index + 1, &count_text);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = lines.join(newline);
    if text.ends_with('\n') {
        out.push_str(newline);
    }
    atomic_write(path, &out)
}

pub(super) fn repair_masters(mods_dir: &Path, mods: &[ModInfo]) -> Result<()> {
    for master in scan_characters(mods_dir)? {
        let mut sources: Vec<_> = mods
            .iter()
            .filter(|m| {
                m.framework == Some(Framework::Efmi)
                    && m.character.eq_ignore_ascii_case(&master.name)
            })
            .collect();
        sources.sort_by_key(|m| !m.enabled);
        repair_position(
            &mods_dir.join(master.file_name),
            sources.iter().map(|m| Path::new(&m.source)),
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Framework {
    Eff,
    Efmi,
}

pub(super) fn framework(
    profile: &Profile,
    dir: &Path,
    meta: Option<&ModMeta>,
) -> Option<Framework> {
    if !profile.is_endfield() {
        return None;
    }
    if let Some(kind) = meta.and_then(|m| m.framework) {
        return Some(kind);
    }
    // 旧库未记录框架。保留原有 EFMI 导入行为，EFF 依据声明识别。
    Some(if is_eff(dir) {
        Framework::Eff
    } else {
        Framework::Efmi
    })
}

// 仅剥离没有其他内容的外层目录，保证链接根目录能直接读到 EFF mod.ini。
pub(super) fn wrapped_eff(dir: &Path) -> Option<PathBuf> {
    let mut current = dir.to_owned();
    loop {
        let mut entries = fs::read_dir(&current).ok()?;
        let child = entries.next()?.ok()?;
        if entries.next().is_some() || !child.file_type().ok()?.is_dir() {
            return None;
        }
        current = child.path();
        if is_eff(&current) {
            return Some(current);
        }
    }
}

fn is_eff(dir: &Path) -> bool {
    let Ok(data) = fs::read(dir.join("mod.ini")) else {
        return false;
    };
    let ini = String::from_utf8_lossy(&data);
    let mut in_mod = false;
    let mut format3 = false;
    let mut assembly = false;
    let mut replacement = false;
    for line in ini.trim_start_matches('\u{feff}').lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            in_mod = line.eq_ignore_ascii_case("[mod]");
            replacement |= line.to_ascii_lowercase().starts_with("[replace");
        } else if in_mod && let Some((k, v)) = line.split_once('=') {
            format3 |= k.trim().eq_ignore_ascii_case("format") && v.trim() == "3";
            assembly |= k.trim().eq_ignore_ascii_case("assembly_version") && v.trim() == "1";
        }
    }
    format3 && (assembly || replacement || dir.join(".eff-studio-export.json").is_file())
}

fn launcher_root(profile: &Profile) -> Option<PathBuf> {
    let path = profile
        .migoto_root
        .parent()?
        .join("XXMI Launcher Config.json");
    let data = fs::read_to_string(path).ok()?;
    let config: serde_json::Value =
        serde_json::from_str(data.trim_start_matches('\u{feff}')).ok()?;
    let root = PathBuf::from(
        config
            .pointer("/Importers/EFMI/Importer/game_folder")?
            .as_str()?
            .trim(),
    );
    (root.is_absolute() && root.join("Endfield.exe").is_file()).then_some(root)
}

pub(super) fn link_path(profile: &Profile, leaf: &str) -> Result<PathBuf> {
    let root = launcher_root(profile)
        .or_else(|| {
            let exe = parse_d3dx_launch(&profile.migoto_root.join("d3dx.ini"))?;
            if exe.file_name()?.eq_ignore_ascii_case("Endfield.exe") && exe.is_file() {
                return exe.parent().map(Path::to_owned);
            }
            None
        })
        .ok_or_else(|| {
            Error::InvalidProfile(
                "找不到 Endfield.exe，请检查 XXMI 终末地游戏目录或 EFMI/d3dx.ini 的 launch 路径"
                    .into(),
            )
        })?;
    Ok(root.join("plugin").join("mods").join(leaf))
}

pub(super) fn conflict(path: &Path, id: &str) -> Error {
    if link::exists(path) {
        Error::LinkTargetMismatch(id.into())
    } else if path.exists() {
        Error::TargetNotLink(id.into())
    } else {
        Error::ModNotEnabled(id.into())
    }
}

pub(super) fn enable(
    profile: &Profile,
    source: &Path,
    leaf: &str,
    meta: Option<&ModMeta>,
) -> Result<()> {
    let path = link_path(profile, leaf)?;
    let existing = link_matches(&path, source);
    if !existing {
        if link::exists(&path) || path.exists() {
            return Err(conflict(&path, leaf));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        link::create(&fs::canonicalize(source)?, &path)?;
    }
    // 旧版可能已将 EFF 链到 EFMI。新链接成功后才清理指向同一原件的旧链接。
    let old = matching_mod_links(profile, leaf, source);
    for p in &old {
        if let Err(e) = link::delete(p) {
            if !existing {
                let _ = link::delete(&path);
            }
            return Err(e);
        }
    }
    if !old.is_empty()
        && let Some(m) = meta
    {
        let _ = set_swapvar_member(&profile.mods_dir, &m.character, m.swapvar_id, false);
    }
    Ok(())
}
