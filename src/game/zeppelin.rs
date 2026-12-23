//! A zeppelin that now and then crosses the sky by day.

use std::{f32::consts::FRAC_PI_2, ops::Range};

use bevy::prelude::*;
use rand::RngExt;

use super::{OfTheDay, Round, camera_offset};

/// Seconds until the first one of the day, and between them.
const FIRST: Range<f32> = 8.0..40.0;
const BETWEEN: Range<f32> = 50.0..110.0;
/// How fast it crosses the view, in metres per second.
const SPEED: f32 = 3.2;
/// Half the way across, from out of sight to out of sight.
const HALF_WAY: f32 = 26.0;
/// How far above the middle of the view it flies, which is above the houses.
const UP: Range<f32> = 5.8..6.6;
/// Towards the camera, to be in the air.
const NEARER: f32 = 14.0;
const LENGTH: f32 = 10.0;
const RADIUS: f32 = 1.3;

/// When the next one comes.
#[derive(Resource, Default)]
pub struct Sky {
    next: f32,
}

#[derive(Component)]
pub struct Zeppelin {
    /// Across the view, compared to the camera.
    velocity: Vec3,
    /// It keeps up with the rider, but takes its time.
    along: Vec3,
    pub age: f32,
}

#[derive(Component)]
pub struct Propeller;

#[derive(Resource)]
pub struct ZeppelinArt {
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>, Transform)>,
    propeller: (Handle<Mesh>, Handle<StandardMaterial>),
}

pub fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |red, green, blue| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(red, green, blue),
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    let silver = paint(0.86, 0.88, 0.92);
    let red = paint(0.85, 0.15, 0.12);
    let dark = paint(0.2, 0.2, 0.24);
    let cube = meshes.add(Cuboid::default());
    let along = Quat::from_rotation_x(FRAC_PI_2);
    // It flies towards negative z.
    let mut parts = vec![
        (
            meshes.add(Sphere::new(1.0)),
            silver,
            Transform::from_scale(Vec3::new(RADIUS, RADIUS, LENGTH / 2.0)),
        ),
        (
            meshes.add(Cylinder::new(RADIUS * 1.01, 0.9)),
            red.clone(),
            Transform::from_rotation(along),
        ),
        (
            cube.clone(),
            dark.clone(),
            Transform::from_xyz(0.0, -RADIUS - 0.15, -0.8).with_scale(Vec3::new(0.6, 0.5, 2.0)),
        ),
    ];
    for turn in 0..4 {
        let around = Quat::from_rotation_z(turn as f32 * FRAC_PI_2);
        parts.push((
            cube.clone(),
            red.clone(),
            Transform::from_translation(around * Vec3::Y * 0.95 + Vec3::Z * LENGTH * 0.41)
                .with_rotation(around)
                .with_scale(Vec3::new(0.1, 1.3, 1.3)),
        ));
    }
    commands.insert_resource(ZeppelinArt {
        parts,
        propeller: (cube, dark),
    });
}

/// At the start of a day.
pub fn begin(mut sky: ResMut<Sky>) {
    sky.next = rand::rng().random_range(FIRST);
}

/// Sends one off when it is time, which it never is at night.
pub fn launch(
    mut commands: Commands,
    time: Res<Time>,
    round: Res<Round>,
    art: Res<ZeppelinArt>,
    mut sky: ResMut<Sky>,
    camera: Single<&Transform, With<Camera3d>>,
) {
    if round.settings.night {
        return;
    }
    sky.next -= time.delta_secs();
    if sky.next > 0.0 {
        return;
    }
    let mut random = rand::rng();
    sky.next = random.random_range(BETWEEN);
    let side = if random.random_bool(0.5) { 1.0 } else { -1.0 };
    let direction = camera.right() * side;
    let middle = camera.translation
        + camera.forward() * (camera_offset().length() - NEARER)
        + camera.up() * random.random_range(UP);
    commands
        .spawn((
            OfTheDay,
            Zeppelin {
                velocity: direction * SPEED,
                along: Vec3::ZERO,
                age: 0.0,
            },
            Transform::from_translation(middle - direction * HALF_WAY)
                .looking_to(direction, Vec3::Y),
            Visibility::default(),
        ))
        .with_children(|zeppelin| {
            for (mesh, material, transform) in &art.parts {
                zeppelin.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    *transform,
                ));
            }
            for side in [-1.0, 1.0] {
                zeppelin.spawn((
                    Propeller,
                    Mesh3d(art.propeller.0.clone()),
                    MeshMaterial3d(art.propeller.1.clone()),
                    Transform::from_xyz(side * 0.75, -RADIUS - 0.05, 0.3)
                        .with_scale(Vec3::new(0.12, 1.0, 0.06)),
                ));
            }
        });
}

pub fn fly(
    mut commands: Commands,
    time: Res<Time>,
    camera: Single<&Transform, With<Camera3d>>,
    mut zeppelins: Query<(Entity, &mut Zeppelin, &mut Transform), Without<Camera3d>>,
    mut propellers: Query<&mut Transform, (With<Propeller>, Without<Zeppelin>, Without<Camera3d>)>,
    mut before: Local<Option<Vec3>>,
) {
    let seconds = time.delta_secs();
    let here = camera.translation;
    let moved = here - before.replace(here).unwrap_or(here);
    if seconds <= 0.0 {
        return;
    }
    // It does not care about steering.
    let ahead = moved.with_x(0.0) / seconds;
    for (entity, mut zeppelin, mut transform) in &mut zeppelins {
        if zeppelin.age == 0.0 {
            zeppelin.along = ahead;
        }
        zeppelin.age += seconds;
        let share = 1.0 - (-seconds / 0.8).exp();
        let change = (ahead - zeppelin.along) * share;
        zeppelin.along += change;
        let bob = Vec3::Y * (zeppelin.age * 0.9).sin() * 0.12;
        transform.translation += (zeppelin.velocity + zeppelin.along + bob) * seconds;
        let from_camera = transform.translation - here;
        let across = from_camera.dot(*camera.right());
        let up = from_camera.dot(*camera.up());
        let leaving = across * zeppelin.velocity.dot(*camera.right()) > 0.0;
        if (leaving && across.abs() > HALF_WAY) || across.abs() > 60.0 || up.abs() > 40.0 {
            commands.entity(entity).despawn();
        }
    }
    for mut propeller in &mut propellers {
        propeller.rotate_z(25.0 * seconds);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;

    const STEP: f32 = 0.05;

    /// Rides for two minutes. Gives where the zeppelins were in the view, to
    /// the right and up from its middle.
    fn ride(night: bool, speed: f32, slope: f32) -> Vec<Vec2> {
        let mut round = Round::default();
        round.settings.night = night;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                STEP,
            )))
            .insert_resource(round)
            .init_resource::<Sky>()
            .insert_resource(ZeppelinArt {
                parts: Vec::new(),
                propeller: default(),
            })
            .add_systems(Startup, begin)
            .add_systems(Update, (launch, fly).chain());
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_translation(camera_offset()).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        let mut places = Vec::new();
        for step in 0..(120.0 / STEP) as usize {
            let mut view = app.world_mut().get_mut::<Transform>(camera).unwrap();
            // Up and down every now and then, and at another speed there.
            let uphill = if step / 200 % 2 == 0 { 1.0 } else { -1.0 };
            let speed = speed * (1.0 - uphill * slope);
            view.translation.z -= speed * STEP;
            view.translation.y += speed * uphill * slope * STEP;
            let view = *view;
            app.update();
            let world = app.world_mut();
            let mut zeppelins = world.query_filtered::<&Transform, With<Zeppelin>>();
            for zeppelin in zeppelins.iter(world) {
                let place = zeppelin.translation - view.translation;
                places.push(Vec2::new(place.dot(*view.right()), place.dot(*view.up())));
            }
        }
        places
    }

    #[test]
    fn it_crosses_the_view_at_the_top() {
        for (speed, slope) in [(0.0, 0.0), (6.0, 0.0), (11.0, 0.0), (7.0, 0.2)] {
            let places = ride(false, speed, slope);
            let seen = |x: f32| places.iter().any(|place| (place.x - x).abs() < 1.0);
            assert!(seen(-17.0) && seen(0.0) && seen(17.0), "at {speed} m/s");
            assert!(places.iter().all(|place| (3.5..9.0).contains(&place.y)));
            // Now and then, and not all the time.
            assert!((places.len() as f32 * STEP) < 60.0);
        }
    }

    #[test]
    fn it_stays_at_home_at_night() {
        assert!(ride(true, 6.0, 0.0).is_empty());
    }
}
