//! The paper round itself.

mod bike;
mod hud;
pub mod physics;
pub mod street;

use bevy::{camera::ScalingMode, light::CascadeShadowConfigBuilder, prelude::*};
use rand::RngExt;

use crate::{
    Screen,
    sensors::{Sensors, Slot},
};
use street::{HOUSES, Kind, LOT, Landing};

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
const CRASH_SECONDS: f32 = 1.6;
const SAFE_SECONDS: f32 = 2.5;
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
    pub subscribers: [bool; HOUSES],
    /// Scales the trainer's load, in percent.
    pub effort: u32,
    pub result: DayResult,
}

impl Default for Round {
    fn default() -> Self {
        Self {
            day: 0,
            score: 0,
            lives: START_LIVES,
            subscribers: street::first_subscribers(&mut rand::rng()),
            effort: 100,
            result: DayResult::default(),
        }
    }
}

impl Round {
    pub fn restart(&mut self) {
        *self = Self {
            effort: self.effort,
            ..default()
        };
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
    speed: Average,
    power: Average,
    heart_rate: Average,
    next_car: f32,
    /// A short message for the player, and how long it stays.
    pub message: (String, f32),
}

impl Day {
    fn say(&mut self, text: impl Into<String>) {
        self.message = (text.into(), 1.8);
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
    /// Seconds left of lying on the ground.
    pub crashed: f32,
    /// Seconds left of not being able to crash again.
    safe: f32,
    lean: f32,
    /// Cadence of a rider without sensors.
    pub keyboard_cadence: f32,
}

impl Default for Rider {
    fn default() -> Self {
        Self {
            speed: 0.0,
            cadence: 0.0,
            gear: physics::FIRST_GEAR,
            crashed: 0.0,
            safe: 0.0,
            lean: 0.0,
            keyboard_cadence: 75.0,
        }
    }
}

#[derive(Component)]
struct Paper {
    velocity: Vec3,
}

/// Something to ride into.
#[derive(Component)]
pub struct Solid(pub Kind);

#[derive(Component)]
struct Traffic(f32);

/// The mat or mailbox flag that shows whether a house has its paper.
#[derive(Component)]
struct Marker(usize);

/// Removed when the next day starts.
#[derive(Component)]
struct OfTheDay;

#[derive(Resource)]
struct Art {
    houses: Vec<Handle<WorldAsset>>,
    cars: Vec<Handle<WorldAsset>>,
    trees: Vec<Handle<WorldAsset>>,
    road: Handle<WorldAsset>,
    lamp: Handle<WorldAsset>,
    bush: Handle<WorldAsset>,
    hydrant: Handle<WorldAsset>,
    bench: Handle<WorldAsset>,
    dumpster: Handle<WorldAsset>,
    bundle: Handle<WorldAsset>,
    cube: Handle<Mesh>,
    paper: Handle<Mesh>,
    grass: Handle<StandardMaterial>,
    lawn: Handle<StandardMaterial>,
    pavement: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    waiting: Handle<StandardMaterial>,
    done: Handle<StandardMaterial>,
    broken: Handle<StandardMaterial>,
    finish: Handle<StandardMaterial>,
    throw: Handle<AudioSource>,
    shift: Handle<AudioSource>,
    pickup: Handle<AudioSource>,
    smash: Handle<AudioSource>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Round>()
        .init_resource::<Day>()
        .insert_resource(ClearColor(Color::srgb(0.5, 0.8, 0.6)))
        .insert_resource(GlobalAmbientLight {
            brightness: 550.0,
            color: Color::srgb(0.85, 0.92, 1.0),
            ..default()
        })
        .add_plugins(hud::plugin)
        .add_systems(Startup, (load, set_the_scene, start_day).chain())
        .add_systems(OnEnter(Screen::NewDay), start_day)
        .add_systems(
            Update,
            (
                (|mut next: ResMut<NextState<Screen>>| next.set(Screen::Riding))
                    .run_if(in_state(Screen::NewDay)),
                (
                    ride,
                    traffic,
                    collide,
                    throw_paper,
                    fly_papers,
                    finish_day,
                    pause,
                )
                    .chain()
                    .run_if(in_state(Screen::Riding)),
                bike::animate.run_if(in_state(Screen::Riding)),
                follow.after(collide),
            ),
        )
        .add_systems(OnEnter(Screen::Paused), light_load)
        .add_systems(OnEnter(Screen::Summary), light_load)
        .add_systems(OnEnter(Screen::Menu), release_trainer)
        .add_systems(OnEnter(Screen::Devices), release_trainer);
}

fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let model = |path: String| assets.load(GltfAssetLabel::Scene(0).from_asset(path));
    let kaykit = |name: &str| model(format!("kaykit/{name}.gltf"));
    let mut paint = |red, green, blue| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(red, green, blue),
            perceptual_roughness: 0.95,
            reflectance: 0.1,
            ..default()
        })
    };
    commands.insert_resource(Art {
        houses: ["A", "B", "C", "D", "E", "F", "G", "H"]
            .iter()
            .map(|name| kaykit(&format!("building_{name}_withoutBase")))
            .collect(),
        cars: ["hatchback", "police", "sedan", "stationwagon", "taxi"]
            .iter()
            .map(|name| kaykit(&format!("car_{name}")))
            .collect(),
        trees: ["grass-trees", "grass-trees-tall"]
            .iter()
            .map(|name| model(format!("kenney/{name}.glb")))
            .collect(),
        road: kaykit("road_straight"),
        lamp: kaykit("streetlight"),
        bush: kaykit("bush"),
        hydrant: kaykit("firehydrant"),
        bench: kaykit("bench"),
        dumpster: kaykit("dumpster"),
        bundle: kaykit("box_A"),
        cube: meshes.add(Cuboid::default()),
        paper: meshes.add(Cylinder::new(0.09, 0.5)),
        grass: paint(0.40, 0.72, 0.50),
        lawn: paint(0.52, 0.82, 0.42),
        pavement: paint(0.62, 0.62, 0.64),
        white: paint(0.95, 0.95, 0.92),
        waiting: paint(0.9, 0.15, 0.1),
        done: paint(0.1, 0.55, 0.95),
        broken: paint(0.1, 0.1, 0.1),
        finish: paint(0.98, 0.8, 0.1),
        throw: assets.load("sounds/placement-a.ogg"),
        shift: assets.load("sounds/toggle.ogg"),
        pickup: assets.load("sounds/removal-a.ogg"),
        smash: assets.load("sounds/impact.ogg"),
    });
}

fn camera_offset() -> Vec3 {
    Vec3::new(30.0, 32.0, 30.0)
}

fn set_the_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 21.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_translation(camera_offset()).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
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
    bike::spawn(&mut commands, &mut meshes, &mut materials);
}

/// Clears the street and builds the one for the current day.
fn start_day(
    mut commands: Commands,
    art: Res<Art>,
    round: Res<Round>,
    mut day: ResMut<Day>,
    old: Query<Entity, With<OfTheDay>>,
    rider: Single<(&mut Rider, &mut Transform)>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let (mut rider, mut transform) = rider.into_inner();
    *transform = Transform::from_xyz(-1.0, 0.0, 0.0).with_scale(Vec3::splat(bike::SIZE));
    *rider = Rider {
        gear: rider.gear,
        keyboard_cadence: rider.keyboard_cadence,
        ..default()
    };
    *day = Day {
        papers: START_PAPERS,
        delivered: vec![false; HOUSES],
        angry: vec![false; HOUSES],
        next_car: 4.0,
        ..default()
    };
    day.say(DAYS[round.day]);

    let mut random = rand::rng();
    let mut model = |scene: &Handle<WorldAsset>, transform: Transform, solid: Option<Kind>| {
        let mut entity = commands.spawn((OfTheDay, WorldAssetRoot(scene.clone()), transform));
        if let Some(kind) = solid {
            entity.insert(Solid(kind));
        }
    };

    // The street goes on for a bit before the first house and after the last.
    let (start, end) = (40.0, street::FINISH - 60.0);
    for i in 0..((start - end) / 10.0) as usize {
        model(
            &art.road,
            Transform::from_xyz(0.0, -0.5, start - 10.0 * i as f32).with_scale(Vec3::splat(5.0)),
            None,
        );
    }
    for i in 0..((start - end) / LOT) as usize {
        let z = start - LOT * i as f32;
        for x in [12.0, 20.0] {
            let tree = &art.trees[random.random_range(0..art.trees.len())];
            model(
                tree,
                Transform::from_xyz(x, -0.2, z + random.random_range(-4.0..4.0))
                    .with_rotation(Quat::from_rotation_y(random.random_range(0.0..6.0)))
                    .with_scale(Vec3::splat(random.random_range(5.0..7.0))),
                None,
            );
        }
        model(
            &art.lamp,
            Transform::from_xyz(5.4, 0.0, z)
                .with_rotation(Quat::from_rotation_y(0.0))
                .with_scale(Vec3::splat(5.0)),
            None,
        );
    }

    for lot in 0..HOUSES {
        let z = street::lot_z(lot);
        let house = &art.houses[random.random_range(0..art.houses.len())];
        // The models face positive z, and have a base that is left out.
        model(
            house,
            Transform::from_xyz(street::HOUSE_X, -0.5, z)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(5.0)),
            None,
        );
        for side in [-1.0, 1.0] {
            if random.random_bool(0.6) {
                model(
                    &art.bush,
                    Transform::from_xyz(-12.6, 0.0, z + side * random.random_range(3.6..5.0))
                        .with_scale(Vec3::splat(3.5)),
                    None,
                );
            }
        }
        if random.random_bool(0.5) {
            let tree = &art.trees[random.random_range(0..art.trees.len())];
            model(
                tree,
                Transform::from_xyz(-25.0, -0.2, z - 8.0).with_scale(Vec3::splat(7.0)),
                None,
            );
        }
    }

    for thing in street::things(round.day as u32 + 1, &mut random) {
        let (scene, scale, turn) = match thing.kind {
            Kind::Hydrant => (&art.hydrant, 5.0, 0.0),
            Kind::Bench => (&art.bench, 5.0, 1.0),
            Kind::Dumpster => (&art.dumpster, 3.2, 1.0),
            Kind::Car => (&art.cars[random.random_range(0..art.cars.len())], 5.0, 2.0),
            Kind::Bundle => (&art.bundle, 4.0, 0.0),
        };
        let height = if thing.kind == Kind::Car { 0.35 } else { 0.0 };
        model(
            scene,
            Transform::from_xyz(thing.x, height, thing.z)
                .with_rotation(Quat::from_rotation_y(turn * std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(scale)),
            Some(thing.kind),
        );
    }

    // Boxes: ground, paths, mats and mailboxes.
    let mut slab =
        |material: &Handle<StandardMaterial>, at: Vec3, size: Vec3, marker: Option<usize>| {
            let mut entity = commands.spawn((
                OfTheDay,
                Mesh3d(art.cube.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(at).with_scale(size),
            ));
            if let Some(lot) = marker {
                entity.insert(Marker(lot));
            }
        };
    let (middle, length) = ((start + end) / 2.0, start - end + 60.0);
    slab(
        &art.grass,
        Vec3::new(0.0, -0.6, middle),
        Vec3::new(140.0, 0.2, length),
        None,
    );
    slab(
        &art.pavement,
        Vec3::new(-6.4, -0.05, middle),
        Vec3::new(3.0, 0.1, length),
        None,
    );
    slab(
        &art.grass,
        Vec3::new(-39.0, -0.1, middle),
        Vec3::new(62.2, 0.16, length),
        None,
    );
    slab(
        &art.grass,
        Vec3::new(35.0, -0.1, middle),
        Vec3::new(60.0, 0.2, length),
        None,
    );
    slab(
        &art.finish,
        Vec3::new(-1.2, 0.02, street::FINISH),
        Vec3::new(13.0, 0.06, 1.0),
        None,
    );
    for (lot, subscribes) in round.subscribers.into_iter().enumerate() {
        let z = street::lot_z(lot);
        slab(
            if subscribes { &art.lawn } else { &art.grass },
            Vec3::new(-12.0, -0.05, z),
            Vec3::new(8.2, 0.12, LOT - 0.5),
            None,
        );
        slab(
            &art.pavement,
            Vec3::new(-10.6, -0.02, z),
            Vec3::new(5.6, 0.1, 1.6),
            None,
        );
        if !subscribes {
            continue;
        }
        let porch = (street::HOUSE_FRONT + street::PORCH_EDGE) / 2.0;
        slab(
            &art.waiting,
            Vec3::new(porch, 0.03, z),
            Vec3::new(
                street::PORCH_EDGE - street::HOUSE_FRONT,
                0.06,
                street::PORCH_HALF_WIDTH * 2.0,
            ),
            Some(lot),
        );
        let mailbox = z + street::MAILBOX_Z;
        slab(
            &art.white,
            Vec3::new(street::MAILBOX_X, 0.55, mailbox),
            Vec3::new(0.12, 1.1, 0.12),
            None,
        );
        slab(
            &art.white,
            Vec3::new(street::MAILBOX_X, 1.3, mailbox),
            Vec3::new(0.75, 0.5, 0.5),
            None,
        );
        slab(
            &art.waiting,
            Vec3::new(street::MAILBOX_X, 1.72, mailbox),
            Vec3::new(0.7, 0.34, 0.12),
            Some(lot),
        );
    }
}

fn sound(commands: &mut Commands, source: &Handle<AudioSource>) {
    commands.spawn((AudioPlayer::new(source.clone()), PlaybackSettings::DESPAWN));
}

/// Turns pedalling and keys into movement, and speed into load.
fn ride(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut sensors: ResMut<Sensors>,
    round: Res<Round>,
    art: Res<Art>,
    mut day: ResMut<Day>,
    rider: Single<(&mut Rider, &mut Transform)>,
) {
    let seconds = time.delta_secs();
    let (mut rider, mut transform) = rider.into_inner();
    let pressed = |options: [KeyCode; 2]| keys.any_pressed(options);

    let gear = if keys.just_pressed(KeyCode::ArrowUp) {
        (rider.gear + 1).min(physics::GEARS.len() - 1)
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        rider.gear.saturating_sub(1)
    } else {
        rider.gear
    };
    if gear != rider.gear {
        rider.gear = gear;
        sound(&mut commands, &art.shift);
    }

    let (cadence, power) = if sensors.has_rider() {
        (sensors.cadence(), sensors.power())
    } else {
        let change =
            f32::from(keys.pressed(KeyCode::KeyW)) - f32::from(keys.pressed(KeyCode::KeyS));
        rider.keyboard_cadence =
            (rider.keyboard_cadence + change * 30.0 * seconds).clamp(0.0, 120.0);
        (Some(rider.keyboard_cadence), None)
    };

    // Lying on the ground.
    rider.safe = (rider.safe - seconds).max(0.0);
    if rider.crashed > 0.0 {
        rider.crashed -= seconds;
        rider.speed = 0.0;
        rider.cadence = 0.0;
        sensors.set_load(Some(PAUSE_LOAD));
        let fallen = (CRASH_SECONDS - rider.crashed).min(0.25) / 0.25;
        transform.rotation = Quat::from_rotation_z(-1.4 * fallen);
        if rider.crashed <= 0.0 {
            transform.rotation = Quat::IDENTITY;
            rider.safe = SAFE_SECONDS;
        }
        return;
    }

    sensors.set_load(Some(physics::trainer_load(
        cadence,
        rider.gear,
        round.effort as f32 / 100.0,
    )));
    let braking = pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let wanted = physics::wanted_speed(cadence, power, rider.gear);
    rider.speed = physics::step_speed(rider.speed, wanted, braking, seconds);
    // Without a cadence sensor, let the legs turn at a pace that fits the speed.
    rider.cadence = cadence.unwrap_or_else(|| {
        if power.is_some_and(|power| power > 0.0) {
            rider.speed / physics::speed_from_cadence(1.0, rider.gear)
        } else {
            0.0
        }
    });

    let steer = f32::from(pressed([KeyCode::ArrowRight, KeyCode::KeyD]))
        - f32::from(pressed([KeyCode::ArrowLeft, KeyCode::KeyA]));
    // A bike that stands still cannot turn.
    let steer = steer * (rider.speed / 2.5).min(1.0);
    rider.lean += (steer - rider.lean) * (1.0 - (-seconds * 10.0).exp());
    let x = transform.translation.x + rider.lean * STEER_SPEED * seconds;
    transform.translation.x = x.clamp(street::LEFTMOST, street::RIGHTMOST);
    transform.translation.z -= rider.speed * seconds;
    transform.rotation =
        Quat::from_rotation_y(-rider.lean * 0.35) * Quat::from_rotation_z(-rider.lean * 0.22);

    day.speed.add(Some(rider.speed), seconds);
    day.power.add(sensors.power(), seconds);
    day.heart_rate.add(sensors.heart_rate(), seconds);
    day.message.1 -= seconds;
}

fn traffic(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<Art>,
    round: Res<Round>,
    mut day: ResMut<Day>,
    rider: Single<&Transform, With<Rider>>,
    mut cars: Query<(Entity, &Traffic, &mut Transform), Without<Rider>>,
) {
    let seconds = time.delta_secs();
    let here = rider.translation.z;
    for (entity, car, mut transform) in &mut cars {
        transform.translation.z += car.0 * seconds;
        if transform.translation.z > here + 40.0 {
            commands.entity(entity).despawn();
        }
    }
    day.next_car -= seconds;
    if day.next_car > 0.0 || here < street::FINISH + 60.0 {
        return;
    }
    let mut random = rand::rng();
    let hurry = round.day as f32;
    day.next_car = random.random_range(5.0..10.0) - hurry * 0.5;
    let model = &art.cars[random.random_range(0..art.cars.len())];
    commands.spawn((
        OfTheDay,
        Solid(Kind::Car),
        Traffic(6.0 + hurry * 0.6),
        WorldAssetRoot(model.clone()),
        Transform::from_xyz(street::ONCOMING_X, 0.35, here - 70.0).with_scale(Vec3::splat(5.0)),
    ));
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
            rider.crashed = CRASH_SECONDS;
            round.lives = round.lives.saturating_sub(1);
            day.say("Crash!");
            sound(&mut commands, &art.smash);
            // Out of the way, so that the rider does not hit it again.
            commands.entity(entity).despawn();
            return;
        }
    }
}

fn throw_paper(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    art: Res<Art>,
    mut day: ResMut<Day>,
    rider: Single<(&Rider, &Transform)>,
) {
    let (rider, at) = *rider;
    if !keys.just_pressed(KeyCode::Space) || rider.crashed > 0.0 {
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
            velocity: street::throw(rider.speed),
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
    mut round: ResMut<Round>,
    mut day: ResMut<Day>,
    mut papers: Query<(Entity, &mut Paper, &mut Transform)>,
    mut markers: Query<(&Marker, &mut MeshMaterial3d<StandardMaterial>), Without<Paper>>,
) {
    let seconds = time.delta_secs();
    for (entity, mut paper, mut transform) in &mut papers {
        transform.rotate_x(12.0 * seconds);
        transform.rotate_z(9.0 * seconds);
        let landing = street::fly(
            &mut transform.translation,
            &mut paper.velocity,
            seconds,
            &round.subscribers,
        );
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
            Landing::Window(lot) => {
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
    let finished = at.translation.z < street::FINISH;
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
        for lot in 0..HOUSES {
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
fn settle(subscribers: &[bool; HOUSES], delivered: &[bool], angry: &[bool]) -> DayResult {
    let mut result = DayResult::default();
    for lot in (0..HOUSES).filter(|lot| subscribers[*lot]) {
        result.customers += 1;
        result.delivered += usize::from(delivered[lot]);
        result.lost += usize::from(!delivered[lot] || angry[lot]);
    }
    result
}

fn pause(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<Screen>>) {
    if keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyP]) {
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
    rider: Single<&Transform, (With<Rider>, Without<Camera3d>)>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    // Look ahead of the rider, and mostly keep the street still sideways.
    let focus = Vec3::new(
        -5.5 + rider.translation.x * 0.25,
        0.0,
        rider.translation.z - 5.5,
    );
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
}
