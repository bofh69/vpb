//! Draws the street in a resolution that the computer can keep up with. It is
//! scaled up to the window, while texts are always drawn sharp on top.

use bevy::{
    camera::RenderTarget, prelude::*, render::render_resource::TextureFormat, window::PrimaryWindow,
};

/// The heights to choose between, in pixels, below that of the window.
const HEIGHTS: [u32; 5] = [720, 900, 1080, 1440, 2160];
/// Where to begin, if the window is that high.
const FIRST: u32 = 1080;
/// Longer frames than this are too slow, in seconds. It is a bit more than at
/// 60 frames per second.
const SLOW: f32 = 0.0185;
/// How long to look at the frames before deciding, in seconds.
const LOOK: f32 = 1.5;
/// How long to wait after a change, while everything is set up again.
const SETTLE: f32 = 0.5;
/// How long it must go well before more is tried.
const PATIENCE: f32 = 15.0;

/// Finds the highest resolution that is quick enough.
#[derive(Resource, Debug, Default)]
pub struct Quality {
    window: u32,
    heights: Vec<u32>,
    level: usize,
    frames: Vec<f32>,
    seconds: f32,
    /// Where it was when it became slow, and how slow it was.
    before: Option<(usize, f32)>,
    /// It is not the number of pixels that makes it slow.
    hopeless: bool,
    /// A higher resolution was just chosen.
    trying: bool,
    calm: f32,
    patience: f32,
}

impl Quality {
    fn new(window: u32) -> Self {
        let mut heights: Vec<u32> = HEIGHTS.into_iter().filter(|h| *h < window).collect();
        if heights.len() < HEIGHTS.len() {
            heights.push(window);
        }
        let level = heights.iter().rposition(|h| *h <= FIRST).unwrap_or(0);
        Self {
            window,
            heights,
            level,
            patience: PATIENCE,
            ..default()
        }
    }

    pub fn height(&self) -> u32 {
        self.heights.get(self.level).copied().unwrap_or(FIRST)
    }

    fn change(&mut self, level: usize) {
        self.level = level;
        self.calm = 0.0;
        self.seconds = -SETTLE;
    }

    fn frame(&mut self, seconds: f32) {
        self.seconds += seconds;
        if self.seconds < 0.0 || self.hopeless {
            return;
        }
        self.frames.push(seconds);
        if self.seconds < LOOK {
            return;
        }
        // Single slow frames, as when something is loaded, do not matter.
        self.frames.sort_by(f32::total_cmp);
        let usual = self.frames[self.frames.len() / 2];
        self.frames.clear();
        self.seconds = 0.0;

        let tried = std::mem::take(&mut self.trying);
        if usual <= SLOW {
            self.before = None;
            self.calm += LOOK;
            if self.calm >= self.patience && self.level + 1 < self.heights.len() {
                self.trying = true;
                self.change(self.level + 1);
            }
            return;
        }
        if tried {
            self.patience *= 4.0;
        }
        if self.level > 0 {
            self.before.get_or_insert((self.level, usual));
            self.change(self.level - 1);
        } else if let Some((level, slow)) = self.before.take()
            && usual > slow * 0.9
        {
            // Such as on a screen that only shows 30 frames per second.
            self.hopeless = true;
            self.change(level);
        }
    }
}

/// Shows what the camera sees.
#[derive(Component)]
pub struct Picture;

pub fn begin(mut commands: Commands) {
    commands.spawn((Camera2d, IsDefaultUiCamera, Msaa::Off));
    commands.spawn((
        Picture,
        ImageNode::default(),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(-1),
    ));
}

pub fn adapt(
    mut commands: Commands,
    time: Res<Time<Real>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut quality: ResMut<Quality>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<Entity, With<Camera3d>>,
    mut picture: Single<&mut ImageNode, With<Picture>>,
    mut shown: Local<UVec2>,
) {
    let size = window.physical_size();
    if size.x == 0 || size.y == 0 {
        return;
    }
    if quality.window != size.y {
        *quality = Quality::new(size.y);
    } else if window.focused {
        // Windows in the background may be drawn more seldom.
        quality.frame(time.delta_secs());
    }
    let height = quality.height();
    let width = (size.x as f32 * height as f32 / size.y as f32).round() as u32;
    let wanted = UVec2::new(width.max(1), height);
    if *shown != wanted {
        *shown = wanted;
        let image =
            Image::new_target_texture(wanted.x, wanted.y, TextureFormat::Rgba8UnormSrgb, None);
        let image = images.add(image);
        commands
            .entity(*camera)
            .insert(RenderTarget::Image(image.clone().into()));
        picture.image = image;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws for a while on a computer that needs `cost` seconds per million
    /// lines squared, on a screen with a fixed rate.
    fn draw(quality: &mut Quality, cost: f32, rate: f32, seconds: f32) {
        let mut passed = 0.0;
        while passed < seconds {
            let height = quality.height() as f32 / 1000.0;
            let frame = ((cost * height * height * rate).ceil() / rate).max(1.0 / rate);
            quality.frame(frame);
            passed += frame;
        }
    }

    #[test]
    fn slow_computers_get_fewer_pixels() {
        let mut quality = Quality::new(2160);
        assert_eq!(quality.height(), 1080);
        draw(&mut quality, 0.019, 60.0, 30.0);
        assert_eq!(quality.height(), 900);
        // It does not keep trying what was too slow.
        let mut higher = 0.0;
        for _ in 0..6000 {
            draw(&mut quality, 0.019, 60.0, 0.1);
            higher += if quality.height() > 900 { 0.1 } else { 0.0 };
        }
        assert!(higher < 15.0, "{higher}");
    }

    #[test]
    fn fast_computers_get_them_all() {
        let mut quality = Quality::new(2160);
        draw(&mut quality, 0.001, 60.0, 60.0);
        assert_eq!(quality.height(), 2160);
    }

    #[test]
    fn fewer_pixels_do_not_help_a_slow_screen() {
        let mut quality = Quality::new(2160);
        draw(&mut quality, 0.001, 30.0, 60.0);
        assert_eq!(quality.height(), 1080);
    }

    #[test]
    fn small_windows_are_drawn_as_they_are() {
        for height in [400, 720, 800, 1080] {
            assert_eq!(Quality::new(height).height(), height);
        }
        assert_eq!(Quality::new(4320).height(), 1080);
    }
}
