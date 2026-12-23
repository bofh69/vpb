//! The paper round itself.

mod bike;
pub mod cat;
pub mod dog;
mod fireworks;
mod hud;
mod night;
pub mod physics;
mod scenery;
mod shading;
pub mod street;
pub mod terrain;
pub mod view;
mod window;
pub mod workout;
pub mod zeppelin;

use std::collections::HashSet;

use bevy::{
    camera::ScalingMode,
    light::{CascadeShadowConfigBuilder, ShadowFilteringMethod},
    prelude::*,
};
use rand::RngExt;

use crate::{
    Screen,
    controls::Controls,
    sensors::{Sensors, Slot},
    settings::Settings,
};
use scenery::{Art, Marker, OfTheDay};
use street::{HOUSES, Kind, Landing};
use terrain::{Terrain, Tile};
use workout::Workout;

pub const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const START_PAPERS: u32 = 12;
const BUNDLE_PAPERS: u32 = 10;
const START_LIVES: u32 = 4;
/// What a crash costs during a workout, instead of a life.
const CRASH_COST: u32 = 200;
const CRASH_SECONDS: f32 = 1.6;
const SAFE_SECONDS: f32 = 2.5;
/// How much a press on a shifter changes the power in ERG mode.
const INTENSITY_STEP: f32 = 0.05;
/// It takes about this many seconds to get used to another cadence.
const HABIT_SECONDS: f32 = 20.0;
const STEER_SPEED: f32 = 5.5;
/// Load on the trainer while the game is paused, in watts.
const PAUSE_LOAD: i16 = 40;

/// Everything that lasts longer than one day.
#[derive(Resource)]
pub struct Round {
    /// Index into `DAYS`.
    pub day: usize,
    pub score: u32,
    pub lives: u32,
    /// One for each house on the street.
    pub subscribers: Vec<bool>,
    /// What the houses look like, as indexes into `street::FRONTS`.
    pub houses: Vec<usize>,
    pub settings: Settings,
    pub workout: Option<Workout>,
    /// The workout as hills, for the whole week.
    profile: Vec<Tile>,
    pub result: DayResult,
    /// How long the rider has ridden since the first day, in seconds and metres.
    pub seconds: f32,
    pub metres: f32,
}

impl Default for Round {
    fn default() -> Self {
        Self::new(Settings::default(), None)
    }
}

impl Round {
    pub fn new(settings: Settings, workout: Option<Workout>) -> Self {
        let profile = workout
            .as_ref()
            .map(|workout| terrain::profile(workout, settings.ftp as f32))
            .unwrap_or_default();
        // The whole workout fits in the week.
        let tiles_a_day = profile.len().div_ceil(DAYS.len());
        let houses = tiles_a_day.div_ceil(Terrain::tiles_per_day(1)).max(HOUSES);
        Self {
            day: 0,
            score: 0,
            lives: START_LIVES,
            subscribers: street::first_subscribers(houses, &mut rand::rng()),
            houses: street::houses(houses, &mut rand::rng()),
            settings,
            workout,
            profile,
            result: DayResult::default(),
            seconds: 0.0,
            metres: 0.0,
        }
    }

    pub fn restart(&mut self) {
        *self = Self::new(self.settings.clone(), self.workout.take());
    }

    /// A chase takes the rider off the workout's targets, so it can be left out.
    fn has_dogs(&self) -> bool {
        self.workout.is_none() || self.settings.workout_dogs
    }

    /// The trainer's load compared to a real road.
    fn effort(&self) -> f32 {
        self.settings.effort as f32 / 100.0
    }

    /// The power the workout asks for, in watts.
    pub fn target(&self, effort: Option<f32>) -> Option<f32> {
        Some(effort? * self.settings.ftp as f32 * self.effort())
    }

    /// The power for ERG mode, in watts.
    pub fn erg_power(&self, effort: Option<f32>) -> f32 {
        self.target(effort)
            .unwrap_or(self.settings.erg_power as f32)
    }

    /// Whether the trainer is to hold a steady power. That takes a trainer.
    pub fn is_erg(&self, sensors: &Sensors) -> bool {
        self.settings.erg && sensors.slot(Slot::Trainer).is_some()
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers.iter().filter(|house| **house).count()
    }
}

/// What the summary shows after a day.
#[derive(Clone, Debug, Default)]
pub struct DayResult {
    pub finished: bool,
    pub delivered: usize,
    pub customers: usize,
    pub lost: usize,
    pub gained: usize,
    pub bonus: u32,
    pub average_speed: f32,
    pub average_power: Option<f32>,
    pub average_heart_rate: Option<f32>,
}

#[derive(Debug, Default)]
struct Average {
    sum: f32,
    seconds: f32,
}

impl Average {
    fn add(&mut self, value: Option<f32>, seconds: f32) {
        if let Some(value) = value {
            self.sum += value * seconds;
            self.seconds += seconds;
        }
    }

    fn get(&self) -> Option<f32> {
        (self.seconds > 0.0).then(|| self.sum / self.seconds)
    }
}

/// The day being ridden.
#[derive(Resource, Default)]
pub struct Day {
    pub papers: u32,
    delivered: Vec<bool>,
    /// Subscribers whose windows were broken.
    angry: Vec<bool>,
    /// Lots and windows of their houses.
    broken: HashSet<(usize, usize)>,
    speed: Average,
    power: Average,
    heart_rate: Average,
    next_car: f32,
    pub chase: Option<dog::Chase>,
    /// A short message for the player, and how long it stays.
    pub message: (String, f32),
}

impl Day {
    fn say(&mut self, text: impl Into<String>) {
        self.message = (text.into(), 1.8);
    }

    pub fn broken_windows(&self) -> usize {
        self.broken.len()
    }

    pub fn is_delivered(&self, lot: usize) -> bool {
        self.delivered.get(lot).copied().unwrap_or(false)
    }
}

#[derive(Component)]
pub struct Rider {
    pub speed: f32,
    pub cadence: f32,
    /// Index into `physics::GEARS`.
    pub gear: usize,
    /// What the shifters change in ERG mode: a share of the power asked for.
    pub intensity: f32,
    /// The cadence the rider keeps when not in a hurry.
    usual_cadence: f32,
    /// Seconds left of lying on the ground.
    pub crashed: f32,
    /// Seconds left of not being able to crash again.
    safe: f32,
    lean: f32,
    /// Follows the slope of the road.
    pitch: Quat,
    /// Cadence of a rider without sensors.
    pub keyboard_cadence: f32,
}

impl Default for Rider {
    fn default() -> Self {
        Self {
            speed: 0.0,
            cadence: 0.0,
            gear: physics::FIRST_GEAR,
            intensity: 1.0,
            usual_cadence: 80.0,
            crashed: 0.0,
            safe: 0.0,
            lean: 0.0,
            pitch: Quat::IDENTITY,
            keyboard_cadence: 75.0,
        }
    }
}

#[derive(Component)]
struct Paper {
    /// Its height here is above the ground.
    position: Vec3,
    velocity: Vec3,
}

/// Something to ride into.
#[derive(Component)]
pub struct Solid(pub Kind);

#[derive(Component)]
struct Traffic(f32);

/// A new round with these choices, such as those from last time.
pub fn round_with(mut settings: Settings) -> Round {
    let workout = settings.workout.as_ref().and_then(|path| {
        Workout::open(path)
            .inspect_err(|error| warn!("{}: {error}", path.display()))
            .ok()
    });
    if workout.is_none() {
        settings.workout = None;
    }
    Round::new(settings, workout)
}

pub fn plugin(app: &mut App) {
    app.insert_resource(round_with(Settings::load()))
        .init_resource::<Day>()
        .init_resource::<Terrain>()
        .init_resource::<scenery::Plan>()
        .init_resource::<fireworks::Show>()
        .init_resource::<zeppelin::Sky>()
        .init_resource::<dog::Dogs>()
        .init_resource::<view::Quality>()
        .insert_resource(ClearColor(scenery::GRASS))
        .init_resource::<GlobalAmbientLight>()
        .add_plugins(hud::plugin)
        .add_systems(
            Startup,
            (
                scenery::load,
                night::load,
                fireworks::load,
                window::load,
                zeppelin::load,
                zeppelin::begin,
                dog::load,
                cat::load,
                set_the_scene,
                view::begin,
                start_day,
            )
                .chain(),
        )
        .add_systems(OnEnter(Screen::NewDay), (start_day, zeppelin::begin))
        .add_systems(
            Update,
            (
                (|mut next: ResMut<NextState<Screen>>| next.set(Screen::Riding))
                    .run_if(in_state(Screen::NewDay)),
                (
                    ride,
                    traffic,
                    collide,
                    dog::chase,
                    throw_paper,
                    fly_papers,
                    finish_day,
                    pause,
                )
                    .chain()
                    .run_if(in_state(Screen::Riding)),
                (bike::animate, dog::animate, cat::stroll, window::animate)
                    .run_if(in_state(Screen::Riding)),
                follow.after(collide),
                (scenery::build, night::change, night::switch)
                    .chain()
                    .after(follow),
            ),
        )
        .add_systems(Update, (shading::replace, view::adapt))
        .add_systems(OnEnter(Screen::Paused), light_load)
        .add_systems(OnEnter(Screen::Summary), (light_load, fireworks::begin))
        .add_systems(
            Update,
            (
                fireworks::launch.run_if(in_state(Screen::Summary)),
                fireworks::fly,
                zeppelin::launch.run_if(in_state(Screen::Riding)),
                zeppelin::fly.run_if(not(in_state(Screen::Paused))),
            )
                .chain()
                .after(follow),
        )
        .add_systems(OnEnter(Screen::Menu), release_trainer)
        .add_systems(OnEnter(Screen::Devices), release_trainer);
}

fn camera_offset() -> Vec3 {
    Vec3::new(30.0, 32.0, 30.0)
}

fn set_the_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    lamps: Res<night::Lamps>,
) {
    commands.spawn((
        Camera3d::default(),
        ShadowFilteringMethod::Hardware2x2,
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 21.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_translation(camera_offset()).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        night::Sun,
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            maximum_distance: 95.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(6.0, 12.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let bike = bike::spawn(&mut commands, &mut meshes, &mut materials);
    lamps.bike(commands.entity(bike));
}

/// Gets everything ready for the current day.
fn start_day(
    mut commands: Commands,
    round: Res<Round>,
    mut day: ResMut<Day>,
    mut terrain: ResMut<Terrain>,
    mut plan: ResMut<scenery::Plan>,
    mut dogs: ResMut<dog::Dogs>,
    old: Query<Entity, With<OfTheDay>>,
    rider: Single<(&mut Rider, &mut Transform)>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let houses = round.subscribers.len();
    let skip = round.day * Terrain::tiles_per_day(houses);
    *terrain = Terrain::new(&round.profile, skip, houses);
    *plan = scenery::Plan::new(street::things(
        round.day as u32 + 1,
        houses,
        &mut rand::rng(),
    ));
    *dogs = dog::Dogs::new(if round.has_dogs() {
        street::dogs(round.day as u32 + 1, houses, &mut rand::rng())
    } else {
        Vec::new()
    });
    let (mut rider, mut transform) = rider.into_inner();
    *transform = terrain
        .lying(-1.0, 0.0, 0.0)
        .with_scale(Vec3::splat(bike::SIZE));
    *rider = Rider {
        gear: rider.gear,
        intensity: rider.intensity,
        usual_cadence: rider.usual_cadence,
        keyboard_cadence: rider.keyboard_cadence,
        ..default()
    };
    *day = Day {
        papers: START_PAPERS,
        delivered: vec![false; houses],
        angry: vec![false; houses],
        next_car: 4.0,
        ..default()
    };
    day.say(DAYS[round.day]);
}

fn sound(commands: &mut Commands, source: &Handle<AudioSource>) {
    commands.spawn((AudioPlayer::new(source.clone()), PlaybackSettings::DESPAWN));
}

/// Turns pedalling and keys into movement, and speed into load.
fn ride(
    mut commands: Commands,
    time: Res<Time>,
    controls: Res<Controls>,
    mut sensors: ResMut<Sensors>,
    mut round: ResMut<Round>,
    art: Res<Art>,
    terrain: Res<Terrain>,
    mut day: ResMut<Day>,
    rider: Single<(&mut Rider, &mut Transform)>,
) {
    let seconds = time.delta_secs();
    round.seconds += seconds;
    let (mut rider, mut transform) = rider.into_inner();

    let erg = round.is_erg(&sensors);
    let shift = i32::from(controls.shift_up) - i32::from(controls.shift_down);
    let before = (rider.gear, rider.intensity);
    if erg {
        let steps = (rider.intensity / INTENSITY_STEP).round() + shift as f32;
        rider.intensity = (steps * INTENSITY_STEP).clamp(0.5, 1.5);
    } else {
        rider.gear = rider
            .gear
            .saturating_add_signed(shift as isize)
            .min(physics::GEARS.len() - 1);
    }
    if shift != 0 && before != (rider.gear, rider.intensity) {
        sound(&mut commands, &art.shift);
    }

    let (cadence, power) = if sensors.has_rider() {
        (sensors.cadence(), sensors.power())
    } else {
        rider.keyboard_cadence =
            (rider.keyboard_cadence + controls.cadence * 30.0 * seconds).clamp(0.0, 120.0);
        (Some(rider.keyboard_cadence), None)
    };

    let grade = terrain.grade(transform.translation.z);
    let effort = terrain.effort(transform.translation.z);
    let watts = round.erg_power(effort) * rider.intensity;
    if erg && shift != 0 {
        let share = rider.intensity * 100.0;
        day.say(format!("Power {watts:.0} W ({share:.0} %)"));
    }

    // Lying on the ground.
    rider.safe = (rider.safe - seconds).max(0.0);
    if rider.crashed > 0.0 {
        rider.crashed -= seconds;
        rider.speed = 0.0;
        rider.cadence = 0.0;
        // In ERG mode, the workout goes on.
        sensors.set_load(Some(if erg {
            physics::erg_load(watts, cadence)
        } else {
            PAUSE_LOAD
        }));
        let fallen = (CRASH_SECONDS - rider.crashed).min(0.25) / 0.25;
        transform.rotation = rider.pitch * Quat::from_rotation_z(-1.4 * fallen);
        if rider.crashed <= 0.0 {
            transform.rotation = rider.pitch;
            rider.safe = SAFE_SECONDS;
        }
        return;
    }

    let wanted = if erg {
        sensors.set_load(Some(physics::erg_load(watts, cadence)));
        // Hurrying away from a dog does not become a habit.
        if let Some(cadence) = cadence.filter(|cadence| *cadence > 45.0)
            && day.chase.is_none()
        {
            let share = 1.0 - (-seconds / HABIT_SECONDS).exp();
            rider.usual_cadence += (cadence - rider.usual_cadence) * share;
        }
        // Without a cadence sensor, any power means that the rider pedals.
        let cadence = match (cadence, power) {
            (None, Some(power)) if power > 0.0 => None,
            (cadence, _) => Some(cadence.unwrap_or(0.0)),
        };
        physics::erg_speed(watts, grade, cadence, rider.usual_cadence)
    } else {
        sensors.set_load(Some(physics::trainer_load(
            cadence,
            rider.gear,
            grade,
            round.effort(),
            round.target(effort),
        )));
        physics::wanted_speed(cadence, power, rider.gear, grade)
    };
    rider.speed = physics::step_speed(rider.speed, wanted, grade, controls.brake, seconds);
    // Without a cadence sensor, let the legs turn at a pace that fits the speed.
    rider.cadence = cadence.unwrap_or_else(|| {
        if power.is_some_and(|power| power > 0.0) {
            (rider.speed / physics::speed_from_cadence(1.0, rider.gear)).min(110.0)
        } else {
            0.0
        }
    });

    // A bike that stands still cannot turn.
    let steer = controls.steer * (rider.speed / 2.5).min(1.0);
    rider.lean += (steer - rider.lean) * (1.0 - (-seconds * 10.0).exp());
    let x = transform.translation.x + rider.lean * STEER_SPEED * seconds;
    transform.translation.x = x.clamp(street::LEFTMOST, street::RIGHTMOST);
    transform.translation.z -= rider.speed * seconds;
    round.metres += rider.speed * seconds;
    transform.translation.y = terrain.height(transform.translation.z);
    let tilt = terrain.tilt(transform.translation.z);
    rider.pitch = rider.pitch.slerp(tilt, 1.0 - (-seconds * 8.0).exp());
    transform.rotation = rider.pitch
        * Quat::from_rotation_y(-rider.lean * 0.35)
        * Quat::from_rotation_z(-rider.lean * 0.22);

    day.speed.add(Some(rider.speed), seconds);
    day.power.add(sensors.power(), seconds);
    day.heart_rate.add(sensors.heart_rate(), seconds);
    day.message.1 -= seconds;
}

fn traffic(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<Art>,
    lamps: Res<night::Lamps>,
    round: Res<Round>,
    terrain: Res<Terrain>,
    mut day: ResMut<Day>,
    rider: Single<&Transform, With<Rider>>,
    mut cars: Query<(Entity, &Traffic, &mut Transform), Without<Rider>>,
) {
    let seconds = time.delta_secs();
    let here = rider.translation.z;
    for (entity, car, mut transform) in &mut cars {
        let z = transform.translation.z + car.0 * seconds;
        *transform = scenery::car(&terrain, street::ONCOMING_X, z);
        if z > here + 40.0 {
            commands.entity(entity).despawn();
        }
    }
    day.next_car -= seconds;
    if day.next_car > 0.0 || here < street::finish(round.subscribers.len()) + 60.0 {
        return;
    }
    let mut random = rand::rng();
    let hurry = round.day as f32;
    day.next_car = random.random_range(5.0..10.0) - hurry * 0.5;
    let model = &art.cars[random.random_range(0..art.cars.len())];
    let car = commands.spawn((
        OfTheDay,
        Solid(Kind::Car),
        Traffic(6.0 + hurry * 0.6),
        WorldAssetRoot(model.clone()),
        scenery::car(&terrain, street::ONCOMING_X, here - 70.0),
    ));
    lamps.car(car);
}

fn crash(
    commands: &mut Commands,
    art: &Art,
    round: &mut Round,
    day: &mut Day,
    rider: &mut Rider,
    message: &str,
) {
    rider.crashed = CRASH_SECONDS;
    if round.workout.is_some() {
        // Nobody should have to end a workout early.
        round.score = round.score.saturating_sub(CRASH_COST);
        day.say(format!("{message} -{CRASH_COST}"));
    } else {
        round.lives = round.lives.saturating_sub(1);
        day.say(message);
    }
    sound(commands, &art.smash);
}

fn collide(
    mut commands: Commands,
    art: Res<Art>,
    mut round: ResMut<Round>,
    mut day: ResMut<Day>,
    rider: Single<(&mut Rider, &Transform)>,
    things: Query<(Entity, &Solid, &Transform), Without<Rider>>,
) {
    let (mut rider, at) = rider.into_inner();
    for (entity, solid, transform) in &things {
        if !street::touches(
            at.translation.xz(),
            transform.translation.xz(),
            solid.0.half_size(),
        ) {
            continue;
        }
        if solid.0 == Kind::Bundle {
            day.papers += BUNDLE_PAPERS;
            day.say(format!("+{BUNDLE_PAPERS} papers"));
            sound(&mut commands, &art.pickup);
            commands.entity(entity).despawn();
        } else if rider.crashed <= 0.0 && rider.safe <= 0.0 {
            crash(
                &mut commands,
                &art,
                &mut round,
                &mut day,
                &mut rider,
                "Crash!",
            );
            // Out of the way, so that the rider does not hit it again.
            commands.entity(entity).despawn();
            return;
        }
    }
}

fn throw_paper(
    mut commands: Commands,
    controls: Res<Controls>,
    art: Res<Art>,
    mut day: ResMut<Day>,
    rider: Single<(&Rider, &Transform)>,
) {
    let (rider, at) = *rider;
    if !(controls.throw || controls.throw_hard) || rider.crashed > 0.0 {
        return;
    }
    if day.papers == 0 {
        day.say("Out of papers!");
        return;
    }
    day.papers -= 1;
    sound(&mut commands, &art.throw);
    commands.spawn((
        OfTheDay,
        Paper {
            position: Vec3::new(at.translation.x, 1.4, at.translation.z),
            velocity: if controls.throw_hard {
                street::throw_hard(rider.speed)
            } else {
                street::throw(rider.speed)
            },
        },
        Mesh3d(art.paper.clone()),
        MeshMaterial3d(art.white.clone()),
        Transform::from_translation(at.translation + Vec3::Y * 1.4),
    ));
}

fn fly_papers(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<Art>,
    window_art: Res<window::WindowArt>,
    lamps: Res<night::Lamps>,
    terrain: Res<Terrain>,
    mut round: ResMut<Round>,
    mut day: ResMut<Day>,
    mut papers: Query<(Entity, &mut Paper, &mut Transform)>,
    mut markers: Query<(&Marker, &mut MeshMaterial3d<StandardMaterial>), Without<Paper>>,
) {
    let seconds = time.delta_secs();
    for (entity, mut paper, mut transform) in &mut papers {
        transform.rotate_x(12.0 * seconds);
        transform.rotate_z(9.0 * seconds);
        let Paper { position, velocity } = &mut *paper;
        let landing = street::fly(
            position,
            velocity,
            seconds,
            &round.subscribers,
            &round.houses,
        );
        transform.translation = *position + Vec3::Y * terrain.height(position.z);
        let Some(landing) = landing else { continue };
        commands.entity(entity).remove::<Paper>();
        let mut mark = |lot: usize, material: &Handle<StandardMaterial>| {
            for (marker, mut shown) in &mut markers {
                if marker.0 == lot {
                    shown.0 = material.clone();
                }
            }
        };
        match landing {
            Landing::Mailbox(lot) | Landing::Porch(lot) => {
                let in_mailbox = matches!(landing, Landing::Mailbox(_));
                if in_mailbox {
                    commands.entity(entity).despawn();
                }
                if round.subscribers[lot] && !day.delivered[lot] {
                    day.delivered[lot] = true;
                    let points = if in_mailbox { 250 } else { 100 };
                    round.score += points;
                    day.say(if in_mailbox {
                        format!("In the mailbox! +{points}")
                    } else {
                        format!("Delivered +{points}")
                    });
                    if !day.angry[lot] {
                        mark(lot, &art.done);
                    }
                    sound(&mut commands, &art.pickup);
                }
            }
            Landing::Window(lot, index) => {
                // The paper is in the house now.
                commands.entity(entity).despawn();
                if !day.broken.insert((lot, index)) {
                    continue;
                }
                let broken = street::FRONTS[round.houses[lot]].windows[index];
                window::smash(&mut commands, &window_art, &lamps, &terrain, lot, broken);
                sound(&mut commands, &art.smash);
                if round.subscribers[lot] {
                    day.angry[lot] = true;
                    mark(lot, &art.broken);
                    day.say("You broke a customer's window!");
                } else {
                    round.score += 50;
                    day.say("Smash! +50");
                }
            }
            Landing::Nowhere => {}
        }
    }
}

fn finish_day(
    mut round: ResMut<Round>,
    mut day: ResMut<Day>,
    rider: Single<(&Rider, &Transform)>,
    mut next: ResMut<NextState<Screen>>,
) {
    let (rider, at) = *rider;
    let finished = at.translation.z < street::finish(round.subscribers.len());
    let out = round.lives == 0 && rider.crashed <= 0.0;
    if !finished && !out {
        return;
    }
    let mut result = settle(&round.subscribers, &day.delivered, &day.angry);
    result.finished = finished;
    result.average_speed = day.speed.get().unwrap_or(0.0) * 3.6;
    result.average_power = day.power.get();
    result.average_heart_rate = day.heart_rate.get();
    if finished {
        // Fast riders get a bonus, and so do those who miss nobody.
        result.bonus = (result.average_speed * 10.0) as u32;
        if result.lost == 0 {
            result.bonus += 1000;
        }
        round.score += result.bonus;
        for lot in 0..round.subscribers.len() {
            if !day.delivered[lot] || day.angry[lot] {
                round.subscribers[lot] = false;
            }
        }
        // After a perfect day, word gets around.
        if result.lost == 0 {
            for house in round
                .subscribers
                .iter_mut()
                .filter(|house| !**house)
                .take(3)
            {
                *house = true;
                result.gained += 1;
            }
        }
    }
    round.result = result;
    day.message.1 = 0.0;
    next.set(Screen::Summary);
}

/// Counts the day's customers: served, and lost.
fn settle(subscribers: &[bool], delivered: &[bool], angry: &[bool]) -> DayResult {
    let mut result = DayResult::default();
    for lot in (0..subscribers.len()).filter(|lot| subscribers[*lot]) {
        result.customers += 1;
        result.delivered += usize::from(delivered[lot]);
        result.lost += usize::from(!delivered[lot] || angry[lot]);
    }
    result
}

fn pause(controls: Res<Controls>, mut next: ResMut<NextState<Screen>>) {
    if controls.pause {
        next.set(Screen::Paused);
    }
}

fn light_load(mut sensors: ResMut<Sensors>) {
    if sensors.slot(Slot::Trainer).is_some() {
        sensors.set_load(Some(PAUSE_LOAD));
    }
}

fn release_trainer(mut sensors: ResMut<Sensors>) {
    sensors.set_load(None);
}

fn follow(
    terrain: Res<Terrain>,
    rider: Single<&Transform, (With<Rider>, Without<Camera3d>)>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    // Look ahead of the rider, and mostly keep the street still sideways.
    let z = rider.translation.z - 5.5;
    let focus = Vec3::new(-5.5 + rider.translation.x * 0.25, terrain.height(z), z);
    camera.translation = focus + camera_offset();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settling_the_day() {
        let mut subscribers = [false; HOUSES];
        subscribers[..4].fill(true);
        let mut delivered = vec![false; HOUSES];
        let mut angry = vec![false; HOUSES];
        delivered[..3].fill(true);
        // Got the paper through the window.
        angry[0] = true;
        // Not a customer.
        delivered[10] = true;
        let result = settle(&subscribers, &delivered, &angry);
        assert_eq!((result.customers, result.delivered, result.lost), (4, 3, 2));
    }

    #[test]
    fn averages_weigh_by_time() {
        let mut average = Average::default();
        assert_eq!(average.get(), None);
        average.add(Some(100.0), 1.0);
        average.add(None, 5.0);
        average.add(Some(200.0), 3.0);
        assert_eq!(average.get(), Some(175.0));
    }

    #[test]
    fn a_workout_fits_in_the_week() {
        let hour = Workout::parse(
            "<workout_file><workout><SteadyState Duration='3600' Power='0.7'/></workout></workout_file>",
            "hour",
        )
        .unwrap();
        let round = Round::new(Settings::default(), Some(hour));
        let houses = round.subscribers.len();
        assert!(houses > HOUSES);
        assert!(Terrain::tiles_per_day(houses) * DAYS.len() >= round.profile.len());
        assert_eq!(round.target(Some(0.7)), Some(140.0));
        assert_eq!(Round::default().subscribers.len(), HOUSES);
    }

    #[test]
    fn erg_power_comes_from_the_workout_or_the_menu() {
        let mut round = Round::default();
        round.settings.ftp = 250;
        round.settings.erg_power = 130;
        assert_eq!(round.erg_power(Some(0.8)), 200.0);
        assert_eq!(round.erg_power(None), 130.0);
    }

    #[test]
    fn dogs_can_be_left_out_of_a_workout() {
        let workout = Workout::parse(
            "<workout_file><workout><FreeRide Duration='60'/></workout></workout_file>",
            "free",
        )
        .unwrap();
        let mut round = Round::new(Settings::default(), Some(workout));
        assert!(round.has_dogs());
        round.settings.workout_dogs = false;
        assert!(!round.has_dogs());
        // The choice is only about workouts.
        round.workout = None;
        assert!(round.has_dogs());
    }
}
