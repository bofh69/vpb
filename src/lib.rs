//! Virtual Paper Boy: deliver newspapers by pedalling a smart trainer.

pub mod controls;
pub mod credits;
pub mod game;
pub mod menu;
pub mod opening;
pub mod sensors;
pub mod settings;

use bevy::{asset::AssetPlugin, prelude::*, window::WindowResolution};

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Menu,
    Devices,
    /// Choosing a workout.
    Workout,
    Credits,
    /// Builds the street, then goes straight on to `Riding`.
    NewDay,
    Riding,
    Paused,
    Summary,
}

pub fn app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Virtual Paper Boy".into(),
                    resolution: WindowResolution::new(1280, 720),
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: asset_folder(),
                ..default()
            }),
    )
    .init_state::<Screen>()
    .add_plugins((
        controls::plugin,
        sensors::plugin,
        game::plugin,
        menu::plugin,
    ));
    app
}

/// The assets are next to the program when it is installed, and in the source
/// tree when it is run with cargo.
fn asset_folder() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.join("assets")))
        .filter(|folder| folder.is_dir())
        .map_or_else(
            || concat!(env!("CARGO_MANIFEST_DIR"), "/assets").to_owned(),
            |folder| folder.to_string_lossy().into_owned(),
        )
}
