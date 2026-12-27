use super::*;
use gpui_kit::{Image, ImageFormat, ObjectFit};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/avatars.rs"));
static AVATARS: LazyLock<HashMap<&str, Arc<Image>>> = LazyLock::new(|| {
    FILES
        .iter()
        .map(|&(key, bytes)| {
            (
                key,
                Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec())),
            )
        })
        .collect()
});

fn avatar_key(game: &str, name: &str) -> String {
    format!("{game}/{}", crate::characters::canonical_name(name)).to_ascii_lowercase()
}

impl AppView {
    pub(super) fn character_avatar(&self, name: &str, display: &str, selected: bool) -> Div {
        let game = self
            .games
            .iter()
            .find(|game| game.active)
            .map_or("zzmi", |game| game.id.as_str());
        let size = px(26.);
        let circle = div()
            .flex_none()
            .size(size)
            .rounded_full()
            .bg(rgb(self.border()));
        if let Some(image) = AVATARS.get(avatar_key(game, name).as_str()) {
            return circle.child(
                img(image.clone())
                    .size(size)
                    .rounded_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        circle
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .bg(rgb(if selected {
                app::ACCENT_COLOR
            } else {
                self.border()
            }))
            .text_color(rgb(if selected { 0xffffff } else { self.text() }))
            .child(display.chars().take(1).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_characters_have_avatars() {
        for &(key, bytes) in FILES {
            image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
                .unwrap_or_else(|err| panic!("{key} {err}"));
        }
        for game in ["ZZMI", "GIMI", "SRMI", "WWMI", "EFMI", "HIMI"] {
            for character in crate::characters::offline_snapshot(game) {
                let key = avatar_key(game, &character.name);
                assert!(AVATARS.contains_key(key.as_str()), "{key}");
            }
        }
    }
}
