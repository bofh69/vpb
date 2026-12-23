//! Broken windows, and what those who live behind them think about it.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::{asset::RenderAssetUsages, light::NotShadowCaster, mesh::PrimitiveTopology, prelude::*};
use rand::RngExt;

use super::{
    OfTheDay,
    night::Lamps,
    street::{self, Window},
    terrain::Terrain,
};

/// Just in front of the glass, which sits a bit into the wall.
const GLASS_X: f32 = street::HOUSE_X + 2.83;
const SPLINTERS: usize = 16;
const SPLINTER_LIFE: f32 = 2.0;
/// It takes a moment to get to the window.
const SURPRISE: f32 = 0.35;
const REACHING: f32 = 0.3;
/// Drawn larger than life, like the rider.
const ARM_SIZE: f32 = 2.6;

#[derive(Resource)]
pub struct WindowArt {
    cube: Handle<Mesh>,
    ball: Handle<Mesh>,
    limb: Handle<Mesh>,
    /// What is left of the glass in a window of size 1.
    edges: Handle<Mesh>,
    splinter: Handle<Mesh>,
    dark: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    skins: Vec<Handle<StandardMaterial>>,
    sleeves: Vec<Handle<StandardMaterial>>,
}

/// A flying piece of glass.
#[derive(Component)]
pub struct Splinter {
    velocity: Vec3,
    floor: f32,
    age: f32,
}

#[derive(Component)]
pub struct Arm {
    age: f32,
    /// Where the shoulder is once the arm is out.
    x: f32,
}

/// The part of an arm that shakes.
#[derive(Component)]
pub struct Forearm;

/// Triangles that are seen from both sides. They have all that other models
/// have, so that they can be drawn at once, without preparing the graphics card.
fn flat(mut corners: Vec<[f32; 3]>) -> Mesh {
    let front = corners.len();
    corners.extend_from_within(..);
    corners[front..].reverse();
    let normals: Vec<[f32; 3]> = (0..corners.len())
        .map(|i| [if i < front { 1.0 } else { -1.0 }, 0.0, 0.0])
        .collect();
    let places = vec![[0.0, 0.0]; corners.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, places)
}

/// Jagged pieces along the edges of a square with sides of 1.
fn jagged() -> Vec<[f32; 3]> {
    const DEPTHS: [f32; 5] = [0.3, 0.12, 0.22, 0.38, 0.16];
    let steps = DEPTHS.len();
    let mut corners = Vec::new();
    for side in 0..4 {
        let turn = Vec2::from_angle(side as f32 * FRAC_PI_2);
        for i in 0..steps {
            let from = i as f32 / steps as f32 - 0.5;
            let to = (i + 1) as f32 / steps as f32 - 0.5;
            let depth = DEPTHS[(i + side * 2) % steps];
            let point = [
                Vec2::new(from, -0.5),
                Vec2::new(to, -0.5),
                Vec2::new((from + to * 2.0) / 3.0, depth - 0.5),
            ];
            corners.extend(point.map(|point| {
                let point = turn.rotate(point);
                [0.0, point.y, point.x]
            }));
        }
    }
    corners
}

pub fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |red, green, blue| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(red, green, blue),
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let skins = vec![
        paint(0.87, 0.65, 0.5),
        paint(0.6, 0.4, 0.28),
        paint(0.4, 0.26, 0.18),
    ];
    let sleeves = vec![
        paint(0.95, 0.95, 0.9),
        paint(0.75, 0.2, 0.5),
        paint(0.95, 0.75, 0.15),
        paint(0.2, 0.65, 0.7),
    ];
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.92, 1.0),
        unlit: true,
        ..default()
    });
    let dark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.02, 0.03),
        unlit: true,
        ..default()
    });
    commands.insert_resource(WindowArt {
        cube: meshes.add(Cuboid::default()),
        ball: meshes.add(Sphere::new(1.0)),
        limb: meshes.add(Cylinder::new(1.0, 1.0)),
        edges: meshes.add(flat(jagged())),
        splinter: meshes.add(flat(vec![
            [0.0, -0.5, -0.4],
            [0.0, -0.2, 0.5],
            [0.0, 0.6, 0.0],
        ])),
        dark,
        glass,
        skins,
        sleeves,
    });
}

/// Breaks a window, where the house stands in the middle of its lot.
pub fn smash(
    commands: &mut Commands,
    art: &WindowArt,
    lamps: &Lamps,
    terrain: &Terrain,
    lot: usize,
    window: Window,
) {
    let mut random = rand::rng();
    let z = street::lot_z(lot);
    let ground = terrain.height(z);
    let size = window.half_size() * 2.0;
    let middle = Vec3::new(GLASS_X, ground + window.height(), z + window.along);
    commands.spawn((
        OfTheDay,
        NotShadowCaster,
        Mesh3d(art.cube.clone()),
        MeshMaterial3d(art.dark.clone()),
        Transform::from_translation(middle).with_scale(Vec3::new(0.02, size.y, size.x)),
    ));
    commands.spawn((
        OfTheDay,
        NotShadowCaster,
        Mesh3d(art.edges.clone()),
        MeshMaterial3d(art.glass.clone()),
        Transform::from_translation(middle + Vec3::X * 0.02)
            .with_scale(Vec3::new(1.0, size.y, size.x)),
    ));
    // At night, somebody turns on the light to see what happened.
    commands.spawn((
        OfTheDay,
        lamps.porch(),
        Transform::from_translation(middle + Vec3::new(1.8, 1.0, 0.8)),
    ));
    for _ in 0..SPLINTERS {
        let at = Vec3::new(
            0.1,
            random.random_range(-0.4..0.4) * size.y,
            random.random_range(-0.4..0.4) * size.x,
        );
        commands.spawn((
            OfTheDay,
            Splinter {
                velocity: Vec3::new(
                    random.random_range(1.0..4.0),
                    random.random_range(0.0..3.5),
                    random.random_range(-2.0..2.0),
                ),
                floor: ground + 0.06,
                age: 0.0,
            },
            Mesh3d(art.splinter.clone()),
            MeshMaterial3d(art.glass.clone()),
            Transform::from_translation(middle + at)
                .with_rotation(Quat::from_rotation_x(random.random_range(0.0..TAU)))
                .with_scale(Vec3::splat(random.random_range(0.25..0.6))),
        ));
    }
    let skin = &art.skins[random.random_range(0..art.skins.len())];
    let sleeve = &art.sleeves[random.random_range(0..art.sleeves.len())];
    spawn_arm(commands, art, middle - Vec3::Y * size.y * 0.2, skin, sleeve);
}

fn spawn_arm(
    commands: &mut Commands,
    art: &WindowArt,
    shoulder: Vec3,
    skin: &Handle<StandardMaterial>,
    sleeve: &Handle<StandardMaterial>,
) {
    let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3, size: Vec3| {
        (
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(size),
        )
    };
    let along_x = Quat::from_rotation_z(FRAC_PI_2);
    commands
        .spawn((
            OfTheDay,
            Arm {
                age: 0.0,
                x: shoulder.x,
            },
            Transform::from_translation(shoulder).with_scale(Vec3::splat(ARM_SIZE)),
            Visibility::Hidden,
        ))
        .with_children(|arm| {
            // The upper arm goes straight out, with the elbow at its end.
            let mut upper = part(
                &art.limb,
                sleeve,
                Vec3::new(0.2, 0.0, 0.0),
                Vec3::new(0.09, 0.4, 0.09),
            );
            upper.2.rotation = along_x;
            arm.spawn(upper);
            arm.spawn(part(
                &art.ball,
                sleeve,
                Vec3::new(0.4, 0.0, 0.0),
                Vec3::splat(0.092),
            ));
            arm.spawn((
                Forearm,
                Transform::from_xyz(0.4, 0.0, 0.0),
                Visibility::default(),
            ))
            .with_children(|forearm| {
                for (mesh, material, at, size) in [
                    (
                        &art.limb,
                        sleeve,
                        Vec3::Y * 0.1,
                        Vec3::new(0.085, 0.2, 0.085),
                    ),
                    (
                        &art.limb,
                        skin,
                        Vec3::Y * 0.27,
                        Vec3::new(0.058, 0.2, 0.058),
                    ),
                    // A fist with its thumb.
                    (&art.cube, skin, Vec3::Y * 0.44, Vec3::new(0.17, 0.17, 0.19)),
                    (
                        &art.cube,
                        skin,
                        Vec3::new(0.1, 0.43, 0.02),
                        Vec3::new(0.05, 0.06, 0.15),
                    ),
                ] {
                    forearm.spawn(part(mesh, material, at, size));
                }
            });
        });
}

pub fn animate(
    mut commands: Commands,
    time: Res<Time>,
    mut splinters: Query<(Entity, &mut Splinter, &mut Transform), (Without<Arm>, Without<Forearm>)>,
    mut arms: Query<(&mut Arm, &mut Transform, &mut Visibility, &Children), Without<Forearm>>,
    mut forearms: Query<&mut Transform, With<Forearm>>,
) {
    let seconds = time.delta_secs();
    for (entity, mut splinter, mut transform) in &mut splinters {
        splinter.age += seconds;
        if splinter.age > SPLINTER_LIFE {
            commands.entity(entity).despawn();
        } else if transform.translation.y > splinter.floor {
            splinter.velocity.y -= 9.8 * seconds;
            transform.translation += splinter.velocity * seconds;
            transform.translation.y = transform.translation.y.max(splinter.floor);
            transform.rotate_y(9.0 * seconds);
            transform.rotate_x(7.0 * seconds);
        }
    }
    for (mut arm, mut transform, mut visibility, children) in &mut arms {
        arm.age += seconds;
        let out = ((arm.age - SURPRISE) / REACHING).clamp(0.0, 1.0);
        visibility.set_if_neq(if out > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        // Comes out of the dark, which hides what is behind it.
        transform.translation.x = arm.x - (1.0 - out) * 0.9 * ARM_SIZE;
        let shaking = (arm.age * 17.0).sin();
        transform.rotation = Quat::from_rotation_z(0.12 + shaking * 0.06);
        for child in children {
            if let Ok(mut forearm) = forearms.get_mut(*child) {
                forearm.rotation = Quat::from_rotation_z(
                    // It comes out with the fist first.
                    -FRAC_PI_2 * (1.0 - out) + (-0.35 + shaking * 0.4) * out,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_is_left_along_the_edges_only() {
        let corners = jagged();
        assert_eq!(corners.len() % 3, 0);
        assert!(corners.iter().all(|[x, y, z]| {
            *x == 0.0 && y.abs() <= 0.501 && z.abs() <= 0.501 && y.abs().max(z.abs()) > 0.1
        }));
    }
}
