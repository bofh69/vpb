//! The bike and its rider, built from simple shapes.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::Rider;

const WHEEL_RADIUS: f32 = 0.34;
const FRONT_HUB: Vec3 = Vec3::new(0.0, WHEEL_RADIUS, -0.55);
const REAR_HUB: Vec3 = Vec3::new(0.0, WHEEL_RADIUS, 0.5);
const CRANK: Vec3 = Vec3::new(0.0, 0.3, 0.05);
const CRANK_LENGTH: f32 = 0.16;
const SEAT: Vec3 = Vec3::new(0.0, 0.94, 0.27);
const BARS: Vec3 = Vec3::new(0.0, 1.02, -0.42);
const HIP: Vec3 = Vec3::new(0.0, 1.0, 0.24);
const SHOULDER: Vec3 = Vec3::new(0.0, 1.48, -0.06);
const THIGH: f32 = 0.45;
const SHIN: f32 = 0.45;
/// Drawn a bit larger than life, to be easy to see.
pub const SIZE: f32 = 1.35;

#[derive(Component)]
pub struct Wheel;

/// A part between two joints of a leg.
#[derive(Component, Clone, Copy)]
pub struct LegPart {
    /// -1 for the left leg, 1 for the right.
    side: f32,
    part: Part,
}

#[derive(Clone, Copy)]
enum Part {
    Thigh,
    Shin,
    Shoe,
    Crank,
}

/// Places a cylinder of height 1 between two points.
fn between(a: Vec3, b: Vec3) -> Transform {
    let along = b - a;
    Transform {
        translation: (a + b) / 2.0,
        rotation: Quat::from_rotation_arc(Vec3::Y, along.normalize_or(Vec3::Y)),
        scale: Vec3::new(1.0, along.length(), 1.0),
    }
}

/// Hip, knee and pedal for a leg with the crank at `angle`.
fn leg(side: f32, angle: f32) -> [Vec3; 3] {
    let angle = if side > 0.0 { angle } else { angle + PI };
    let hip = HIP + Vec3::X * side * 0.09;
    let pedal =
        CRANK + Vec3::X * side * 0.13 + Vec3::new(0.0, angle.cos(), -angle.sin()) * CRANK_LENGTH;
    let line = pedal - hip;
    let length = line.length().min(THIGH + SHIN - 0.001);
    // The law of cosines gives how far the knee is from the line.
    let along = (THIGH * THIGH - SHIN * SHIN + length * length) / (2.0 * length);
    let out = (THIGH * THIGH - along * along).max(0.0).sqrt();
    let direction = line.normalize();
    let forward = Vec3::X.cross(direction).normalize();
    let forward = if forward.z > 0.0 { -forward } else { forward };
    [hip, hip + direction * along + forward * out, pedal]
}

impl LegPart {
    fn place(self, angle: f32) -> Transform {
        let [hip, knee, pedal] = leg(self.side, angle);
        match self.part {
            Part::Thigh => between(hip, knee),
            Part::Shin => between(knee, pedal),
            Part::Shoe => Transform::from_translation(pedal + Vec3::new(0.0, 0.02, -0.04)),
            Part::Crank => between(CRANK + Vec3::X * self.side * 0.06, pedal),
        }
    }
}

pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Entity {
    let mut paint = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.7,
            ..default()
        })
    };
    let frame = paint(Color::srgb(0.85, 0.1, 0.12));
    let black = paint(Color::srgb(0.05, 0.05, 0.06));
    let metal = paint(Color::srgb(0.7, 0.72, 0.75));
    let shirt = paint(Color::srgb(0.98, 0.75, 0.1));
    let jeans = paint(Color::srgb(0.15, 0.25, 0.55));
    let skin = paint(Color::srgb(0.87, 0.65, 0.5));
    let bag = paint(Color::srgb(0.9, 0.88, 0.8));

    let tube = meshes.add(Cylinder::new(0.022, 1.0));
    let limb = meshes.add(Cylinder::new(0.065, 1.0));
    let arm = meshes.add(Cylinder::new(0.045, 1.0));
    let joint = meshes.add(Sphere::new(0.066));

    let mut parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>, Transform)> = Vec::new();
    let head_tube = Vec3::new(0.0, 0.86, -0.36);
    for (a, b) in [
        (CRANK, SEAT),
        (CRANK, head_tube),
        (Vec3::new(0.0, 0.8, 0.2), head_tube),
        (REAR_HUB, CRANK),
        (REAR_HUB, Vec3::new(0.0, 0.8, 0.2)),
        (FRONT_HUB, head_tube),
        (head_tube, BARS),
    ] {
        parts.push((tube.clone(), frame.clone(), between(a, b)));
    }
    let bar_end = |side: f32| BARS + Vec3::new(side * 0.27, 0.0, 0.05);
    parts.push((
        tube.clone(),
        black.clone(),
        between(bar_end(-1.0), bar_end(1.0)),
    ));
    parts.push((
        meshes.add(Cuboid::new(0.14, 0.06, 0.28)),
        black.clone(),
        Transform::from_translation(SEAT),
    ));
    // The rider's body.
    parts.push((
        meshes.add(Capsule3d::new(0.15, 0.36)),
        shirt.clone(),
        between(HIP, SHOULDER).with_scale(Vec3::ONE),
    ));
    for side in [-1.0, 1.0] {
        let shoulder = SHOULDER + Vec3::X * side * 0.17;
        let elbow = shoulder.lerp(bar_end(side), 0.5) + Vec3::new(side * 0.06, -0.08, 0.02);
        parts.push((arm.clone(), shirt.clone(), between(shoulder, elbow)));
        parts.push((arm.clone(), skin.clone(), between(elbow, bar_end(side))));
    }
    let head = Vec3::new(0.0, 1.76, -0.14);
    parts.push((
        meshes.add(Sphere::new(0.135)),
        skin,
        Transform::from_translation(head),
    ));
    parts.push((
        meshes.add(Sphere::new(0.15)),
        frame,
        Transform::from_translation(head + Vec3::Y * 0.05).with_scale(Vec3::new(1.0, 0.8, 1.05)),
    ));
    parts.push((
        meshes.add(Cuboid::new(0.2, 0.025, 0.16)),
        black.clone(),
        Transform::from_translation(head + Vec3::new(0.0, 0.05, -0.18)),
    ));
    // The newspaper bag.
    parts.push((
        meshes.add(Cuboid::new(0.16, 0.3, 0.38)),
        bag,
        Transform::from_xyz(-0.24, 1.02, 0.2),
    ));

    let tyre = meshes.add(Torus {
        minor_radius: 0.03,
        major_radius: WHEEL_RADIUS - 0.03,
    });
    let spoke = meshes.add(Cuboid::new(0.015, 0.012, (WHEEL_RADIUS - 0.03) * 2.0));
    let shoe = meshes.add(Cuboid::new(0.09, 0.07, 0.24));

    commands
        .spawn((
            Rider::default(),
            Transform::from_scale(Vec3::splat(SIZE)),
            Visibility::default(),
        ))
        .with_children(|bike| {
            for (mesh, material, transform) in parts {
                bike.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform));
            }
            for hub in [FRONT_HUB, REAR_HUB] {
                bike.spawn((
                    Wheel,
                    Transform::from_translation(hub),
                    Visibility::default(),
                ))
                .with_children(|wheel| {
                    wheel.spawn((
                        Mesh3d(tyre.clone()),
                        MeshMaterial3d(black.clone()),
                        Transform::from_rotation(Quat::from_rotation_z(FRAC_PI_2)),
                    ));
                    for i in 0..4 {
                        wheel.spawn((
                            Mesh3d(spoke.clone()),
                            MeshMaterial3d(metal.clone()),
                            Transform::from_rotation(Quat::from_rotation_x(PI * i as f32 / 4.0)),
                        ));
                    }
                });
            }
            for side in [-1.0, 1.0] {
                for (part, mesh, material) in [
                    (Part::Thigh, &limb, &jeans),
                    (Part::Shin, &limb, &jeans),
                    (Part::Shoe, &shoe, &black),
                    (Part::Crank, &tube, &metal),
                ] {
                    let part = LegPart { side, part };
                    bike.spawn((
                        part,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        part.place(0.0),
                    ));
                }
                bike.spawn((
                    Mesh3d(joint.clone()),
                    MeshMaterial3d(jeans.clone()),
                    Transform::from_translation(HIP + Vec3::X * side * 0.09),
                ));
            }
        })
        .id()
}

/// Turns the wheels and the pedals.
pub fn animate(
    time: Res<Time>,
    rider: Single<(&Rider, &mut Visibility)>,
    mut wheels: Query<&mut Transform, (With<Wheel>, Without<LegPart>)>,
    mut legs: Query<(&LegPart, &mut Transform), Without<Wheel>>,
    mut crank: Local<f32>,
) {
    let seconds = time.delta_secs();
    let (rider, mut visibility) = rider.into_inner();
    // Blinks while it cannot crash.
    visibility.set_if_neq(if rider.safe % 0.3 > 0.15 {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    for mut wheel in &mut wheels {
        wheel.rotate_x(-rider.speed / (WHEEL_RADIUS * SIZE) * seconds);
    }
    *crank = (*crank + rider.cadence / 60.0 * TAU * seconds) % TAU;
    for (part, mut transform) in &mut legs {
        *transform = part.place(*crank);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legs_reach_the_pedals_and_knees_bend_forward() {
        for step in 0..36 {
            for side in [-1.0, 1.0] {
                let [hip, knee, pedal] = leg(side, TAU * step as f32 / 36.0);
                assert!((hip.distance(knee) - THIGH).abs() < 0.01);
                assert!((knee.distance(pedal) - SHIN).abs() < 0.02);
                assert!(knee.z <= hip.lerp(pedal, 0.5).z + 0.01);
            }
        }
    }
}
