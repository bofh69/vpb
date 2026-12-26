//! What is seen first: a dot on a black screen that grows to a line, which then
//! parts and lets the menu out, to a rising note.

use std::{f32::consts::TAU, num::NonZero, time::Duration};

use bevy::{
    audio::{AddAudioSource, ChannelCount, Decodable, Sample, SampleRate, Source},
    prelude::*,
    window::{CursorOptions, PrimaryWindow, WindowMode},
};

use crate::controls::{self, Controls};

/// How long the screen is black, in seconds.
const BLACK: f32 = 2.0;
/// How long the dot takes to become a line, and the line to reach the edges.
const GROW: f32 = 1.0;
const PART: f32 = 1.0;
/// The size of the dot and the thickness of the line, in percent of the
/// screen's height.
const DOT: f32 = 0.8;

/// How much the note rises from, in Hz, and how many octaves.
const DEEP: f32 = 55.0;
const OCTAVES: f32 = 2.0;
const VOLUME: f32 = 0.4;
const RATE: u32 = 48_000;

/// Exists until the menu is all there.
#[derive(Resource, Debug, Default)]
pub struct Opening {
    pub seconds: f32,
}

/// Also hides everything behind it from the mouse.
#[derive(Component)]
struct Curtain;

#[derive(Component, Clone, Copy)]
enum Half {
    Upper,
    Lower,
}

#[derive(Component)]
struct Line;

pub fn plugin(app: &mut App) {
    app.add_audio_source::<Note>()
        .init_resource::<Opening>()
        .add_systems(Startup, close)
        .add_systems(
            PreUpdate,
            ignore
                .after(controls::read)
                .run_if(resource_exists::<Opening>),
        )
        .add_systems(Update, play.run_if(resource_exists::<Opening>));
}

/// Fills the whole screen from the start.
pub fn full_screen(app: &mut App) {
    let world = app.world_mut();
    let mut windows = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    for mut window in windows.iter_mut(world) {
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
    }
}

/// How far the line has grown, how far it has parted.
fn progress(seconds: f32) -> (f32, f32) {
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    (smooth(seconds / GROW), smooth((seconds - GROW) / PART))
}

fn close(mut commands: Commands, cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
    for mut cursor in cursor {
        cursor.visible = false;
    }
    let absolute = || Node {
        position_type: PositionType::Absolute,
        ..default()
    };
    commands
        .spawn((
            Curtain,
            Node {
                width: percent(100),
                height: percent(100),
                ..absolute()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(1000),
        ))
        .with_children(|curtain| {
            for half in [Half::Upper, Half::Lower] {
                curtain.spawn((half, absolute(), BackgroundColor(Color::BLACK)));
            }
            for half in [Half::Upper, Half::Lower] {
                curtain.spawn((
                    half,
                    Line,
                    Node {
                        height: vh(DOT),
                        border_radius: BorderRadius::all(vh(DOT / 2.0)),
                        ..absolute()
                    },
                    BackgroundColor(Color::WHITE),
                    Visibility::Hidden,
                ));
            }
        });
}

/// Nothing can be chosen before it is seen.
fn ignore(mut controls: ResMut<Controls>) {
    *controls = Controls::default();
}

fn play(
    mut commands: Commands,
    time: Res<Time<Real>>,
    window: Single<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut opening: ResMut<Opening>,
    mut notes: ResMut<Assets<Note>>,
    curtain: Single<(Entity, &mut BackgroundColor), With<Curtain>>,
    mut halves: Query<(&Half, &mut Node, Option<&Line>, &mut Visibility)>,
) {
    let (window, mut cursor) = window.into_inner();
    let (curtain, mut background) = curtain.into_inner();
    let before = opening.seconds;
    let passed = time.delta_secs();
    if before < BLACK {
        // Loading makes some of the first frames long. They do not count, or
        // the dot could be missed.
        opening.seconds = (before + passed.min(0.1)).min(BLACK);
        if opening.seconds < BLACK {
            return;
        }
        commands.spawn((AudioPlayer(notes.add(Note)), PlaybackSettings::DESPAWN));
    } else {
        // The note does not wait for slow frames.
        opening.seconds += passed;
    }
    let seconds = opening.seconds - BLACK;
    if seconds >= GROW + PART {
        cursor.visible = true;
        commands.entity(curtain).despawn();
        commands.remove_resource::<Opening>();
        return;
    }
    let (grown, parted) = progress(seconds);
    if parted > 0.0 {
        background.0 = Color::NONE;
    }
    let dot = DOT * window.height() / window.width().max(1.0);
    let width = dot + (100.0 - dot) * grown;
    let covered = 50.0 * (1.0 - parted);
    for (half, mut node, line, mut visibility) in &mut halves {
        if line.is_some() {
            *visibility = Visibility::Inherited;
            node.left = percent((100.0 - width) / 2.0);
            node.width = percent(width);
            let edge = match half {
                Half::Upper => covered,
                Half::Lower => 100.0 - covered,
            };
            node.top = vh(edge - DOT / 2.0);
        } else {
            node.width = percent(100);
            node.height = percent(covered);
            match half {
                Half::Upper => node.top = px(0),
                Half::Lower => node.bottom = px(0),
            }
        }
    }
}

/// Rises while the line grows, and fades out while it parts.
#[derive(Asset, TypePath, Clone, Debug)]
struct Note;

impl Decodable for Note {
    type Decoder = Tone;

    fn decoder(&self) -> Tone {
        Tone::default()
    }
}

#[derive(Default)]
struct Tone {
    sample: u32,
    phase: f32,
}

impl Iterator for Tone {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let seconds = self.sample as f32 / RATE as f32;
        if seconds >= GROW + PART {
            return None;
        }
        self.sample += 1;
        let (grown, parted) = progress(seconds);
        self.phase = (self.phase + DEEP * (OCTAVES * grown).exp2() / RATE as f32).fract();
        // Small loudspeakers cannot play the deepest note, only its overtones.
        let wave: f32 = (1..=6)
            .map(|n| (TAU * self.phase * n as f32).sin() / n as f32)
            .sum();
        // Beginning at once would click.
        let begun = (seconds / 0.03).min(1.0);
        Some(wave / 2.0 * VOLUME * begun * (1.0 - parted))
    }
}

impl Source for Tone {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::<u16>::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(RATE).expect("it is not 0")
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f32(GROW + PART))
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    const FRAME: f32 = 0.02;

    fn start() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Note>>()
            .init_resource::<Opening>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                FRAME,
            )))
            .add_systems(Startup, close)
            .add_systems(Update, play.run_if(resource_exists::<Opening>));
        app.world_mut()
            .spawn((Window::default(), CursorOptions::default(), PrimaryWindow));
        app
    }

    /// The width, and how far apart the lines are, if they are seen.
    fn line(app: &mut App) -> Option<(f32, f32)> {
        let world = app.world_mut();
        let mut lines = world.query_filtered::<(&Node, &Visibility), With<Line>>();
        let mut tops = Vec::new();
        let mut width = 0.0;
        for (node, visibility) in lines.iter(world) {
            let (Val::Percent(wide), Val::Vh(top)) = (node.width, node.top) else {
                return None;
            };
            if visibility == Visibility::Hidden {
                return None;
            }
            width = wide;
            tops.push(top);
        }
        Some((width, tops.get(1)? - tops[0]))
    }

    #[test]
    fn a_dot_grows_and_lets_the_menu_out() {
        let mut app = start();
        let mut seen = Vec::new();
        let mut frames = 0;
        while app.world().contains_resource::<Opening>() {
            app.update();
            frames += 1;
            if let Some(line) = line(&mut app) {
                seen.push((frames as f32 * FRAME, line));
            }
            assert!(frames < 1000);
        }
        let near = |a: f32, b: f32| (a - b).abs() < 0.1;
        assert!(near(seen[0].0, BLACK), "{:?}", seen[0]);
        assert!(seen[0].1.0 < 1.0, "it begins as a dot");
        for (at, (width, apart)) in &seen {
            // Not parted before it reaches the sides.
            assert!(*apart < 0.01 || *width > 99.9, "{at}");
        }
        let last = seen.last().expect("it was seen");
        assert!(last.1.1 > 99.0, "{last:?}");
        assert!(near(last.0, BLACK + GROW + PART), "{last:?}");
        let world = app.world_mut();
        assert_eq!(world.query::<&Node>().iter(world).count(), 0);
        let mut cursors = world.query::<&CursorOptions>();
        assert!(cursors.single(world).expect("one").visible);
    }

    #[test]
    fn the_note_rises_and_fades_out() {
        let samples: Vec<f32> = Tone::default().collect();
        assert_eq!(samples.len(), (RATE as f32 * (GROW + PART)) as usize);
        assert!(samples.iter().all(|sample| sample.abs() < 0.6));
        // The wave goes upwards through zero once for each period.
        let pitch = |from: f32| {
            let at = (from * RATE as f32) as usize;
            let part = &samples[at..at + RATE as usize / 5];
            let count = part
                .windows(2)
                .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
                .count();
            count as f32 * 5.0
        };
        assert!((50.0..75.0).contains(&pitch(0.0)), "{}", pitch(0.0));
        assert!(pitch(0.4) > pitch(0.0) && pitch(0.8) > pitch(0.4));
        assert!((205.0..230.0).contains(&pitch(1.0)), "{}", pitch(1.0));
        let loudest = |part: &[f32]| part.iter().fold(0.0_f32, |a, b| a.max(b.abs()));
        let tenth = RATE as usize / 10;
        let volumes: Vec<f32> = samples[RATE as usize..]
            .chunks(tenth)
            .map(loudest)
            .collect();
        assert!(
            volumes.windows(2).all(|w| w[1] <= w[0] + 0.01),
            "{volumes:?}"
        );
        assert!(loudest(&samples[samples.len() - 500..]) < 0.001);
    }
}
