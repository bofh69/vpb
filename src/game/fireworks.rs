//! Fireworks for those who reach the goal at night.

use std::f32::consts::{PI, TAU};

use bevy::{audio::Volume, light::NotShadowCaster, prelude::*};
use rand::RngExt;

use super::{OfTheDay, Round};

/// How long new rockets are sent up, in seconds.
const SHOW: f32 = 20.0;
const RISE: f32 = 0.7;
const SPARKS: usize = 90;
/// Brighter than white paper, to stand out at night.
const GLOW: f32 = 4.0;
const SPARK_LIFE: f32 = 1.7;
const FLASH_LIFE: f32 = 0.5;
const FLASH: f32 = 3_000_000.0;
/// Towards the camera, to be in front of the houses.
const NEARER: f32 = 14.0;
const COLORS: [Color; 6] = [
    Color::srgb(1.0, 0.12, 0.08),
    Color::srgb(1.0, 0.65, 0.1),
    Color::srgb(0.12, 1.0, 0.2),
    Color::srgb(0.12, 0.4, 1.0),
    Color::srgb(1.0, 0.15, 0.85),
    Color::srgb(1.0, 1.0, 0.9),
];

#[derive(Resource, Default)]
pub struct Show {
    left: f32,
    next: f32,
}

#[derive(Resource)]
pub struct Powder {
    spark: Handle<Mesh>,
    colors: Vec<Handle<StandardMaterial>>,
    bang: Handle<AudioSource>,
}

/// On its way up, with the velocity and an index into the colours.
#[derive(Component)]
pub struct Rocket {
    velocity: Vec3,
    color: usize,
    age: f32,
}

#[derive(Component)]
pub struct Spark {
    velocity: Vec3,
    size: f32,
    age: f32,
}

/// Light on the street from a rocket that went off.
#[derive(Component)]
pub struct Flash(f32);

pub fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Powder {
        spark: meshes.add(
            Sphere::new(1.0)
                .mesh()
                .ico(1)
                .expect("few enough triangles"),
        ),
        colors: COLORS
            .iter()
            .map(|color| {
                materials.add(StandardMaterial {
                    base_color: (color.to_linear() * GLOW).into(),
                    unlit: true,
                    ..default()
                })
            })
            .collect(),
        bang: assets.load("sounds/firework.ogg"),
    });
}

/// Begins the show when a day ends, if there is something to celebrate.
pub fn begin(round: Res<Round>, mut show: ResMut<Show>) {
    *show = Show {
        left: if round.result.finished && round.settings.night {
            SHOW
        } else {
            0.0
        },
        next: 0.0,
    };
}

/// Sends up rockets on both sides of the summary.
pub fn launch(
    mut commands: Commands,
    time: Res<Time>,
    powder: Res<Powder>,
    mut show: ResMut<Show>,
    camera: Single<&Transform, With<Camera3d>>,
) {
    if show.left <= 0.0 {
        return;
    }
    show.left -= time.delta_secs();
    show.next -= time.delta_secs();
    if show.next > 0.0 {
        return;
    }
    let mut random = rand::rng();
    show.next = random.random_range(0.3..0.8);
    let side = if random.random_bool(0.5) { 1.0 } else { -1.0 };
    // The middle of the view is as far away as the camera's offset is long.
    let middle = camera.translation
        + camera.forward() * (super::camera_offset().length() - NEARER)
        + camera.right() * side * random.random_range(11.5..15.5);
    let goal = middle + camera.up() * random.random_range(-1.0..7.0);
    let start = middle - camera.up() * 12.0;
    let color = random.random_range(0..COLORS.len());
    let velocity = (goal - start) / RISE;
    commands.spawn((
        OfTheDay,
        NotShadowCaster,
        Rocket {
            velocity,
            color,
            age: 0.0,
        },
        Mesh3d(powder.spark.clone()),
        MeshMaterial3d(powder.colors[5].clone()),
        streak(start, velocity, 0.09),
    ));
}

pub fn fly(
    mut commands: Commands,
    time: Res<Time>,
    powder: Res<Powder>,
    mut rockets: Query<(Entity, &mut Rocket, &mut Transform), Without<Spark>>,
    mut sparks: Query<(Entity, &mut Spark, &mut Transform), Without<Rocket>>,
    mut flashes: Query<(Entity, &mut Flash, &mut PointLight)>,
) {
    let seconds = time.delta_secs();
    for (entity, mut rocket, mut transform) in &mut rockets {
        transform.translation += rocket.velocity * seconds;
        rocket.age += seconds;
        if rocket.age >= RISE {
            commands.entity(entity).despawn();
            explode(&mut commands, &powder, transform.translation, rocket.color);
        }
    }
    for (entity, mut spark, mut transform) in &mut sparks {
        spark.age += seconds;
        if spark.age >= SPARK_LIFE {
            commands.entity(entity).despawn();
            continue;
        }
        // Slowed down by the air, and then falling.
        spark.velocity *= (-1.8 * seconds).exp();
        spark.velocity.y -= 3.0 * seconds;
        let left = 1.0 - spark.age / SPARK_LIFE;
        let at = transform.translation + spark.velocity * seconds;
        *transform = streak(at, spark.velocity, spark.size * left.sqrt());
    }
    for (entity, mut flash, mut light) in &mut flashes {
        flash.0 += seconds;
        light.intensity = FLASH * (1.0 - flash.0 / FLASH_LIFE).max(0.0);
        if flash.0 >= FLASH_LIFE {
            commands.entity(entity).despawn();
        }
    }
}

/// Something glowing that moves so fast that it looks long.
fn streak(at: Vec3, velocity: Vec3, size: f32) -> Transform {
    let length = size + velocity.length() * 0.05;
    Transform::from_translation(at)
        .with_rotation(Quat::from_rotation_arc(
            Vec3::Y,
            velocity.normalize_or(Vec3::Y),
        ))
        .with_scale(Vec3::new(size, length, size))
}

/// Directions spread evenly over a ball.
fn directions(count: usize) -> impl Iterator<Item = Vec3> {
    (0..count).map(move |i| {
        let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
        let turn = i as f32 * PI * (3.0 - 5.0_f32.sqrt()) % TAU;
        let radius = (1.0 - y * y).sqrt();
        Vec3::new(radius * turn.cos(), y, radius * turn.sin())
    })
}

fn explode(commands: &mut Commands, powder: &Powder, at: Vec3, color: usize) {
    let mut random = rand::rng();
    // Every other spark may have a second colour.
    let other = if random.random_bool(0.5) {
        random.random_range(0..COLORS.len())
    } else {
        color
    };
    let speed = random.random_range(7.0..11.0);
    for (i, direction) in directions(SPARKS).enumerate() {
        let color = if i % 2 == 0 { color } else { other };
        let size = random.random_range(0.07..0.12);
        let velocity = direction * speed * random.random_range(0.8..1.1);
        commands.spawn((
            OfTheDay,
            NotShadowCaster,
            Spark {
                velocity,
                size,
                age: 0.0,
            },
            Mesh3d(powder.spark.clone()),
            MeshMaterial3d(powder.colors[color].clone()),
            streak(at, velocity, size),
        ));
    }
    // The burst is drawn close to the camera; this is where it seems to be.
    let ground = at - super::camera_offset().normalize() * NEARER;
    commands.spawn((
        OfTheDay,
        Flash(0.0),
        PointLight {
            color: COLORS[color],
            intensity: FLASH,
            range: 25.0,
            ..default()
        },
        Transform::from_translation(ground + Vec3::Y * 7.0),
    ));
    commands.spawn((
        AudioPlayer::new(powder.bang.clone()),
        PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(random.random_range(0.35..0.7)))
            .with_speed(random.random_range(0.85..1.15)),
    ));
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// Runs a summary, and gives the most rockets and sparks seen at once, and
    /// how many are left at the end.
    fn run(finished: bool, night: bool) -> (usize, usize, usize) {
        let mut round = Round::default();
        round.result.finished = finished;
        round.settings.night = night;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(round)
            .init_resource::<Show>()
            .insert_resource(Powder {
                spark: default(),
                colors: vec![default(); COLORS.len()],
                bang: default(),
            })
            .add_systems(Startup, begin)
            .add_systems(Update, (launch, fly).chain());
        app.world_mut().spawn((
            Camera3d::default(),
            Transform::from_translation(super::super::camera_offset())
                .looking_at(Vec3::ZERO, Vec3::Y),
        ));
        let (mut rockets, mut sparks, mut left) = (0, 0, 0);
        for _ in 0..((SHOW + 4.0) / 0.05) as usize {
            app.update();
            let world = app.world_mut();
            let flying = world.query::<&Rocket>().iter(world).count();
            let burning = world.query::<&Spark>().iter(world).count();
            let flashes = world.query::<&Flash>().iter(world).count();
            rockets = rockets.max(flying);
            sparks = sparks.max(burning);
            left = flying + burning + flashes;
        }
        (rockets, sparks, left)
    }

    #[test]
    fn only_at_the_goal_and_at_night() {
        let (rockets, sparks, left) = run(true, true);
        assert!(rockets > 0);
        assert!((SPARKS..SPARKS * 10).contains(&sparks), "{sparks}");
        assert_eq!(left, 0, "everything burns out");
        assert_eq!(run(true, false), (0, 0, 0));
        assert_eq!(run(false, true), (0, 0, 0));
    }

    #[test]
    fn sparks_go_in_all_directions() {
        let sum: Vec3 = directions(SPARKS).sum();
        assert!(sum.length() < 1.0);
        assert!(directions(SPARKS).all(|direction| direction.is_normalized()));
    }
}
