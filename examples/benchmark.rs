//! Measures how fast the game is drawn:
//!
//!     cargo run --example benchmark -- [1920x1080 | fullscreen] [night] [vsync]

use bevy::{
    prelude::*,
    window::{PresentMode, PrimaryWindow, WindowMode},
};
use vpb::{
    Screen,
    game::{Round, view::Quality},
    settings::Settings,
};

/// Enough to find a good resolution.
const WARM_UP: f32 = 7.5;
const SECONDS: f32 = 4.0;

fn main() -> AppExit {
    let mut settings = Settings::default();
    let mut size = UVec2::new(1280, 720);
    let mut full_screen = false;
    for argument in std::env::args().skip(1) {
        if argument == "night" {
            settings.night = true;
        } else if argument == "fullscreen" {
            full_screen = true;
        } else if let Some((width, height)) = argument.split_once('x') {
            size.x = width.parse().expect("a width");
            size.y = height.parse().expect("a height");
        }
    }
    let mut app = vpb::app();
    // Not the choices of whoever plays on this computer.
    app.insert_resource(Round::new(settings, None));
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    let mut window = windows.single_mut(app.world_mut()).expect("a window");
    if !std::env::args().any(|argument| argument == "vsync") {
        window.present_mode = PresentMode::AutoNoVsync;
    }
    if full_screen {
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
    } else {
        window.resolution.set_scale_factor_override(Some(1.0));
        window.resolution.set(size.x as f32, size.y as f32);
    }
    app.add_systems(Startup, |mut next: ResMut<NextState<Screen>>| {
        next.set(Screen::NewDay);
    })
    .add_systems(Update, measure);
    app.run()
}

fn measure(
    time: Res<Time<Real>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut round: ResMut<Round>,
    quality: Res<Quality>,
    mut seconds: Local<f32>,
    mut frames: Local<Vec<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    round.lives = 4;
    *seconds += time.delta_secs();
    if *seconds < WARM_UP {
        return;
    }
    frames.push(time.delta_secs());
    if *seconds > WARM_UP + SECONDS {
        frames.sort_by(f32::total_cmp);
        let average = frames.iter().sum::<f32>() / frames.len() as f32;
        let slow = frames[frames.len() * 95 / 100];
        info!(
            "{}x{}, street drawn {} high: {:.0} frames per second, {:.1} ms each, 95 % within {:.1} ms",
            window.physical_width(),
            window.physical_height(),
            quality.height(),
            1.0 / average,
            average * 1000.0,
            slow * 1000.0
        );
        exit.write(AppExit::Success);
    }
}
