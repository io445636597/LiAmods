use crate::characters::CharacterLabel;
use mods_core::{CharacterInfo, ModInfo};
use std::collections::{HashMap, HashSet};

pub const ACCENT_COLOR: u32 = 0x2f6fed;
pub const ACCENT_PALE: u32 = 0xeaf2ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryView {
    All,
    Enabled,
    Disabled,
    Other,
    MissingCover,
}

impl LibraryView {
    pub fn matches(self, item: &ModInfo) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => item.enabled,
            Self::Disabled => !item.enabled,
            Self::Other => item.character.eq_ignore_ascii_case("other"),
            Self::MissingCover => !item.has_cover,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Character,
    Name,
    Swapvar,
}

#[derive(Clone, Debug)]
pub struct CategoryEntry {
    pub name: String,
    pub master: bool,
    pub mod_count: usize,
}

pub fn label_for(name: &str, labels: &[CharacterLabel]) -> String {
    if name.eq_ignore_ascii_case("other") {
        return "未分类".to_string();
    }
    labels
        .iter()
        .find(|label| label.name.eq_ignore_ascii_case(name))
        .map(|label| {
            if label.cn_name.trim().is_empty() {
                label.name.clone()
            } else {
                label.cn_name.clone()
            }
        })
        .unwrap_or_else(|| name.to_string())
}

pub fn category_entries(
    characters: &[CharacterInfo],
    mods: &[ModInfo],
    labels: &[CharacterLabel],
) -> Vec<CategoryEntry> {
    let mut entries: HashMap<String, CategoryEntry> = HashMap::new();
    for character in characters {
        entries
            .entry(character.name.to_ascii_lowercase())
            .or_insert_with(|| CategoryEntry {
                name: character.name.clone(),
                master: false,
                mod_count: 0,
            })
            .master = true;
    }
    for item in mods {
        let entry = entries
            .entry(item.character.to_ascii_lowercase())
            .or_insert_with(|| CategoryEntry {
                name: item.character.clone(),
                master: false,
                mod_count: 0,
            });
        entry.mod_count += 1;
    }
    let order: HashMap<String, usize> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| (label.name.to_ascii_lowercase(), index))
        .collect();
    let mut entries: Vec<_> = entries.into_values().collect();
    entries.sort_by(|left, right| {
        let order_of = |name: &str| {
            if name.eq_ignore_ascii_case("other") {
                usize::MAX
            } else {
                *order
                    .get(&name.to_ascii_lowercase())
                    .unwrap_or(&(usize::MAX - 1))
            }
        };
        order_of(&left.name)
            .cmp(&order_of(&right.name))
            .then_with(|| label_for(&left.name, labels).cmp(&label_for(&right.name, labels)))
    });
    entries
}

pub fn visible_mods<'a>(
    mods: &'a [ModInfo],
    category: Option<&str>,
    view: LibraryView,
    sort: SortMode,
    query: &str,
    labels: &[CharacterLabel],
) -> Vec<&'a ModInfo> {
    let needle = query.trim().to_lowercase();
    let mut visible: Vec<_> = mods
        .iter()
        .filter(|item| {
            if category.is_some_and(|selected| !item.character.eq_ignore_ascii_case(selected)) {
                return false;
            }
            if !view.matches(item) {
                return false;
            }
            if !needle.is_empty() {
                let label = label_for(&item.character, labels);
                let source = item
                    .host_url
                    .as_deref()
                    .map(source_label)
                    .unwrap_or_else(|| "本地导入".to_string());
                let haystack = format!(
                    "{} {} {} {} {} {} {}",
                    item.name,
                    item.id,
                    item.swapvar_id.map(|id| id.to_string()).unwrap_or_default(),
                    item.character,
                    label,
                    item.host_url.as_deref().unwrap_or_default(),
                    source
                )
                .to_lowercase();
                if !haystack.contains(&needle) {
                    return false;
                }
            }
            true
        })
        .collect();
    match sort {
        SortMode::Character => {}
        SortMode::Name => visible.sort_by_key(|a| a.name.to_lowercase()),
        SortMode::Swapvar => visible.sort_by(|a, b| {
            a.swapvar_id
                .unwrap_or(u32::MAX)
                .cmp(&b.swapvar_id.unwrap_or(u32::MAX))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }),
    }
    visible
}

pub fn new_mod_counts(mods: &[ModInfo], new_ids: &HashSet<String>) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for item in mods.iter().filter(|item| new_ids.contains(&item.id)) {
        *counts
            .entry(item.character.to_ascii_lowercase())
            .or_insert(0) += 1;
    }
    counts
}

pub fn source_label(host_url: &str) -> String {
    if host_url.to_lowercase().contains("gamebanana.com") {
        return "GameBanana".to_string();
    }
    url::Url::parse(host_url)
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|host| host.trim_start_matches("www.").to_string())
        })
        .unwrap_or_else(|| "外链来源".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(name: &str, file_name: &str) -> CharacterInfo {
        CharacterInfo {
            name: name.to_string(),
            file_name: file_name.to_string(),
            key: None,
            back: None,
        }
    }

    fn label(name: &str, cn_name: &str) -> CharacterLabel {
        CharacterLabel {
            name: name.to_string(),
            cn_name: cn_name.to_string(),
            avatar: String::new(),
        }
    }

    fn model(
        id: &str,
        name: &str,
        character: &str,
        enabled: bool,
        swapvar_id: Option<u32>,
    ) -> ModInfo {
        ModInfo {
            framework: None,
            id: id.to_string(),
            name: name.to_string(),
            character: character.to_string(),
            source: String::new(),
            enabled,
            swapvar_id,
            host_url: None,
            has_cover: false,
        }
    }

    #[test]
    fn labels_prefer_chinese_names_and_map_other() {
        let labels = vec![label("EllenJoe", "艾莲")];
        assert_eq!(label_for("EllenJoe", &labels), "艾莲");
        assert_eq!(label_for("other", &labels), "未分类");
        assert_eq!(label_for("Unknown", &labels), "Unknown");
    }

    #[test]
    fn categories_put_unknown_and_other_last() {
        let characters = vec![character("EllenJoe", "MasterEllenJoe.ini")];
        let mods = vec![
            model("DemoMod", "Demo", "Other", false, None),
            model("Lily/Mod", "Lily", "Lily", true, Some(1)),
            model("EllenJoe/Mod", "Ellen", "EllenJoe", true, Some(2)),
        ];
        let labels = vec![label("EllenJoe", "艾莲"), label("Lily", "莉莉")];
        let entries = category_entries(&characters, &mods, &labels);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, vec!["EllenJoe", "Lily", "Other"]);
        assert!(entries[0].master);
        assert_eq!(entries[2].mod_count, 1);
    }

    #[test]
    fn filters_by_category_view_and_search() {
        let mods = vec![
            model("EllenJoe/A", "Alpha", "EllenJoe", true, Some(4)),
            model("EllenJoe/B", "Beta", "EllenJoe", false, Some(2)),
            model("Other/C", "Gamma", "Other", true, None),
        ];
        let labels = vec![label("EllenJoe", "艾莲")];

        let visible = visible_mods(
            &mods,
            Some("ellenjoe"),
            LibraryView::All,
            SortMode::Swapvar,
            "",
            &labels,
        );
        let ids: Vec<&str> = visible.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["EllenJoe/B", "EllenJoe/A"]);

        let visible = visible_mods(
            &mods,
            None,
            LibraryView::Enabled,
            SortMode::Name,
            "gamma",
            &labels,
        );
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "Other/C");

        let visible = visible_mods(
            &mods,
            None,
            LibraryView::Other,
            SortMode::Character,
            "",
            &labels,
        );
        assert_eq!(visible.len(), 1);

        let visible = visible_mods(
            &mods,
            None,
            LibraryView::All,
            SortMode::Character,
            "艾莲",
            &labels,
        );
        assert_eq!(visible.len(), 2);
    }

    #[test]
    fn missing_cover_filter_combines_with_numeric_search() {
        let mut covered = model("one", "Alpha", "Belle", true, Some(731));
        covered.has_cover = true;
        let mods = vec![
            covered,
            model("two", "Beta", "Belle", false, Some(731)),
            model("three", "Gamma", "Belle", false, Some(732)),
        ];
        let visible = visible_mods(
            &mods,
            Some("belle"),
            LibraryView::MissingCover,
            SortMode::Name,
            "731",
            &[],
        );
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "two");
    }

    #[test]
    fn new_counts_group_by_category() {
        let mods = vec![
            model("a", "A", "EllenJoe", true, None),
            model("b", "B", "EllenJoe", true, None),
            model("c", "C", "Other", true, None),
        ];
        let new_ids: HashSet<String> = ["a", "c"].into_iter().map(str::to_string).collect();
        let counts = new_mod_counts(&mods, &new_ids);
        assert_eq!(counts.get("ellenjoe"), Some(&1));
        assert_eq!(counts.get("other"), Some(&1));
    }
}
