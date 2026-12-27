use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

const SNAPSHOT_ZZZ: &str = include_str!("../resources/wiki_snapshot.json");
const SNAPSHOT_GIMI: &str = include_str!("../resources/characters/gimi.json");
const SNAPSHOT_SRMI: &str = include_str!("../resources/characters/srmi.json");
const SNAPSHOT_WWMI: &str = include_str!("../resources/characters/wwmi.json");
const SNAPSHOT_EFMI: &str = include_str!("../resources/characters/efmi.json");
const SNAPSHOT_HIMI: &str = include_str!("../resources/characters/himi.json");

const ZZZ_WIKI_API: &str = "https://wiki.biligame.com/zzz/api.php";
const ZZZ_WIKI_QUERY: &str = "[[分类:角色]]|?名称|?英文名称|?实装日期|?稀有度|limit=500";

const ENKA_GI_AVATARS: &str =
    "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/gi/avatars.json";
const ENKA_GI_LOCS: &str =
    "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/gi/locs.json";

const STARRAILRES_EN: &str =
    "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/en/characters.json";
const STARRAILRES_CN: &str =
    "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/cn/characters.json";
const STARRAILRES_ICON_BASE: &str = "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/";

const JASM_EF_CHARACTERS: &str =
    "https://raw.githubusercontent.com/Moonholder/JASM-GameAssets/main/Endfield/characters.json";
const JASM_EF_ZH: &str = "https://raw.githubusercontent.com/Moonholder/JASM-GameAssets/main/Endfield/Languages/zh-cn/characters.json";
const JASM_EF_IMAGE_BASE: &str =
    "https://raw.githubusercontent.com/Moonholder/JASM-GameAssets/main/Endfield/Images/Characters/";

const WUWA_IDS_MD: &str = "https://raw.githubusercontent.com/yuhkix/wuwa-ids/master/characters.md";
const WUWA_ROLE_INFO: &str =
    "https://raw.githubusercontent.com/Arikatsu/WutheringWaves_Data/3.8/BinData/role/roleinfo.json";
const WUWA_ZH_PO: &str = "https://raw.githubusercontent.com/ok-oldking/ok-wuthering-waves/master/i18n/zh_CN/LC_MESSAGES/ok.po";
const WUWA_ICON_BASE: &str = "https://raw.githubusercontent.com/TomyJan/WutheringWaves-UIResources/3.8/UIResources/Common/Image/IconRoleHeadCircle256/";

const HI3_AVATAR_DATA: &str = "https://raw.githubusercontent.com/nairieberry/HonkaiImpactData/master/zh-CN/ExcelOutputAsset/AvatarData.json";
const HI3_TEXT_CN: &str = "https://raw.githubusercontent.com/nairieberry/HonkaiImpactData/master/Global/ExcelOutputAsset/Decrypted/TextMap_cn.json";
const HI3_TEXT_EN: &str = "https://raw.githubusercontent.com/nairieberry/HonkaiImpactData/master/Global/ExcelOutputAsset/Decrypted/TextMap_en.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WikiCharacter {
    /// 英文名去空格连写，可直接作角色名 / namespace：Ellen Joe → EllenJoe
    pub name: String,
    /// 英文原名：Ellen Joe
    pub raw_name: String,
    /// 中文名（仅展示参考）
    pub cn_name: String,
    pub rarity: String,
    pub release_date: String,
    /// 头像地址：ZZZ 用前端本地 assets，其余游戏用在线图源
    #[serde(default)]
    pub avatar: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CharacterLabel {
    pub name: String,
    pub cn_name: String,
    pub avatar: String,
}

fn err_str(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// 角色名只保留 ASCII 字母数字：Ellen Joe → EllenJoe，Dr. Ratio → DrRatio。
pub fn canonical_name(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// 为当前游戏生成一个不重复的角色名：重名时按 2、3… 追加后缀。
fn unique_name(raw: &str, seen: &mut HashMap<String, usize>) -> Option<String> {
    let base = canonical_name(raw);
    if base.is_empty() {
        return None;
    }
    let key = base.to_ascii_lowercase();
    let count = *seen.get(&key).unwrap_or(&0);
    let name = if count == 0 {
        base
    } else {
        format!("{base}{}", count + 1)
    };
    seen.insert(key, count + 1);
    Some(name)
}

fn local_zzz_avatar(name: &str) -> String {
    let key: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if key.is_empty() {
        String::new()
    } else {
        format!("assets/avatars/{key}.png")
    }
}

/// 2024年07月04日 → 2024-07-04
fn wiki_date_to_iso(date: &str) -> Option<String> {
    let parts: Vec<&str> = date
        .split(['年', '月', '日'])
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() == 3 {
        Some(format!(
            "{:0>4}-{:0>2}-{:0>2}",
            parts[0], parts[1], parts[2]
        ))
    } else {
        None
    }
}

fn sort_entries(chars: &mut [WikiCharacter]) {
    chars.sort_by(|a, b| {
        let da = wiki_date_to_iso(&a.release_date)
            .or_else(|| (!a.release_date.is_empty()).then(|| a.release_date.clone()))
            .unwrap_or_default();
        let db = wiki_date_to_iso(&b.release_date)
            .or_else(|| (!b.release_date.is_empty()).then(|| b.release_date.clone()))
            .unwrap_or_default();
        db.cmp(&da).then_with(|| a.name.cmp(&b.name))
    });
}

/// 挽昼（Sunbringer）在 wiki 上是三人合一的角色、英文名称一栏为空，
/// 拆成三个独立角色方便建 namespace 和归类 mod。
const SUNBRINGER_PARTS: [(&str, &str); 3] = [
    ("Eldreda", "艾尔妲·挽昼"),
    ("Lindverne", "林德薇恩·挽昼"),
    ("Dracaene", "德蕾琪娜·挽昼"),
];

fn is_sunbringer_aggregate(c: &WikiCharacter) -> bool {
    c.cn_name.trim().trim_matches(['「', '」']).trim() == "挽昼"
        || c.name.eq_ignore_ascii_case("Sunbringer")
}

/// 主角不在 wiki 角色分类里，固定补进名单：
/// 哲用英文名 zhe，铃用 Belle。拉取 wiki 后也始终保留这两项。
const FIXED_CHARACTERS: [(&str, &str, &str, &str, &str); 2] = [
    ("zhe", "zhe", "哲", "主角", "2024年07月04日"),
    ("Belle", "Belle", "铃", "主角", "2024年07月04日"),
];

/// 统一整理 ZZZ 列表：把挽昼拆成三个角色，补上主角哲/铃，并按出场顺序倒序。
fn normalize_zzz_list(mut chars: Vec<WikiCharacter>) -> Vec<WikiCharacter> {
    let has_parts = chars
        .iter()
        .any(|c| SUNBRINGER_PARTS.iter().any(|(name, _)| c.name == *name));
    if has_parts {
        chars.retain(|c| !is_sunbringer_aggregate(c));
    } else {
        let mut expanded = Vec::with_capacity(chars.len() + 2);
        for c in chars {
            if is_sunbringer_aggregate(&c) {
                for (name, cn) in SUNBRINGER_PARTS {
                    expanded.push(WikiCharacter {
                        name: name.to_string(),
                        raw_name: name.to_string(),
                        cn_name: cn.to_string(),
                        rarity: c.rarity.clone(),
                        release_date: c.release_date.clone(),
                        avatar: local_zzz_avatar(name),
                    });
                }
            } else {
                expanded.push(c);
            }
        }
        chars = expanded;
    }
    for (name, raw_name, cn_name, rarity, release_date) in FIXED_CHARACTERS {
        let cn_clean = |s: &str| s.trim().trim_matches(['「', '」']).trim().to_string();
        chars.retain(|c| {
            !c.name.eq_ignore_ascii_case(name) && cn_clean(&c.cn_name) != cn_clean(cn_name)
        });
        chars.push(WikiCharacter {
            name: name.to_string(),
            raw_name: raw_name.to_string(),
            cn_name: cn_name.to_string(),
            rarity: rarity.to_string(),
            release_date: release_date.to_string(),
            avatar: local_zzz_avatar(name),
        });
    }
    for c in &mut chars {
        if c.avatar.trim().is_empty() {
            c.avatar = local_zzz_avatar(&c.name);
        }
    }
    sort_entries(&mut chars);
    chars
}

/// 非 ZZZ 列表：按名字去重，补默认展示字段，并按日期 / 名称稳定排序。
fn normalize_generic_list(importer: &str, mut chars: Vec<WikiCharacter>) -> Vec<WikiCharacter> {
    let mut seen = HashSet::new();
    chars.retain(|c| {
        if c.name.trim().is_empty() || mods_core::validate_character_name(&c.name).is_err() {
            return false;
        }
        seen.insert(c.name.to_ascii_lowercase())
    });
    for c in &mut chars {
        if c.raw_name.trim().is_empty() {
            c.raw_name = c.name.clone();
        }
        if c.cn_name.trim().is_empty() {
            c.cn_name = c.name.clone();
        }
        if importer.eq_ignore_ascii_case("ZZMI") && c.avatar.trim().is_empty() {
            c.avatar = local_zzz_avatar(&c.name);
        }
    }
    // 有实装日期的游戏（终末地等）新角色在前；其余保持数据源顺序。
    if chars.iter().any(|c| !c.release_date.trim().is_empty()) {
        sort_entries(&mut chars);
    }
    chars
}

pub fn normalize(importer: &str, chars: Vec<WikiCharacter>) -> Vec<WikiCharacter> {
    if importer.eq_ignore_ascii_case("ZZMI") {
        normalize_zzz_list(chars)
    } else {
        normalize_generic_list(importer, chars)
    }
}

fn snapshot_json(importer: &str) -> Option<&'static str> {
    match importer.to_ascii_uppercase().as_str() {
        "ZZMI" => Some(SNAPSHOT_ZZZ),
        "GIMI" => Some(SNAPSHOT_GIMI),
        "SRMI" => Some(SNAPSHOT_SRMI),
        "WWMI" => Some(SNAPSHOT_WWMI),
        "EFMI" => Some(SNAPSHOT_EFMI),
        "HIMI" => Some(SNAPSHOT_HIMI),
        _ => None,
    }
}

pub fn offline_snapshot(importer: &str) -> Vec<WikiCharacter> {
    let raw = snapshot_json(importer).unwrap_or("[]");
    let list: Vec<WikiCharacter> = serde_json::from_str(raw).unwrap_or_default();
    normalize(importer, list)
}

/// 启动时优先读取磁盘缓存；没有缓存（或缓存损坏）时退回随包内置快照。
pub fn load_initial(importer: &str, cache_file: &Path) -> Vec<WikiCharacter> {
    let cached: Option<Vec<WikiCharacter>> = std::fs::read_to_string(cache_file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    normalize(
        importer,
        cached.unwrap_or_else(|| offline_snapshot(importer)),
    )
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(err_str)
}

async fn fetch_text(client: &reqwest::Client, url: &str, label: &str) -> Result<String, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("请求{label}失败：{e}"))?
        .error_for_status()
        .map_err(|e| format!("{label}返回错误状态：{e}"))?;
    resp.text()
        .await
        .map_err(|e| format!("读取{label}失败：{e}"))
}

pub async fn fetch_for_game(importer: &str) -> Result<Vec<WikiCharacter>, String> {
    let id = importer.to_ascii_uppercase();
    match id.as_str() {
        "ZZMI" => fetch_zzz().await,
        "GIMI" => {
            let c = client()?;
            let avatars = fetch_text(&c, ENKA_GI_AVATARS, "原神角色列表").await?;
            let locs = fetch_text(&c, ENKA_GI_LOCS, "原神角色译名").await?;
            parse_gimi(&avatars, &locs)
        }
        "SRMI" => {
            let c = client()?;
            let en = fetch_text(&c, STARRAILRES_EN, "星穹铁道角色列表").await?;
            let cn = fetch_text(&c, STARRAILRES_CN, "星穹铁道角色译名").await?;
            parse_srmi(&en, &cn)
        }
        "EFMI" => {
            let c = client()?;
            let chars = fetch_text(&c, JASM_EF_CHARACTERS, "终末地角色列表").await?;
            let zh = fetch_text(&c, JASM_EF_ZH, "终末地角色译名").await?;
            parse_efmi(&chars, &zh)
        }
        "WWMI" => {
            let c = client()?;
            let md = fetch_text(&c, WUWA_IDS_MD, "鸣潮角色列表").await?;
            let role_info = fetch_text(&c, WUWA_ROLE_INFO, "鸣潮角色配置").await?;
            let po = fetch_text(&c, WUWA_ZH_PO, "鸣潮角色译名").await?;
            parse_wwmi(&md, &role_info, &po)
        }
        "HIMI" => {
            let c = client()?;
            let avatars = fetch_text(&c, HI3_AVATAR_DATA, "崩坏3角色列表").await?;
            let cn = fetch_text(&c, HI3_TEXT_CN, "崩坏3中文文本").await?;
            let en = fetch_text(&c, HI3_TEXT_EN, "崩坏3英文文本").await?;
            parse_himi(&avatars, &cn, &en)
        }
        _ => Err(format!("不支持的游戏导入器：{importer}")),
    }
}

// ---------------------------------------------------------------------------
// 绝区零（Bilibili wiki Semantic Ask API）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct AskResponse {
    query: Option<AskQuery>,
}

#[derive(Deserialize)]
struct AskQuery {
    results: HashMap<String, AskResult>,
}

#[derive(Deserialize)]
struct AskResult {
    #[serde(default)]
    fulltext: String,
    #[serde(default)]
    printouts: HashMap<String, Vec<String>>,
}

async fn fetch_zzz() -> Result<Vec<WikiCharacter>, String> {
    let c = client()?;
    let resp = c
        .get(ZZZ_WIKI_API)
        .query(&[
            ("action", "ask"),
            ("query", ZZZ_WIKI_QUERY),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|e| format!("请求绝区零 wiki 失败：{e}"))?
        .error_for_status()
        .map_err(|e| format!("绝区零 wiki 返回错误状态：{e}"))?;
    let data: AskResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析绝区零 wiki 数据失败：{e}"))?;
    let query = data
        .query
        .ok_or_else(|| "绝区零 wiki 返回数据缺少 query 字段".to_string())?;

    let mut seen = HashSet::new();
    let mut chars = Vec::new();
    for (title, result) in query.results {
        let fulltext = result.fulltext.trim();
        let cn_name = result
            .printouts
            .get("名称")
            .and_then(|v| v.first())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if fulltext.is_empty() {
                    title.trim().to_string()
                } else {
                    fulltext.to_string()
                }
            });
        let raw_name = result
            .printouts
            .get("英文名称")
            .and_then(|v| v.first())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        // 英文名缺失时（如刚实装还没来得及填的新角色）退回中文名，不丢条目
        let raw_name = if raw_name.is_empty() {
            cn_name.replace(['「', '」'], "").trim().to_string()
        } else {
            raw_name
        };
        let name: String = raw_name.split_whitespace().collect();
        if mods_core::validate_character_name(&name).is_err() {
            continue;
        }
        let release_date = result
            .printouts
            .get("实装日期")
            .and_then(|v| v.first())
            .cloned()
            .unwrap_or_default();
        if wiki_date_to_iso(&release_date).is_none() {
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let rarity = result
            .printouts
            .get("稀有度")
            .and_then(|v| v.first())
            .cloned()
            .unwrap_or_default();
        chars.push(WikiCharacter {
            name: name.clone(),
            raw_name,
            cn_name,
            rarity,
            release_date,
            avatar: local_zzz_avatar(&name),
        });
    }
    // 空结果通常意味着接口被限流或返回结构异常，不能用它覆盖现有缓存。
    if chars.len() < 10 {
        return Err(format!(
            "绝区零 wiki 返回的角色数据不完整（仅 {} 个），保留原缓存",
            chars.len()
        ));
    }
    Ok(normalize_zzz_list(chars))
}

// ---------------------------------------------------------------------------
// 原神（EnkaNetwork API-docs 数据）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct GimiAvatar {
    #[serde(rename = "NameTextMapHash")]
    name_hash: u64,
    #[serde(rename = "SideIconName", default)]
    side_icon_name: String,
    #[serde(rename = "QualityType", default)]
    quality_type: String,
}

pub fn parse_gimi(avatars: &str, locs: &str) -> Result<Vec<WikiCharacter>, String> {
    let avatars: HashMap<String, GimiAvatar> =
        serde_json::from_str(avatars).map_err(|e| format!("解析原神角色列表失败：{e}"))?;
    let locs: HashMap<String, HashMap<String, String>> =
        serde_json::from_str(locs).map_err(|e| format!("解析原神角色译名失败：{e}"))?;
    let zh = locs
        .get("zh-cn")
        .ok_or_else(|| "原神译名缺少 zh-cn".to_string())?;
    let en = locs
        .get("en")
        .ok_or_else(|| "原神译名缺少 en".to_string())?;
    let mut ids: Vec<&String> = avatars
        .keys()
        .filter(|id| id.len() == 8 && id.chars().all(|c| c.is_ascii_digit()))
        .collect();
    ids.sort();

    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for id in ids {
        let a = &avatars[id];
        let key = a.name_hash.to_string();
        let (Some(en_name), Some(zh_name)) = (en.get(&key), zh.get(&key)) else {
            continue;
        };
        let (raw, cn) = if en_name == "Traveler" {
            if a.side_icon_name.contains("PlayerBoy") {
                ("Aether".to_string(), "空".to_string())
            } else if a.side_icon_name.contains("PlayerGirl") {
                ("Lumine".to_string(), "荧".to_string())
            } else {
                (en_name.clone(), zh_name.clone())
            }
        } else {
            (en_name.clone(), zh_name.clone())
        };
        let Some(name) = unique_name(&raw, &mut seen) else {
            continue;
        };
        let file = a
            .side_icon_name
            .trim_start_matches("/ui/")
            .replace("_Side_", "_");
        let avatar = if file.is_empty() {
            String::new()
        } else {
            format!("https://enka.network/ui/{file}")
        };
        let rarity = match a.quality_type.as_str() {
            "QUALITY_ORANGE" => "5",
            "QUALITY_PURPLE" => "4",
            _ => "",
        };
        out.push(WikiCharacter {
            name,
            raw_name: raw,
            cn_name: cn,
            rarity: rarity.to_string(),
            release_date: String::new(),
            avatar,
        });
    }
    Ok(normalize_generic_list("GIMI", out))
}

// ---------------------------------------------------------------------------
// 崩坏：星穹铁道（StarRailRes）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SrCharacter {
    #[serde(default)]
    name: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    rarity: serde_json::Value,
}

pub fn parse_srmi(en_json: &str, cn_json: &str) -> Result<Vec<WikiCharacter>, String> {
    let en: HashMap<String, SrCharacter> =
        serde_json::from_str(en_json).map_err(|e| format!("解析星穹铁道角色列表失败：{e}"))?;
    let cn: HashMap<String, SrCharacter> =
        serde_json::from_str(cn_json).map_err(|e| format!("解析星穹铁道角色译名失败：{e}"))?;
    let mut ids: Vec<&String> = en.keys().collect();
    ids.sort();
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for id in ids {
        if id.starts_with('8') {
            continue;
        }
        let a = &en[id];
        if a.name.trim().is_empty() || a.name.contains('{') {
            continue;
        }
        let cn_name = cn
            .get(id)
            .map(|c| c.name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| a.name.clone());
        let Some(name) = unique_name(&a.name, &mut seen) else {
            continue;
        };
        let rarity = match &a.rarity {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => s.clone(),
            _ => String::new(),
        };
        out.push(WikiCharacter {
            name,
            raw_name: a.name.clone(),
            cn_name,
            rarity,
            release_date: String::new(),
            avatar: format!("{STARRAILRES_ICON_BASE}{}", a.icon.trim_start_matches('/')),
        });
    }
    Ok(normalize_generic_list("SRMI", out))
}

// ---------------------------------------------------------------------------
// 终末地（JASM-GameAssets）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct JasmCharacter {
    #[serde(rename = "InternalName", default)]
    internal_name: String,
    #[serde(rename = "ModFilesName", default)]
    mod_files_name: String,
    #[serde(rename = "DisplayName", default)]
    display_name: String,
    #[serde(rename = "Image", default)]
    image: String,
    #[serde(rename = "Rarity", default)]
    rarity: serde_json::Value,
    #[serde(rename = "ReleaseDate", default)]
    release_date: Option<String>,
}

#[derive(Deserialize)]
struct JasmZh {
    #[serde(rename = "InternalName")]
    internal_name: String,
    #[serde(rename = "DisplayName")]
    display_name: String,
}

pub fn parse_efmi(chars_json: &str, zh_json: &str) -> Result<Vec<WikiCharacter>, String> {
    let chars: Vec<JasmCharacter> =
        serde_json::from_str(chars_json).map_err(|e| format!("解析终末地角色列表失败：{e}"))?;
    let zh_list: Vec<JasmZh> =
        serde_json::from_str(zh_json).map_err(|e| format!("解析终末地角色译名失败：{e}"))?;
    let zh: HashMap<String, String> = zh_list
        .into_iter()
        .map(|z| (z.internal_name, z.display_name))
        .collect();
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for c in chars {
        let raw = if c.display_name.trim().is_empty() {
            c.mod_files_name.clone()
        } else {
            c.display_name.clone()
        };
        if raw.trim().is_empty() {
            continue;
        }
        let Some(name) = unique_name(&c.mod_files_name, &mut seen) else {
            continue;
        };
        let cn_name = zh
            .get(&c.internal_name)
            .or_else(|| zh.get(&c.mod_files_name))
            .cloned()
            .unwrap_or_else(|| raw.clone());
        let rarity = match &c.rarity {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => s.clone(),
            _ => String::new(),
        };
        let release_date = c
            .release_date
            .as_deref()
            .map(|s| s.get(..10).unwrap_or(s).to_string())
            .unwrap_or_default();
        out.push(WikiCharacter {
            name,
            raw_name: raw,
            cn_name,
            rarity,
            release_date,
            avatar: format!("{JASM_EF_IMAGE_BASE}{}", c.image.trim_start_matches('/')),
        });
    }
    Ok(normalize_generic_list("EFMI", out))
}

// ---------------------------------------------------------------------------
// 鸣潮（wuwa-ids + Arikatsu 配置表 + ok-ww 中文译名 + TomyJan 图标）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct WwRole {
    #[serde(rename = "Id")]
    id: u64,
    #[serde(rename = "RoleType", default)]
    role_type: i32,
    #[serde(rename = "QualityId", default)]
    quality_id: i32,
    #[serde(rename = "RoleHeadIconCircle", default)]
    icon: String,
}

fn unquote_po_token(token: &str) -> Option<String> {
    let t = token.trim();
    if !t.starts_with('"') || !t.ends_with('"') || t.len() < 2 {
        return None;
    }
    serde_json::from_str::<String>(t).ok().or_else(|| {
        let inner = &t[1..t.len() - 1];
        Some(
            inner
                .replace("\\n", "\n")
                .replace("\\t", "\t")
                .replace("\\\"", "\"")
                .replace("\\\\", "\\"),
        )
    })
}

pub fn parse_po_zh(po: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for block in po.replace("\r\n", "\n").split("\n\n") {
        let mut id = String::new();
        let mut val = String::new();
        let mut mode = 0u8;
        for raw in block.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("msgid ") {
                if let Some(s) = unquote_po_token(rest) {
                    id = s;
                }
                mode = 1;
            } else if let Some(rest) = line.strip_prefix("msgstr ") {
                if let Some(s) = unquote_po_token(rest) {
                    val = s;
                }
                mode = 2;
            } else if line.starts_with("msgid_plural") {
                mode = 0;
            } else if line.starts_with('"')
                && mode != 0
                && let Some(part) = unquote_po_token(line)
            {
                if mode == 1 {
                    id.push_str(&part);
                } else {
                    val.push_str(&part);
                }
            }
        }
        if !id.is_empty() && !val.is_empty() {
            map.insert(id, val);
        }
    }
    map
}

pub fn parse_wwmi(md: &str, role_json: &str, po: &str) -> Result<Vec<WikiCharacter>, String> {
    let roles: Vec<WwRole> =
        serde_json::from_str(role_json).map_err(|e| format!("解析鸣潮角色配置失败：{e}"))?;
    let by_id: HashMap<u64, &WwRole> = roles.iter().map(|r| (r.id, r)).collect();
    let zh = parse_po_zh(po);
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            continue;
        }
        let mut cells = trimmed.split('|').map(str::trim).filter(|s| !s.is_empty());
        let (Some(id_cell), Some(name_cell)) = (cells.next(), cells.next()) else {
            continue;
        };
        let id_str = id_cell.trim_matches('`');
        let Ok(id) = id_str.parse::<u64>() else {
            continue;
        };
        let Some(role) = by_id.get(&id) else {
            continue;
        };
        if role.role_type != 1 {
            continue;
        }
        let raw = name_cell.to_string();
        if raw.is_empty() {
            continue;
        }
        let Some(name) = unique_name(&raw, &mut seen) else {
            continue;
        };
        let cn_name = zh.get(&raw).cloned().unwrap_or_else(|| raw.clone());
        let icon_num = role
            .icon
            .find("Circle256_")
            .and_then(|start| {
                let rest = &role.icon[start + "Circle256_".len()..];
                rest.find("_UI").map(|end| &rest[..end])
            })
            .filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty());
        let avatar = icon_num
            .map(|n| format!("{WUWA_ICON_BASE}T_IconRoleHeadCircle256_{n}_UI.png"))
            .unwrap_or_default();
        out.push(WikiCharacter {
            name,
            raw_name: raw,
            cn_name,
            rarity: if role.quality_id > 0 {
                role.quality_id.to_string()
            } else {
                String::new()
            },
            release_date: String::new(),
            avatar,
        });
    }
    Ok(normalize_generic_list("WWMI", out))
}

// ---------------------------------------------------------------------------
// 崩坏3（HonkaiImpactData）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Hi3Hash {
    hash: i64,
}

#[derive(Deserialize)]
struct Hi3Avatar {
    #[serde(rename = "FaceAnimationGroupName", default)]
    face_group: Option<String>,
    #[serde(rename = "avatarRegistryKey", default)]
    registry_key: Option<String>,
    #[serde(rename = "firstName", default)]
    first_name: Option<Hi3Hash>,
}

#[derive(Deserialize)]
struct Hi3Text {
    #[serde(rename = "Hash")]
    hash: i64,
    #[serde(rename = "Text", default)]
    text: String,
}

pub fn parse_himi(
    avatar_json: &str,
    cn_json: &str,
    en_json: &str,
) -> Result<Vec<WikiCharacter>, String> {
    let avatars: Vec<Hi3Avatar> =
        serde_json::from_str(avatar_json).map_err(|e| format!("解析崩坏3角色列表失败：{e}"))?;
    let cn: HashMap<i64, String> = serde_json::from_str::<Vec<Hi3Text>>(cn_json)
        .map_err(|e| format!("解析崩坏3中文文本失败：{e}"))?
        .into_iter()
        .map(|x| (x.hash, x.text))
        .collect();
    let en: HashMap<i64, String> = serde_json::from_str::<Vec<Hi3Text>>(en_json)
        .map_err(|e| format!("解析崩坏3英文文本失败：{e}"))?
        .into_iter()
        .map(|x| (x.hash, x.text))
        .collect();
    let mut seen_groups = HashSet::new();
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for a in avatars {
        let group = a
            .face_group
            .or_else(|| {
                a.registry_key
                    .as_deref()
                    .and_then(|k| k.split('_').next().map(str::to_string))
            })
            .unwrap_or_default();
        if group.is_empty() || !seen_groups.insert(group.clone()) {
            continue;
        }
        let Some(hash) = a.first_name.as_ref().map(|h| h.hash) else {
            continue;
        };
        let raw = en.get(&hash).cloned().unwrap_or_default();
        if raw.is_empty() || raw.contains('{') || raw.contains('}') {
            continue;
        }
        if raw == "Himeko" && group == "Adam" {
            continue;
        }
        let Some(name) = unique_name(&raw, &mut seen) else {
            continue;
        };
        let cn_name = cn.get(&hash).cloned().unwrap_or_else(|| raw.clone());
        out.push(WikiCharacter {
            name,
            raw_name: raw,
            cn_name,
            rarity: String::new(),
            release_date: String::new(),
            avatar: String::new(),
        });
    }
    Ok(normalize_generic_list("HIMI", out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_adds_protagonists_and_replaces_wiki_duplicates() {
        let input = vec![
            WikiCharacter {
                name: "Wise".into(),
                raw_name: "Wise".into(),
                cn_name: "哲".into(),
                rarity: "S".into(),
                release_date: "2024年07月04日".into(),
                avatar: String::new(),
            },
            WikiCharacter {
                name: "Belle".into(),
                raw_name: "Belle".into(),
                cn_name: "铃".into(),
                rarity: "S".into(),
                release_date: "2025年01月01日".into(),
                avatar: String::new(),
            },
        ];
        let out = normalize("ZZMI", input);
        assert!(out.iter().any(|c| c.name == "zhe" && c.cn_name == "哲"));
        assert!(!out.iter().any(|c| c.name == "Wise"));
        let belles: Vec<_> = out.iter().filter(|c| c.cn_name == "铃").collect();
        assert_eq!(belles.len(), 1);
        assert_eq!(belles[0].name, "Belle");
        assert_eq!(belles[0].release_date, "2024年07月04日");
        assert!(out.iter().all(|c| !c.avatar.is_empty()));
        assert_eq!(
            out.iter().find(|c| c.name == "zhe").unwrap().avatar,
            "assets/avatars/zhe.png"
        );
    }

    #[test]
    fn snapshots_are_available_for_all_games() {
        for (game, min) in [
            ("ZZMI", 50),
            ("GIMI", 100),
            ("SRMI", 60),
            ("WWMI", 30),
            ("EFMI", 30),
            ("HIMI", 10),
        ] {
            let list = offline_snapshot(game);
            assert!(list.len() >= min, "{game} 只有 {} 个角色", list.len());
            for c in &list {
                assert!(
                    mods_core::validate_character_name(&c.name).is_ok(),
                    "{game} 角色名无效: {}",
                    c.name
                );
            }
        }
    }

    #[test]
    fn parse_gimi_maps_names_and_icons() {
        let avatars = r#"{
            "10000002": {"NameTextMapHash": 123, "SideIconName": "/ui/UI_AvatarIcon_Side_Ayaka.png", "QualityType": "QUALITY_ORANGE"},
            "10000005": {"NameTextMapHash": 456, "SideIconName": "/ui/UI_AvatarIcon_Side_PlayerBoy.png", "QualityType": "QUALITY_ORANGE"},
            "10000005-501": {"NameTextMapHash": 123, "SideIconName": "/ui/UI_AvatarIcon_Side_Ayaka.png", "QualityType": "QUALITY_ORANGE"}
        }"#;
        let locs = r#"{
            "en": {"123": "Kamisato Ayaka", "456": "Traveler"},
            "zh-cn": {"123": "神里绫华", "456": "旅行者"}
        }"#;
        let list = parse_gimi(avatars, locs).unwrap();
        assert_eq!(list.len(), 2);
        let ayaka = list.iter().find(|c| c.name == "KamisatoAyaka").unwrap();
        assert_eq!(ayaka.cn_name, "神里绫华");
        assert_eq!(
            ayaka.avatar,
            "https://enka.network/ui/UI_AvatarIcon_Ayaka.png"
        );
        assert!(list.iter().any(|c| c.name == "Aether" && c.cn_name == "空"));
    }

    #[test]
    fn parse_efmi_uses_chinese_names_and_dates() {
        let chars = r#"[
            {"InternalName":"Estella","ModFilesName":"Estella","DisplayName":"Estella","Image":"Estella.png","Rarity":4,"ReleaseDate":"2026-02-13T00:00:00"}
        ]"#;
        let zh = r#"[{"InternalName":"Estella","DisplayName":"埃特拉"}]"#;
        let list = parse_efmi(chars, zh).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Estella");
        assert_eq!(list[0].cn_name, "埃特拉");
        assert_eq!(list[0].release_date, "2026-02-13");
        assert_eq!(list[0].rarity, "4");
        assert!(list[0].avatar.ends_with("/Estella.png"));
    }

    #[test]
    fn parse_srmi_skips_nickname_and_dedupes() {
        let en = r#"{
            "1001":{"name":"March 7th","icon":"icon/character/1001.png","rarity":4},
            "1224":{"name":"March 7th","icon":"icon/character/1224.png","rarity":4},
            "8001":{"name":"{NICKNAME}","icon":"icon/character/8001.png","rarity":5}
        }"#;
        let cn = r#"{
            "1001":{"name":"三月七"},
            "1224":{"name":"三月七"},
            "8001":{"name":"{NICKNAME}"}
        }"#;
        let list = parse_srmi(en, cn).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "March7th");
        assert_eq!(list[1].name, "March7th2");
        assert!(list.iter().all(|c| c.avatar.ends_with(".png")));
    }

    #[test]
    fn parse_wwmi_maps_icon_and_chinese() {
        let md = "| ID | Name |\n|----|------|\n| `1402` | Yangyang |\n| `1202` | Chixia |";
        let role = r#"[
            {"Id":1402,"RoleType":1,"QualityId":4,"RoleHeadIconCircle":"/Game/Aki/T_IconRoleHeadCircle256_1_UI.T_IconRoleHeadCircle256_1_UI"},
            {"Id":1202,"RoleType":1,"QualityId":4,"RoleHeadIconCircle":"/Game/Aki/T_IconRoleHeadCircle256_2_UI.T_IconRoleHeadCircle256_2_UI"}
        ]"#;
        let po = "msgid \"Yangyang\"\nmsgstr \"秧秧\"\n\nmsgid \"Chixia\"\nmsgstr \"炽霞\"\n";
        let list = parse_wwmi(md, role, po).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Yangyang");
        assert_eq!(list[0].cn_name, "秧秧");
        assert!(list[0].avatar.contains("T_IconRoleHeadCircle256_1_UI.png"));
    }
}
