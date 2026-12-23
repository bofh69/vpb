//! Speed, power, heart rate and score, shown while riding.

use bevy::prelude::*;

use super::{DAYS, Day, Rider, Round, Terrain, physics, street};
use crate::{
    Screen,
    sensors::{ConnectionState, Sensors, Slot},
};

#[derive(Component, Clone, Copy)]
enum Field {
    Speed,
    Gear,
    Cadence,
    Power,
    HeartRate,
    Hill,
    Target,
    Interval,
    Ridden,
    Score,
    Status,
    Message,
    Dog,
    Warning,
}

#[derive(Component)]
struct Progress;

const PANEL: Color = Color::srgba(0.05, 0.07, 0.1, 0.78);
const DIM: Color = Color::srgb(0.7, 0.75, 0.8);

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(Screen::Riding), spawn).add_systems(
        Update,
        update
            .run_if(in_state(Screen::Riding))
            .after(super::finish_day),
    );
}

fn text(field: Field, size: f32, color: Color) -> impl Bundle {
    (
        field,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

fn panel() -> Node {
    Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(px(18), px(10)),
        border_radius: BorderRadius::all(px(10)),
        ..default()
    }
}

fn spawn(mut commands: Commands) {
    let red = Color::srgb(1.0, 0.45, 0.45);
    let yellow = Color::srgb(1.0, 0.85, 0.3);
    commands.spawn((
        DespawnOnExit(Screen::Riding),
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        children![
            (
                Node {
                    left: px(16),
                    top: px(16),
                    min_width: px(230),
                    ..panel()
                },
                BackgroundColor(PANEL),
                children![
                    text(Field::Speed, 44.0, Color::WHITE),
                    text(Field::Gear, 22.0, DIM),
                    text(Field::Cadence, 22.0, DIM),
                    text(Field::Hill, 22.0, DIM),
                ],
            ),
            (
                Node {
                    right: px(16),
                    top: px(16),
                    min_width: px(200),
                    align_items: AlignItems::FlexEnd,
                    ..panel()
                },
                BackgroundColor(PANEL),
                children![
                    text(Field::Power, 40.0, yellow),
                    text(Field::Target, 22.0, DIM),
                    text(Field::Interval, 22.0, DIM),
                    text(Field::HeartRate, 40.0, red),
                ],
            ),
            (
                Node {
                    left: px(16),
                    bottom: px(16),
                    ..panel()
                },
                BackgroundColor(PANEL),
                children![
                    text(Field::Score, 30.0, Color::WHITE),
                    text(Field::Status, 20.0, DIM),
                    text(Field::Ridden, 20.0, DIM),
                    (
                        Node {
                            width: px(260),
                            height: px(8),
                            margin: UiRect::top(px(8)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.25, 0.28, 0.32)),
                        children![(
                            Progress,
                            Node {
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(yellow),
                        )],
                    ),
                ],
            ),
            (
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    top: percent(22),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                children![
                    (
                        text(Field::Message, 38.0, Color::WHITE),
                        TextShadow::default()
                    ),
                    (text(Field::Dog, 26.0, yellow), BackgroundColor(PANEL)),
                    (text(Field::Warning, 24.0, red), TextShadow::default()),
                ],
            ),
        ],
    ));
}

/// Shows a value, or dashes when nothing measures it.
fn number(value: Option<f32>) -> String {
    value.map_or_else(|| "--".into(), |value| format!("{value:.0}"))
}

fn update(
    rider: Single<(&Rider, &Transform)>,
    round: Res<Round>,
    terrain: Res<Terrain>,
    day: Res<Day>,
    sensors: Res<Sensors>,
    mut fields: Query<(&Field, &mut Text)>,
    mut progress: Single<&mut Node, With<Progress>>,
) {
    let (rider, at) = *rider;
    let z = at.translation.z;
    let grade = terrain.grade(z);
    let erg = round.is_erg(&sensors);
    let mut power = sensors.power();
    if !sensors.has_rider() {
        power = Some(physics::power_at(rider.speed, grade).max(0.0));
    }
    for (field, mut text) in &mut fields {
        let new = match field {
            Field::Speed => format!("{:.1} km/h", rider.speed * 3.6),
            Field::Gear if erg => format!("ERG {:.0} %", rider.intensity * 100.0),
            Field::Gear => format!("Gear {} of {}", rider.gear + 1, physics::GEARS.len()),
            Field::Cadence if sensors.has_rider() => {
                format!("Cadence {} rpm", number(sensors.cadence()))
            }
            Field::Cadence => format!("Cadence {:.0} rpm (keys)", rider.keyboard_cadence),
            Field::Power => format!("{} W", number(power)),
            Field::HeartRate => format!("{} bpm", number(sensors.heart_rate())),
            Field::Score => format!("{} points", round.score),
            Field::Hill if round.workout.is_none() => String::new(),
            Field::Hill => hill(grade),
            Field::Target if erg => {
                let watts = round.erg_power(terrain.effort(z)) * rider.intensity;
                format!("Target {watts:.0} W")
            }
            Field::Target if round.workout.is_none() => String::new(),
            Field::Target => match round.target(terrain.effort(z)) {
                Some(watts) => format!("Target {watts:.0} W"),
                None => "Free ride".into(),
            },
            // Rounded up, to reach zero when the part ends.
            Field::Interval => terrain.left(z).map_or_else(String::new, |left| {
                format!("Interval left {}", clock(left.ceil()))
            }),
            Field::Ridden => format!(
                "Time {}   {:.2} km",
                clock(round.seconds),
                round.metres / 1000.0
            ),
            Field::Status if round.workout.is_some() => {
                format!("{}   Papers {}", DAYS[round.day], day.papers)
            }
            Field::Status => format!(
                "{}   Papers {}   Lives {}",
                DAYS[round.day], day.papers, round.lives
            ),
            Field::Message if day.message.1 > 0.0 => day.message.0.clone(),
            Field::Message => String::new(),
            Field::Dog => day.chase.map_or_else(String::new, |chase| {
                // Rounded up, so that it is enough.
                let speed = (chase.speed * 3.6).ceil();
                let tired = chase.tired * 100.0;
                if rider.speed >= chase.speed {
                    format!("Keep it up! The dog is {tired:.0} % tired")
                } else {
                    format!("Dog behind you! Ride {speed:.0} km/h ({tired:.0} % tired)")
                }
            }),
            Field::Warning => warning(&sensors),
        };
        if text.0 != new {
            text.0 = new;
        }
    }
    let share = (z / street::finish(round.subscribers.len())).clamp(0.0, 1.0);
    progress.width = percent(share * 100.0);
}

/// Minutes and seconds.
fn clock(seconds: f32) -> String {
    let seconds = seconds as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn hill(grade: f32) -> String {
    let percent = grade * 100.0;
    if percent.abs() < 0.25 {
        "Flat".into()
    } else if percent > 0.0 {
        format!("Uphill {percent:.1} %")
    } else {
        format!("Downhill {:.1} %", -percent)
    }
}

fn warning(sensors: &Sensors) -> String {
    let lost: Vec<&str> = Slot::ALL
        .into_iter()
        .filter(|slot| {
            sensors
                .slot(*slot)
                .is_some_and(|device| device.state != ConnectionState::Connected)
        })
        .map(Slot::label)
        .collect();
    if lost.is_empty() {
        String::new()
    } else {
        format!("{}: connecting...", lost.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        assert_eq!(clock(0.9), "0:00");
        assert_eq!(clock(65.0), "1:05");
        assert_eq!(clock(4503.7), "75:03");
    }
}
