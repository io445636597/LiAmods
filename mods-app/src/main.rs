#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod characters;
mod game_launch;
mod ui;
mod xxmi;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, WindowBounds, WindowOptions, px, size};
use std::ffi::OsString;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupLaunch {
    Current,
    Game(&'static str),
}

fn parse_startup_launch(
    args: impl IntoIterator<Item = OsString>,
) -> Result<Option<StartupLaunch>, String> {
    let mut args = args.into_iter().peekable();
    let mut launch = None;
    while let Some(argument) = args.next() {
        let Some(argument) = argument.to_str() else {
            continue;
        };
        let target = if argument == "--launch-game" {
            if args
                .peek()
                .is_some_and(|next| !next.to_string_lossy().starts_with('-'))
            {
                args.next()
            } else {
                None
            }
        } else if let Some(target) = argument.strip_prefix("--launch-game=") {
            Some(target.into())
        } else {
            continue;
        };
        if launch.is_some() {
            return Err("只能指定一次 --launch-game".to_string());
        }
        launch = Some(match target {
            None => StartupLaunch::Current,
            Some(target) => {
                let ids = xxmi::importer_ids();
                let target = target.to_string_lossy();
                let id = ids
                    .iter()
                    .find(|id| id.eq_ignore_ascii_case(&target))
                    .ok_or_else(|| {
                        format!("无效的游戏 ID「{target}」，可用 ID：{}", ids.join("、"))
                    })?;
                StartupLaunch::Game(id)
            }
        });
    }
    Ok(launch)
}

fn main() {
    let startup_launch = parse_startup_launch(std::env::args_os().skip(1));
    let backend = match backend::Backend::initialize() {
        Ok(backend) => Arc::new(backend),
        Err(error) => {
            eprintln!("无法初始化 LiAmods：{error}");
            return;
        }
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            gpui_kit::base::set_reduce_motion_preference(
                gpui_kit::base::ReduceMotionPreference::Allow,
                cx,
            );
            let bounds = Bounds::centered(None, size(px(1720.0), px(900.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some("LiAmods".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(1024.0), px(680.0))),
                    window_background: gpui_kit::WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(|cx| ui::AppView::new(backend.clone(), window, cx));
                    view.update(cx, |view, cx| view.start(startup_launch, cx));
                    view
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_launch_supports_current_and_explicit_games() {
        assert_eq!(parse_startup_launch([]), Ok(None));
        assert_eq!(
            parse_startup_launch(["--launch-game".into()]),
            Ok(Some(StartupLaunch::Current))
        );
        assert_eq!(
            parse_startup_launch(["--launch-game".into(), "zzmi".into()]),
            Ok(Some(StartupLaunch::Game("ZZMI")))
        );
        assert_eq!(
            parse_startup_launch(["--launch-game=EFMI".into()]),
            Ok(Some(StartupLaunch::Game("EFMI")))
        );
    }

    #[test]
    fn startup_launch_rejects_invalid_or_duplicate_targets() {
        assert!(parse_startup_launch(["--launch-game=other".into()]).is_err());
        assert!(parse_startup_launch(["--launch-game=".into()]).is_err());
        assert!(
            parse_startup_launch(["--launch-game".into(), "--launch-game=WWMI".into()]).is_err()
        );
    }
}
