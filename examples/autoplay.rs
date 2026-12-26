//! Plays the game by pressing its keys and saves screenshots, to check that the
//! whole program works:
//!
//!     cargo run --example autoplay -- <folder> [device name] [workout file] [night] [erg] [controller | zwift] [opening] [settings=<file>]
//!
//! With a device name, it first waits for that trainer and uses it.
//! With a workout it also rides away from dogs, without one it ignores them.
//! With a settings file it also remembers its choices there, and uses them the next time.
//! With "opening" it begins as the real program does, but in a window.
//! Without a device name it rides recklessly along the parked cars until the game is over.

use std::{path::PathBuf, time::Duration};

use bevy::{
    input::{
        InputSystems,
        gamepad::{
            GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
            RawGamepadButtonChangedEvent, RawGamepadEvent,
        },
    },
    picking::PickingSettings,
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use vpb::{
    Screen, controls,
    game::{
        self, Day, Rider, Round, Solid, cat::Cat, physics, street, terrain::Terrain,
        workout::Workout, zeppelin::Zeppelin,
    },
    opening::{self, Opening},
    sensors::{
        ConnectionState, Sensors, Slot,
        ride::{self, RideButtons},
    },
    settings::Settings,
};

#[derive(Resource)]
struct Script {
    folder: PathBuf,
    device: Option<String>,
    hilly: bool,
    night: bool,
    erg: bool,
    step: usize,
    since: f32,
    shots: usize,
    presses: usize,
    revision: u32,
    crashes: u32,
    looks: u32,
    dog_shots: usize,
    extra: usize,
    smashed: f32,
    smash_shots: usize,
    sky_shots: usize,
    cat_shots: usize,
    last_cat: f32,
    chased: f32,
    frames: u32,
}

fn main() -> AppExit {
    let night = std::env::args().any(|argument| argument == "night");
    let erg = std::env::args().any(|argument| argument == "erg");
    let mut arguments = std::env::args()
        .skip(1)
        .filter(|argument| !argument.starts_with("settings="))
        .filter(|argument| {
            !["night", "erg", "controller", "zwift", "opening"].contains(&argument.as_str())
        });
    let folder = PathBuf::from(arguments.next().expect("a folder for the screenshots"));
    let device = arguments.next();
    let workout = arguments
        .next()
        .map(|file| Workout::open(&PathBuf::from(file)).expect("a workout file"));
    let hilly = workout.is_some();
    let mut app = vpb::app();
    // Ignores the choices of whoever plays on this computer, and never saves
    // over them.
    let file =
        std::env::args().find_map(|argument| Some(argument.strip_prefix("settings=")?.into()));
    let mut round = game::round_with(file.map_or_else(Settings::default, Settings::load_from));
    if hilly {
        round = Round::new(round.settings, workout);
    }
    app.insert_resource(round);
    app.insert_resource(Script {
        folder,
        device,
        hilly,
        night,
        erg,
        step: 0,
        since: 0.0,
        shots: 0,
        presses: 0,
        revision: 0,
        crashes: 0,
        looks: 0,
        dog_shots: 0,
        extra: 0,
        smashed: 0.0,
        smash_shots: 0,
        sky_shots: 0,
        cat_shots: 0,
        last_cat: 0.0,
        chased: 0.0,
        frames: 0,
    })
    // The real mouse must not interfere.
    .insert_resource(PickingSettings {
        is_enabled: false,
        ..default()
    });
    if std::env::args().any(|argument| argument == "opening") {
        app.add_plugins(opening::plugin)
            .add_systems(PreUpdate, watch.after(InputSystems).before(controls::read));
    }
    let play = play
        .run_if(not(resource_exists::<Opening>))
        .after(InputSystems)
        .before(controls::read);
    if std::env::args().any(|argument| argument == "controller") {
        app.add_systems(Startup, plug_in)
            .add_systems(PreUpdate, (play, use_controller).chain());
    } else if std::env::args().any(|argument| argument == "zwift") {
        app.add_systems(PreUpdate, (play, use_zwift_ride).chain());
    } else {
        app.add_systems(PreUpdate, play);
    }
    app.run()
}

/// Takes pictures of the opening, and checks that nothing can be chosen yet.
fn watch(
    mut commands: Commands,
    opening: Option<Res<Opening>>,
    script: Res<Script>,
    screen: Res<State<Screen>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut taken: Local<usize>,
) {
    let Some(opening) = opening else {
        return;
    };
    assert_eq!(*screen.get(), Screen::Menu);
    keys.reset_all();
    keys.press(KeyCode::Enter);
    let times = [1.0, 2.05, 2.5, 2.95, 3.3, 3.6, 3.9];
    if times.get(*taken).is_some_and(|at| opening.seconds > *at) {
        let path = script.folder.join(format!("opening-{}.png", *taken));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        *taken += 1;
    }
}

#[derive(Resource)]
struct Pad(Entity);

/// Connects a pretend controller.
fn plug_in(mut commands: Commands, mut events: MessageWriter<GamepadConnectionEvent>) {
    let pad = commands.spawn_empty().id();
    commands.insert_resource(Pad(pad));
    let connection = GamepadConnection::Connected {
        name: "Pretend controller".into(),
        vendor_id: None,
        product_id: None,
    };
    events.write(GamepadConnectionEvent::new(pad, connection));
}

/// Does on the controller what was about to be done with the keys.
fn use_controller(
    pad: Res<Pad>,
    screen: Res<State<Screen>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut events: MessageWriter<RawGamepadEvent>,
) {
    let value = |key: KeyCode| f32::from(keys.pressed(key));
    let riding = *screen.get() == Screen::Riding;
    let (up, down) = (value(KeyCode::ArrowUp), value(KeyCode::ArrowDown));
    let menu = |value: f32| if riding { 0.0 } else { value };
    let gear = |value: f32| if riding { value } else { 0.0 };
    for (axis, value) in [
        (
            GamepadAxis::LeftStickX,
            value(KeyCode::ArrowRight) - value(KeyCode::ArrowLeft),
        ),
        (GamepadAxis::LeftStickY, menu(up - down)),
        (GamepadAxis::RightStickY, value(KeyCode::KeyW)),
    ] {
        events.write(RawGamepadAxisChangedEvent::new(pad.0, axis, value).into());
    }
    for (button, value) in [
        (GamepadButton::RightTrigger, gear(up)),
        (GamepadButton::LeftTrigger, gear(down)),
        (
            GamepadButton::South,
            value(KeyCode::Space).max(value(KeyCode::Enter)),
        ),
        (GamepadButton::West, value(KeyCode::KeyE)),
        (GamepadButton::East, value(KeyCode::Escape)),
    ] {
        events.write(RawGamepadButtonChangedEvent::new(pad.0, button, value).into());
    }
    keys.reset_all();
}

/// Does with a Zwift Ride's messages what was about to be done with the keys.
fn use_zwift_ride(
    screen: Res<State<Screen>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<RideButtons>,
) {
    let riding = *screen.get() == Screen::Riding;
    let mut map = 0;
    for (key, button) in [
        (KeyCode::ArrowLeft, ride::LEFT),
        (KeyCode::ArrowRight, ride::RIGHT),
        (KeyCode::ArrowUp, if riding { 0x1000 } else { ride::UP }),
        (KeyCode::ArrowDown, if riding { 0x100 } else { ride::DOWN }),
        (KeyCode::Space, ride::Z),
        (KeyCode::KeyE, ride::Y),
        (KeyCode::Enter, ride::A),
        (KeyCode::Escape, ride::B),
    ] {
        if keys.pressed(key) {
            map |= button;
        }
    }
    let mut message = vec![0x23, 0x08];
    let mut left = !map;
    while left > 0x7F {
        message.push(left as u8 | 0x80);
        left >>= 7;
    }
    message.push(left as u8);
    buttons.update(ride::decode(&message).expect("it is a message"));
    keys.reset_all();
}

fn play(
    mut commands: Commands,
    real: Res<Time<Real>>,
    mut game_time: ResMut<Time<Virtual>>,
    mut script: ResMut<Script>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    sensors: Res<Sensors>,
    mut round: ResMut<Round>,
    day: Res<Day>,
    terrain: Res<Terrain>,
    rider: Single<(&Rider, &Transform)>,
    zeppelins: Query<&Zeppelin>,
    cats: Query<&Transform, With<Cat>>,
    things: Query<(&Solid, &Transform), Without<Rider>>,
    mut next: ResMut<NextState<Screen>>,
    mut exit: MessageWriter<AppExit>,
) {
    keys.reset_all();
    script.since += real.delta_secs();
    let since = script.since;
    let mut shot = |script: &mut Script, name: &str| {
        let path = script
            .folder
            .join(format!("{:02}-{name}.png", script.shots));
        script.shots += 1;
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    };
    let advance = |script: &mut Script| {
        script.step += 1;
        script.since = 0.0;
    };

    // First has a look at the screen for choosing a workout.
    if script.hilly && script.step == 0 {
        match script.looks {
            0 if since > 4.0 => {
                next.set(Screen::Workout);
                script.looks = 1;
            }
            1 if since > 5.0 => {
                shot(&mut script, "workout");
                script.looks = 2;
            }
            // The first choice is the recent workouts, if there are any.
            2 if since > 5.3 => {
                if round.settings.recent.len() > 1 {
                    keys.press(KeyCode::Enter);
                    script.looks = 3;
                } else {
                    script.looks = 4;
                }
            }
            3 if since > 5.8 => {
                shot(&mut script, "recent");
                script.extra += 1;
                script.looks = 4;
            }
            // Back to the hills, and then to the main menu.
            4 | 5 if since > 6.0 + 0.3 * (script.looks - 3) as f32 => {
                if script.looks == 5 || round.settings.recent.len() > 1 {
                    keys.press(KeyCode::Escape);
                }
                script.looks += 1;
            }
            _ => {}
        }
        if since < 7.0 {
            return;
        }
    }
    match script.step {
        // Models and shaders take a while to load the first time.
        0 if since > 4.0 => {
            shot(&mut script, "menu");
            advance(&mut script);
        }
        // It may be connected since last time.
        1 if sensors.chosen()[Slot::Trainer as usize].is_some() => {
            let connected = sensors.in_use().iter().all(|(_, connected)| *connected);
            if connected && since > 1.0 {
                shot(&mut script, "reconnected");
                // Fewer pictures than when choosing it.
                script.shots += 1;
                round.settings.night = script.night;
                round.settings.erg = script.erg;
                script.since = 0.0;
                script.step = 11;
            } else if since > 25.0 {
                error!("the trainer did not connect again");
                exit.write(AppExit::error());
            }
        }
        1 if since > 0.5 => {
            // Not through the menu, which would save it.
            round.settings.night = script.night;
            round.settings.erg = script.erg;
            keys.press(KeyCode::ArrowDown);
            advance(&mut script);
        }
        2 if since > 0.2 => {
            keys.press(KeyCode::Enter);
            advance(&mut script);
        }
        3 => {
            let found = script.device.as_ref().is_none_or(|name| {
                sensors
                    .devices
                    .values()
                    .any(|device| device.info.name.contains(name))
            });
            if since > 3.0 && found {
                shot(&mut script, "devices");
                advance(&mut script);
            } else if since > 20.0 {
                error!("the trainer was not found");
                exit.write(AppExit::error());
            }
        }
        // Below the slots are the devices that fit the trainer slot. Only
        // the named one may be chosen: others can be somebody's real trainer.
        4 if since > 0.2 => {
            let Some(name) = script.device.clone() else {
                script.step = 9;
                return;
            };
            let place = sensors
                .devices
                .values()
                .filter(|device| Slot::Trainer.fits(&device.info))
                .position(|device| device.info.name.contains(&name));
            script.presses = Slot::ALL.len() + place.expect("it was found");
            script.revision = sensors.revision;
            advance(&mut script);
        }
        5 if since > 0.15 => {
            if script.revision != sensors.revision {
                error!("the list of devices changed while choosing");
                exit.write(AppExit::error());
            } else if script.presses > 0 {
                script.presses -= 1;
                script.since = 0.0;
                keys.press(KeyCode::ArrowDown);
            } else {
                keys.press(KeyCode::Enter);
                script.step = 9;
                script.since = 0.0;
            }
        }
        9 => {
            let connected = script.device.is_none()
                || sensors
                    .slot(Slot::Trainer)
                    .is_some_and(|device| device.state == ConnectionState::Connected);
            if since > 2.0 && connected {
                shot(&mut script, "connected");
                advance(&mut script);
            } else if since > 10.0 {
                error!("the trainer did not connect");
                exit.write(AppExit::error());
            }
        }
        10 if since > 0.5 => {
            keys.press(KeyCode::Escape);
            advance(&mut script);
        }
        11 if since > 0.5 => {
            shot(&mut script, "ready");
            script.extra += 1;
            keys.press(KeyCode::Enter);
            advance(&mut script);
        }
        12 => {
            if *screen.get() == Screen::Summary {
                game_time.set_relative_speed(1.0);
                info!(
                    "result: {:?}, score {}, {} papers left",
                    round.result, round.score, day.papers
                );
                info!("rode {:.0} s and {:.0} m", round.seconds, round.metres);
                info!("{} broken windows", day.broken_windows());
                info!("{:.0} frames per second", script.frames as f32 / since);
                advance(&mut script);
                return;
            }
            if script.device.is_some() {
                steer(&mut keys, &round, &day, *rider, &things);
                let away = day.chase.filter(|_| script.hilly);
                let target = away.map(|chase| chase.power * 1.15);
                let effort = terrain.effort(rider.1.translation.z);
                if round.is_erg(&sensors) {
                    if script.frames.is_multiple_of(20) {
                        let goal = if away.is_some() { 1.4 } else { 1.0 };
                        if rider.0.intensity < goal - 0.01 {
                            keys.press(KeyCode::ArrowUp);
                        } else if rider.0.intensity > goal + 0.01 {
                            keys.press(KeyCode::ArrowDown);
                        }
                    }
                } else if let Some(target) = target.or_else(|| round.target(effort)) {
                    shift(&mut keys, *rider, &terrain, target, script.frames);
                }
            } else {
                keys.press(KeyCode::ArrowRight);
                keys.press(KeyCode::KeyW);
            }
            if script.device.is_none() && rider.0.crashed > 0.5 && script.crashes < 4 - round.lives
            {
                script.crashes = 4 - round.lives;
                shot(&mut script, "crash");
            }
            script.frames += 1;
            let z = rider.1.translation.z;
            // The start and some of the street at normal speed, the rest faster.
            if day.broken_windows() > 0 {
                script.smashed += game_time.delta_secs();
            }
            if script.device.is_some()
                && script.smash_shots < 3
                && script.smashed > [0.15, 0.9, 1.3][script.smash_shots]
            {
                shot(&mut script, "window");
                script.smash_shots += 1;
                script.extra += 1;
            }
            // One picture for each cat in front of its house, when it is near.
            let cat = cats
                .iter()
                .map(|cat| cat.translation)
                .find(|cat| cat.x > -12.0 && (cat.z - rider.1.translation.z + 6.0).abs() < 2.0);
            if let Some(cat) = cat
                && script.cat_shots < 4
                && (cat.z - script.last_cat).abs() > 14.0
            {
                shot(&mut script, "cat");
                script.last_cat = cat.z;
                script.cat_shots += 1;
                script.extra += 1;
            }
            if script.sky_shots < 2
                && zeppelins
                    .iter()
                    .any(|zeppelin| zeppelin.age > [5.0, 9.0][script.sky_shots])
            {
                shot(&mut script, "zeppelin");
                script.sky_shots += 1;
                script.extra += 1;
            }
            if day.chase.is_some() {
                script.chased += game_time.delta_secs();
            }
            // Pictures of the first dog, while it chases and afterwards.
            let ended = day.chase.is_none() && script.chased > 0.0;
            if script.device.is_some()
                && (script.dog_shots < 3 && script.chased > [0.4, 2.0, 5.0][script.dog_shots]
                    || script.dog_shots < 4 && ended)
            {
                info!("dog: {:?} at {:.1} km/h", day.chase, rider.0.speed * 3.6);
                shot(&mut script, "dog");
                script.dog_shots = if ended { 4 } else { script.dog_shots + 1 };
                script.extra += 1;
            }
            let slow = (day.chase.is_some() && script.dog_shots < 4)
                || z > -110.0
                || (-330.0..-290.0).contains(&z);
            game_time.set_relative_speed(if slow { 1.0 } else { 4.0 });
            let places = [
                -10.0, -45.0, -58.0, -75.0, -100.0, -300.0, -325.0, -700.0, -823.0,
            ];
            if places
                .get(script.shots - 3 - usize::from(script.hilly) - script.extra)
                .is_some_and(|place| z < *place)
            {
                info!(
                    "at {z:.0}: {:.1} %, gear {}, target {:?}, {:.1} km/h, {:?} W, {:?} rpm, {:?} bpm",
                    terrain.grade(z) * 100.0,
                    rider.0.gear + 1,
                    round.target(terrain.effort(z)),
                    rider.0.speed * 3.6,
                    sensors.power(),
                    sensors.cadence(),
                    sensors.heart_rate()
                );
                shot(&mut script, "ride");
            }
        }
        13 if since > 1.0 => {
            shot(&mut script, "summary");
            advance(&mut script);
        }
        // Time for fireworks, at night.
        14 if since > 3.0 => {
            shot(&mut script, "later");
            advance(&mut script);
        }
        15 if since > 2.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// Changes gear towards the one that takes the workout's power.
fn shift(
    keys: &mut ButtonInput<KeyCode>,
    (rider, at): (&Rider, &Transform),
    terrain: &Terrain,
    target: f32,
    frame: u32,
) {
    if !frame.is_multiple_of(20) {
        return;
    }
    let grade = terrain.grade(at.translation.z);
    let miss = |gear: usize| {
        let speed = physics::speed_from_cadence(rider.cadence, gear);
        (physics::power_at(speed, grade) - target).abs()
    };
    let best = (0..physics::GEARS.len()).min_by(|a, b| miss(*a).total_cmp(&miss(*b)));
    match best {
        Some(best) if best > rider.gear => keys.press(KeyCode::ArrowUp),
        Some(best) if best < rider.gear => keys.press(KeyCode::ArrowDown),
        _ => {}
    }
}

/// Steers around obstacles, and throws to customers from the left lane.
fn steer(
    keys: &mut ButtonInput<KeyCode>,
    round: &Round,
    day: &Day,
    (rider, at): (&Rider, &Transform),
    things: &Query<(&Solid, &Transform), Without<Rider>>,
) {
    let at = at.translation;
    // Short of papers, it goes for the next bundle.
    let bundle = things
        .iter()
        .filter(|(solid, _)| solid.0 == street::Kind::Bundle && day.papers < 12)
        .map(|(_, thing)| thing.translation)
        .filter(|thing| (-25.0..0.0).contains(&(thing.z - at.z)))
        .max_by(|a, b| a.z.total_cmp(&b.z));
    // Otherwise throwing is easy from here.
    let best = bundle.map_or(-2.3, |bundle| bundle.x);
    // The free place closest to that.
    let goal = (0..=23)
        .map(|i| street::LEFTMOST + i as f32 * 0.5)
        .filter(|x| {
            things.iter().all(|(solid, thing)| {
                let thing = thing.translation;
                let size = solid.0.half_size();
                solid.0 == street::Kind::Bundle
                    || !(-26.0..4.0).contains(&(thing.z - at.z))
                    || (thing.x - x).abs() > size.x + 0.5
            })
        })
        .min_by(|a, b| (a - best).abs().total_cmp(&(b - best).abs()));
    if let Some(goal) = goal {
        if goal < at.x - 0.25 {
            keys.press(KeyCode::ArrowLeft);
        } else if goal > at.x + 0.25 {
            keys.press(KeyCode::ArrowRight);
        }
    }
    // Where a paper thrown now would come down.
    let mut position = Vec3::new(at.x, 1.4, at.z);
    let mut velocity = street::throw(rider.speed);
    let step = Duration::from_millis(16).as_secs_f32();
    let landing = loop {
        if let Some(landing) = street::fly(
            &mut position,
            &mut velocity,
            step,
            &round.subscribers,
            &round.houses,
        ) {
            break landing;
        }
    };
    // Some fun with those who do not want a paper.
    let mut position = Vec3::new(at.x, 1.4, at.z);
    let mut velocity = street::throw_hard(rider.speed);
    let hard = loop {
        if let Some(landing) = street::fly(
            &mut position,
            &mut velocity,
            step,
            &round.subscribers,
            &round.houses,
        ) {
            break landing;
        }
    };
    if let street::Landing::Window(lot, _) = hard
        && !round.subscribers[lot]
        && day.papers > 9
        && lot != LAST_THROW.load(std::sync::atomic::Ordering::Relaxed)
    {
        LAST_THROW.store(lot, std::sync::atomic::Ordering::Relaxed);
        keys.press(KeyCode::KeyE);
        return;
    }
    if let street::Landing::Mailbox(lot) | street::Landing::Porch(lot) = landing
        && round.subscribers[lot]
        && !day.is_delivered(lot)
        && day.papers > 0
        && !keys.pressed(KeyCode::Space)
        && lot != LAST_THROW.load(std::sync::atomic::Ordering::Relaxed)
    {
        LAST_THROW.store(lot, std::sync::atomic::Ordering::Relaxed);
        keys.press(KeyCode::Space);
    }
}

/// The lot last thrown to, not to throw again while the paper is in the air.
static LAST_THROW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
