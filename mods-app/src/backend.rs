use crate::{characters, game_launch, xxmi};
use mods_core::{CharacterInfo, CoverImage, ModInfo, Profile};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const CHARACTER_FAIL_COOLDOWN: Duration = Duration::from_secs(60);
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn err_str(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn write_lock() -> MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

struct State {
    game_profiles: HashMap<String, Profile>,
    profile: Option<Profile>,
    exclusive_character_mods: bool,
    config_error: Option<String>,
    character_caches: HashMap<String, Vec<characters::WikiCharacter>>,
    character_failed_at: HashMap<String, Instant>,
}

pub struct Backend {
    config_path: PathBuf,
    profiles_path: PathBuf,
    exclusivity_path: PathBuf,
    character_cache_dir: PathBuf,
    wiki_cache_path: PathBuf,
    state: Mutex<State>,
}

impl Backend {
    pub fn initialize() -> Result<Self, String> {
        let app_data = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| {
                "无法定位当前用户的 AppData\u{5e94}\u{7528}\u{914d}\u{7f6e}\u{76ee}\u{5f55}"
                    .to_string()
            })?
            .join("com.modsmanager.demo");
        std::fs::create_dir_all(&app_data).map_err(err_str)?;

        let config_path = app_data.join("config.json");
        let profiles_path = app_data.join("game_profiles.json");
        let exclusivity_path = app_data.join("mod_exclusivity.json");
        let wiki_cache_path = app_data.join("wiki_cache.json");
        let character_cache_dir = app_data.join("characters");
        std::fs::create_dir_all(&character_cache_dir).map_err(err_str)?;

        let (mut profile, config_error) = match mods_core::load_profile(&config_path) {
            Ok(profile) => (profile, None),
            Err(error) => (
                None,
                Some(format!("配置文件读取失败，请检查或重新保存配置：{error}")),
            ),
        };
        let mut game_profiles: HashMap<String, Profile> = std::fs::read_to_string(&profiles_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if let Some(profile) = &profile
            && let Some(importer) = xxmi::importer_id(profile)
        {
            game_profiles.insert(importer, profile.clone());
        }
        let legacy_exclusivity = || {
            profile
                .iter()
                .chain(game_profiles.values())
                .any(|profile| profile.is_endfield() && profile.exclusive_character_mods)
        };
        let exclusive_character_mods = match std::fs::read_to_string(&exclusivity_path) {
            Ok(value) => serde_json::from_str(&value).unwrap_or_else(|error| {
                eprintln!("[mod-exclusivity] {error}");
                legacy_exclusivity()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => legacy_exclusivity(),
            Err(error) => {
                eprintln!("[mod-exclusivity] {error}");
                legacy_exclusivity()
            }
        };
        if let Some(profile) = &mut profile {
            profile.exclusive_character_mods = exclusive_character_mods;
        }

        let mut character_caches = HashMap::new();
        for id in xxmi::importer_ids() {
            let cache_file = if id.eq_ignore_ascii_case("ZZMI") {
                wiki_cache_path.clone()
            } else {
                character_cache_dir.join(format!("{id}.json"))
            };
            character_caches.insert(id.to_string(), characters::load_initial(id, &cache_file));
        }

        if let Some(profile) = &profile {
            if !profile.mods_dir.as_os_str().is_empty()
                && !profile.library_dir.as_os_str().is_empty()
                && let Err(error) = mods_core::migrate_legacy_links(profile)
            {
                eprintln!("[managed-links] {error}");
            }
            let importer = Self::character_importer(profile);
            let names: Vec<String> = character_caches
                .get(&importer)
                .into_iter()
                .flatten()
                .map(|character| character.name.clone())
                .collect();
            if !profile.library_dir.as_os_str().is_empty()
                && let Err(error) = mods_core::reclassify_library(profile, &names)
            {
                eprintln!("[reclassify] {error}");
            }
            if let Err(error) = mods_core::sync_active_mods(profile) {
                eprintln!("[active-mods] {error}");
            }
            if !profile.mods_dir.as_os_str().is_empty()
                && let Err(error) = mods_core::sync_master_guards(&profile.mods_dir)
            {
                eprintln!("[master-guard] {error}");
            }
        }

        Ok(Self {
            config_path,
            profiles_path,
            exclusivity_path,
            character_cache_dir,
            wiki_cache_path,
            state: Mutex::new(State {
                game_profiles,
                profile,
                exclusive_character_mods,
                config_error,
                character_caches,
                character_failed_at: HashMap::new(),
            }),
        })
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, State>, String> {
        self.state.lock().map_err(err_str)
    }

    fn current_profile(&self) -> Result<Profile, String> {
        let state = self.lock_state()?;
        state
            .profile
            .clone()
            .ok_or_else(|| "尚未配置 profile，请先填写并保存配置".to_string())
    }

    fn character_importer(profile: &Profile) -> String {
        if profile.is_endfield() {
            "EFMI".to_string()
        } else {
            xxmi::importer_id(profile).unwrap_or_else(|| "ZZMI".to_string())
        }
    }

    pub fn get_profile(&self) -> Result<Option<Profile>, String> {
        let state = self.lock_state()?;
        if let Some(error) = state.config_error.clone() {
            return Err(error);
        }
        Ok(state.profile.clone())
    }

    pub fn list_games(&self) -> Result<Vec<xxmi::GameImporter>, String> {
        let state = self.lock_state()?;
        let configured: Vec<String> = state.game_profiles.keys().cloned().collect();
        let active = state.profile.as_ref().and_then(xxmi::importer_id);
        let root = xxmi::root_for_profile(state.profile.as_ref());
        Ok(xxmi::discover(
            root.as_deref(),
            &configured,
            active.as_deref(),
        ))
    }

    fn persist_game_profiles(&self, profiles: &HashMap<String, Profile>) -> Result<(), String> {
        let json = serde_json::to_string_pretty(profiles).map_err(err_str)?;
        mods_core::atomic_write(&self.profiles_path, &json).map_err(err_str)
    }

    pub fn switch_game(&self, importer: &str) -> Result<Option<Profile>, String> {
        if !xxmi::is_supported(importer) {
            return Err(format!("不支持的 XXMI 导入器：{importer}"));
        }
        let current = self.lock_state()?.profile.clone();
        let root = xxmi::root_for_profile(current.as_ref())
            .ok_or_else(|| "找不到 XXMI 安装目录，请检查注册表 Path".to_string())?;
        if !root.join(importer).is_dir() {
            return Err(format!(
                "找不到 XXMI 游戏目录：{}",
                root.join(importer).display()
            ));
        }

        let _guard = write_lock();
        let mut state = self.lock_state()?;
        let Some(mut profile) = state
            .game_profiles
            .get(&importer.to_ascii_uppercase())
            .cloned()
        else {
            return Ok(None);
        };

        profile.exclusive_character_mods = state.exclusive_character_mods;
        mods_core::sync_active_mods(&profile).map_err(err_str)?;
        let profiles = state.game_profiles.clone();
        self.persist_game_profiles(&profiles)?;
        mods_core::save_profile(&self.config_path, &profile).map_err(err_str)?;
        state.profile = Some(profile.clone());
        state.config_error = None;
        Ok(Some(profile))
    }

    pub fn save_profile(&self, profile: Profile) -> Result<Profile, String> {
        let _guard = write_lock();
        let mut state = self.lock_state()?;
        let mut profile = profile.normalized();
        profile.exclusive_character_mods = state.exclusive_character_mods;
        mods_core::save_profile(&self.config_path, &profile).map_err(err_str)?;
        mods_core::apply_global_forward_key(&profile.mods_dir, &profile.forward_key)
            .map_err(err_str)?;
        mods_core::sync_active_mods(&profile).map_err(err_str)?;
        if let Some(importer) = xxmi::importer_id(&profile) {
            let mut profiles = state.game_profiles.clone();
            profiles.insert(importer, profile.clone());
            self.persist_game_profiles(&profiles)?;
            state.game_profiles = profiles;
        }
        state.profile = Some(profile.clone());
        state.config_error = None;
        Ok(profile)
    }

    pub fn set_mod_exclusivity(&self, enabled: bool) -> Result<Profile, String> {
        let _guard = write_lock();
        let mut state = self.lock_state()?;
        let previous = state
            .profile
            .clone()
            .ok_or_else(|| "请先保存游戏配置".to_string())?;
        let mut profile = previous.clone();
        profile.exclusive_character_mods = enabled;
        let disabled = if enabled {
            mods_core::sync_active_mods(&profile).map_err(err_str)?
        } else {
            Vec::new()
        };
        if let Err(error) = mods_core::atomic_write(
            &self.exclusivity_path,
            if enabled { "true" } else { "false" },
        ) {
            for id in disabled {
                if let Err(restore_error) = mods_core::enable_mod(&previous, &id) {
                    eprintln!("[mod-exclusivity] {restore_error}");
                }
            }
            return Err(err_str(error));
        }
        state.exclusive_character_mods = enabled;
        state.profile = Some(profile.clone());
        Ok(profile)
    }

    pub fn list_characters(&self) -> Result<Vec<CharacterInfo>, String> {
        let profile = self.current_profile()?;
        Self::characters_for_profile(&profile)
    }

    fn characters_for_profile(profile: &Profile) -> Result<Vec<CharacterInfo>, String> {
        mods_core::scan_characters(&profile.mods_dir).map_err(err_str)
    }

    pub fn create_character(&self, name: &str) -> Result<CharacterInfo, String> {
        let _guard = write_lock();
        let profile = self.current_profile()?;
        mods_core::create_character(&profile.mods_dir, name, &profile.forward_key).map_err(err_str)
    }

    pub fn delete_character(&self, name: &str) -> Result<(), String> {
        let _guard = write_lock();
        let profile = self.current_profile()?;
        mods_core::delete_character(&profile.mods_dir, name).map_err(err_str)
    }

    pub fn list_mods(&self) -> Result<Vec<ModInfo>, String> {
        let profile = self.current_profile()?;
        mods_core::scan_mods(&profile).map_err(err_str)
    }

    pub fn import_dropped_mods(
        &self,
        profile: &Profile,
        paths: Vec<PathBuf>,
        character: &str,
    ) -> (usize, Vec<String>, Result<Vec<ModInfo>, String>) {
        let _guard = write_lock();
        let imported_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();
        let mut count = 0;
        let mut errors = Vec::new();
        for path in paths {
            match mods_core::import::import_dropped_mod(profile, &path, character, &imported_at) {
                Ok(mods) => count += mods.len(),
                Err(error) => errors.push(format!(
                    "{}：{error}",
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                )),
            }
        }
        (
            count,
            errors,
            mods_core::scan_mods(profile).map_err(err_str),
        )
    }

    pub fn enable_mod(&self, id: &str) -> Result<(), String> {
        let _guard = write_lock();
        let profile = self.current_profile()?;
        mods_core::enable_mod(&profile, id).map_err(err_str)
    }

    pub fn disable_mod(&self, id: &str) -> Result<(), String> {
        let _guard = write_lock();
        let profile = self.current_profile()?;
        mods_core::disable_mod(&profile, id).map_err(err_str)
    }

    pub fn launch_game(&self) -> Result<(), String> {
        let profile = self.current_profile()?;
        Self::launch_profile(&profile)
    }

    pub fn launch_game_by_id(&self, importer: &str) -> Result<(), String> {
        let profile = self
            .lock_state()?
            .game_profiles
            .get(importer)
            .cloned()
            .ok_or_else(|| format!("尚未配置 {importer}，请先在管理器中保存该游戏的配置"))?;
        Self::launch_profile(&profile).map_err(|error| format!("{importer}：{error}"))
    }

    fn launch_profile(profile: &Profile) -> Result<(), String> {
        let spec = mods_core::resolve_game_launch(profile).map_err(err_str)?;
        game_launch::spawn_game(&spec)
    }

    pub fn open_mod_folder(&self, id: &str) -> Result<(), String> {
        let profile = self.current_profile()?;
        let path = mods_core::resolve_mod_dir(&profile, id).map_err(err_str)?;
        #[cfg(windows)]
        {
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::UI::Shell::ShellExecuteW;
            use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            if !path.is_dir() {
                return Err(format!("Mod 文件夹不存在：{}", path.display()));
            }
            let path = std::fs::canonicalize(&path).map_err(err_str)?;
            let verb: Vec<u16> = OsStr::new("open")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let file: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let result = unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    verb.as_ptr(),
                    file.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                )
            } as isize;
            if result > 32 {
                Ok(())
            } else {
                Err(format!(
                    "打开 Mod 文件夹失败（ShellExecute 错误码 {result}）：{}",
                    path.display()
                ))
            }
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            Err("打开 Mod 文件夹仅支持 Windows".to_string())
        }
    }

    pub fn delete_mod(&self, id: &str) -> Result<String, String> {
        let profile = self.current_profile()?;
        let _guard = write_lock();
        mods_core::delete_mod(&profile, id).map_err(err_str)
    }

    pub fn get_mod_cover(&self, id: &str) -> Result<Option<CoverImage>, String> {
        let profile = self.current_profile()?;
        mods_core::read_mod_cover(&profile, id).map_err(err_str)
    }

    pub fn import_mod_cover_from_clipboard(&self, id: &str) -> Result<CoverImage, String> {
        let png = clipboard_image_to_png()?;
        let profile = self.current_profile()?;
        let _guard = write_lock();
        mods_core::save_mod_cover(&profile, id, &png).map_err(err_str)?;
        mods_core::read_mod_cover(&profile, id)
            .map_err(err_str)?
            .ok_or_else(|| "封面保存后读取失败".to_string())
    }

    fn active_game_id(&self) -> Result<String, String> {
        Ok(self
            .lock_state()?
            .profile
            .as_ref()
            .map(Self::character_importer)
            .unwrap_or_else(|| "ZZMI".to_string()))
    }

    fn character_cache_path(&self, importer: &str) -> PathBuf {
        if importer.eq_ignore_ascii_case("ZZMI") {
            self.wiki_cache_path.clone()
        } else {
            self.character_cache_dir
                .join(format!("{}.json", importer.to_ascii_uppercase()))
        }
    }

    fn current_characters_for(
        &self,
        importer: &str,
    ) -> Result<Vec<characters::WikiCharacter>, String> {
        let state = self.lock_state()?;
        Ok(state
            .character_caches
            .get(&importer.to_ascii_uppercase())
            .or_else(|| state.character_caches.get(importer))
            .cloned()
            .unwrap_or_else(|| characters::offline_snapshot(importer)))
    }

    pub fn list_character_labels(&self) -> Result<Vec<characters::CharacterLabel>, String> {
        let importer = self.active_game_id()?;
        Ok(self
            .current_characters_for(&importer)?
            .into_iter()
            .map(|character| characters::CharacterLabel {
                cn_name: if character.cn_name.trim().is_empty() {
                    character.name.clone()
                } else {
                    character.cn_name
                },
                name: character.name,
                avatar: character.avatar,
            })
            .collect())
    }

    async fn refresh_character_cache(
        &self,
        importer: &str,
    ) -> Result<Vec<characters::WikiCharacter>, String> {
        let key = importer.to_ascii_uppercase();
        {
            let state = self.lock_state()?;
            if state
                .character_failed_at
                .get(&key)
                .is_some_and(|failed| failed.elapsed() < CHARACTER_FAIL_COOLDOWN)
            {
                let label = xxmi::game_name(&key).unwrap_or(&key);
                return Err(format!("{label}角色列表暂时被限流，请稍后再试"));
            }
        }

        match characters::fetch_for_game(&key).await {
            Ok(list) => {
                let list = characters::normalize(&key, list);
                {
                    let mut state = self.lock_state()?;
                    state.character_caches.insert(key.clone(), list.clone());
                    state.character_failed_at.remove(&key);
                }
                let cache_path = self.character_cache_path(&key);
                if let Some(parent) = cache_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(json) = serde_json::to_string_pretty(&list)
                    && let Err(error) = mods_core::atomic_write(&cache_path, &json)
                {
                    eprintln!("[character-cache] 写入失败：{error}");
                }
                Ok(list)
            }
            Err(error) => {
                self.lock_state()?
                    .character_failed_at
                    .insert(key, Instant::now());
                Err(error)
            }
        }
    }

    pub async fn list_pending_characters(
        &self,
        refresh: bool,
    ) -> Result<Vec<characters::WikiCharacter>, String> {
        let mut profile = self.current_profile()?;
        let importer = Self::character_importer(&profile);
        let all = if refresh {
            let list = self.refresh_character_cache(&importer).await?;
            let names: Vec<String> = list
                .iter()
                .map(|character| character.name.clone())
                .collect();
            let _guard = write_lock();
            profile.exclusive_character_mods = self.lock_state()?.exclusive_character_mods;
            if let Err(error) = mods_core::reclassify_library(&profile, &names) {
                eprintln!("[reclassify] {error}");
            }
            list
        } else {
            self.current_characters_for(&importer)?
        };
        let existing: HashSet<String> = Self::characters_for_profile(&profile)?
            .into_iter()
            .map(|character| character.name.to_lowercase())
            .collect();
        Ok(all
            .into_iter()
            .filter(|character| !existing.contains(&character.name.to_lowercase()))
            .collect())
    }
}

fn clipboard_image_to_png() -> Result<Vec<u8>, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|error| format!("无法访问剪切板：{error}"))?;
    let image = clipboard
        .get_image()
        .map_err(|_| "剪切板里没有图片，请先截图或复制图片".to_string())?;
    let width = u32::try_from(image.width).map_err(err_str)?;
    let height = u32::try_from(image.height).map_err(err_str)?;
    let expected = image
        .width
        .checked_mul(image.height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "剪切板图片尺寸过大".to_string())?;
    if image.bytes.len() != expected {
        return Err("剪切板图片数据格式异常".to_string());
    }
    let rgba = image::RgbaImage::from_raw(width, height, image.bytes.into_owned())
        .ok_or_else(|| "剪切板图片数据格式异常".to_string())?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(err_str)?;
    Ok(cursor.into_inner())
}
