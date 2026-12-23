//! Cats that stroll around some of the houses.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;
use rand::RngExt;

use super::{
    OfTheDay, Rider,
    street::{self, Front},
    terrain::Terrain,
};

/// How many of the houses have a cat.
const SHARE: f64 = 0.22;
/// In metres per second.
const PACE: f32 = 1.1;
/// It sits and waits until the rider is this close, or it would have gone
/// behind the house before anybody sees it.
const NOTICED: f32 = 24.0;
/// The walk goes along this in front of the house, past the bushes.
const FRONT_X: f32 = -11.4;
const BACK_X: f32 = -20.9;
/// Drawn larger than life, like the rider.
const SIZE: f32 = 1.9;
const HIP: Vec3 = Vec3::new(0.0, 0.24, 0.17);
/// How much the front of a sitting cat is raised, in radians.
const SITTING: f32 = 0.65;

#[derive(Component)]
pub struct Cat {
    lot: usize,
    walk: Walk,
    /// How far along the walk it is, in metres.
    along: f32,
    /// 1 or -1.
    way: f32,
    walking: bool,
    /// Until it changes its mind.
    left: f32,
    /// From 0, standing, to 1.
    sitting: f32,
    stride: f32,
}

/// What a cat consists of. All but the body are parts of that.
#[derive(Component)]
pub enum Part {
    Body,
    /// The number says when in a stride it moves.
    FrontLeg(f32),
    HindLeg(f32),
    Tail,
}

/// The way around a house.
#[derive(Clone, Copy, Debug)]
struct Walk {
    /// Half its length along the street.
    half: f32,
}

impl Walk {
    fn around(front: &Front) -> Self {
        // The foundation is as wide as most of the houses.
        Self {
            half: front.half_width().max(4.8) + 0.8,
        }
    }

    fn length(self) -> f32 {
        2.0 * (2.0 * self.half + FRONT_X - BACK_X)
    }

    /// The place and the direction, along x and z, with z compared to the
    /// middle of the house. It begins behind the house, on the side that is
    /// seen first, and continues along that side and then the front.
    fn at(self, along: f32) -> (Vec2, Vec2) {
        let along = along.rem_euclid(self.length());
        let side = FRONT_X - BACK_X;
        let front = 2.0 * self.half;
        if along < side {
            (Vec2::new(BACK_X + along, self.half), Vec2::X)
        } else if along < side + front {
            let along = along - side;
            (Vec2::new(FRONT_X, self.half - along), Vec2::NEG_Y)
        } else if along < 2.0 * side + front {
            let along = along - side - front;
            (Vec2::new(FRONT_X - along, -self.half), Vec2::NEG_X)
        } else {
            let along = along - 2.0 * side - front;
            (Vec2::new(BACK_X, along - self.half), Vec2::Y)
        }
    }
}

struct Fur {
    main: Handle<StandardMaterial>,
    stripes: Handle<StandardMaterial>,
}

#[derive(Resource)]
pub struct CatArt {
    cube: Handle<Mesh>,
    furs: Vec<Fur>,
    pale: Handle<StandardMaterial>,
    eyes: Handle<StandardMaterial>,
}

pub fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |red, green, blue| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(red, green, blue),
            perceptual_roughness: 0.9,
            ..default()
        })
    };
    let furs = [
        ([0.93, 0.52, 0.16], [0.7, 0.32, 0.08]),
        ([0.13, 0.13, 0.15], [0.13, 0.13, 0.15]),
        ([0.55, 0.56, 0.6], [0.32, 0.33, 0.37]),
        ([0.95, 0.93, 0.88], [0.8, 0.55, 0.3]),
    ]
    .map(|(main, stripes)| Fur {
        main: paint(main[0], main[1], main[2]),
        stripes: paint(stripes[0], stripes[1], stripes[2]),
    })
    .into();
    let pale = paint(0.97, 0.88, 0.82);
    // They shine at night.
    let eyes = materials.add(StandardMaterial {
        base_color: Color::srgb(0.65, 1.0, 0.25),
        unlit: true,
        ..default()
    });
    commands.insert_resource(CatArt {
        cube: meshes.add(Cuboid::default()),
        furs,
        pale,
        eyes,
    });
}

/// Lets a cat out at some of the houses.
pub fn maybe_spawn(
    commands: &mut Commands,
    art: &CatArt,
    terrain: &Terrain,
    lot: usize,
    front: &Front,
) {
    let mut random = rand::rng();
    if !random.random_bool(SHARE) {
        return;
    }
    let walk = Walk::around(front);
    let side = FRONT_X - BACK_X;
    // Somewhere on the two sides that can be seen.
    let along = random.random_range(side * 0.5..side + 2.0 * walk.half);
    let fur = &art.furs[random.random_range(0..art.furs.len())];
    let cat = Cat {
        lot,
        walk,
        along,
        way: if random.random_bool(0.5) { 1.0 } else { -1.0 },
        walking: false,
        left: 0.0,
        sitting: 1.0,
        stride: 0.0,
    };
    let place = cat.place(terrain);
    commands
        .spawn((OfTheDay, cat, place, Visibility::default()))
        .with_children(|cat| {
            cat.spawn((
                Part::Body,
                Transform::from_translation(HIP),
                Visibility::default(),
            ))
            .with_children(|body| build(body, art, fur));
        });
}

/// Puts the parts on the body. The cat looks towards negative z.
fn build(body: &mut ChildSpawnerCommands, art: &CatArt, fur: &Fur) {
    let part = |size: Vec3, material: &Handle<StandardMaterial>, at: Vec3| {
        (
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(size),
        )
    };
    let mut on_body = |size: Vec3, material: &Handle<StandardMaterial>, at: Vec3| {
        body.spawn(part(size, material, at - HIP));
    };
    on_body(
        Vec3::new(0.13, 0.14, 0.42),
        &fur.main,
        Vec3::new(0.0, 0.27, 0.0),
    );
    for z in [-0.08, 0.02, 0.12] {
        on_body(
            Vec3::new(0.136, 0.08, 0.035),
            &fur.stripes,
            Vec3::new(0.0, 0.305, z),
        );
    }
    on_body(
        Vec3::new(0.15, 0.13, 0.13),
        &fur.main,
        Vec3::new(0.0, 0.4, -0.25),
    );
    on_body(
        Vec3::new(0.07, 0.045, 0.03),
        &art.pale,
        Vec3::new(0.0, 0.37, -0.325),
    );
    for side in [-1.0, 1.0] {
        on_body(
            Vec3::new(0.045, 0.07, 0.03),
            &fur.stripes,
            Vec3::new(side * 0.05, 0.49, -0.24),
        );
        on_body(
            Vec3::new(0.028, 0.028, 0.01),
            &art.eyes,
            Vec3::new(side * 0.038, 0.42, -0.317),
        );
    }
    let mut limb = |kind: Part, at: Vec3, size: Vec3, end: f32| {
        // Turns around the end that sits on the body.
        body.spawn((
            kind,
            Transform::from_translation(at - HIP),
            Visibility::default(),
        ))
        .with_child(part(size, &fur.main, Vec3::Y * end));
    };
    let leg = Vec3::new(0.045, 0.23, 0.05);
    for (side, phase) in [(-0.042, 0.0), (0.042, 0.5)] {
        limb(
            Part::FrontLeg(phase),
            Vec3::new(side, 0.23, -0.16),
            leg,
            -0.115,
        );
        limb(
            Part::HindLeg(phase + 0.25),
            Vec3::new(side, 0.23, 0.16),
            leg,
            -0.115,
        );
    }
    limb(
        Part::Tail,
        Vec3::new(0.0, 0.31, 0.2),
        Vec3::new(0.035, 0.32, 0.035),
        0.16,
    );
}

impl Cat {
    fn place(&self, terrain: &Terrain) -> Transform {
        let (at, direction) = self.walk.at(self.along);
        let z = street::lot_z(self.lot) + at.y;
        let direction = direction * self.way;
        let turn = Quat::from_rotation_y(f32::atan2(-direction.x, -direction.y));
        Transform::from_xyz(at.x, terrain.height(z) + 0.02, z)
            .with_rotation(terrain.tilt(z) * turn)
            .with_scale(Vec3::splat(SIZE))
    }

    fn step(&mut self, seconds: f32) {
        self.left -= seconds;
        if self.left <= 0.0 {
            let mut random = rand::rng();
            self.walking = !self.walking;
            self.left = if self.walking {
                random.random_range(3.0..7.0)
            } else {
                random.random_range(1.2..3.0)
            };
        }
        let goal = if self.walking { 0.0 } else { 1.0 };
        self.sitting += (goal - self.sitting) * (1.0 - (-seconds * 7.0).exp());
        if self.walking {
            // It gets up first.
            let moved = PACE * (1.0 - self.sitting) * seconds;
            self.along += moved * self.way;
            self.stride += moved / 0.75;
        }
    }
}

pub fn stroll(
    time: Res<Time>,
    terrain: Res<Terrain>,
    rider: Single<&Transform, With<Rider>>,
    mut cats: Query<(&mut Cat, &mut Transform, &Children), Without<Rider>>,
    children: Query<&Children, Without<Cat>>,
    mut parts: Query<(&Part, &mut Transform), (Without<Cat>, Without<Rider>)>,
) {
    let seconds = time.delta_secs();
    for (mut cat, mut transform, bodies) in &mut cats {
        if transform.translation.z > rider.translation.z - NOTICED {
            cat.step(seconds);
            let place = cat.place(&terrain);
            transform.translation = place.translation;
            // Rounds the corners a bit.
            let share = 1.0 - (-seconds * 6.0).exp();
            transform.rotation = transform.rotation.slerp(place.rotation, share);
        }
        let all = bodies.iter().chain(
            bodies
                .iter()
                .flat_map(|body| children.iter_descendants(body)),
        );
        for entity in all {
            let Ok((part, mut transform)) = parts.get_mut(entity) else {
                continue;
            };
            let swing = |phase: f32| ((cat.stride + phase) * TAU).sin() * 0.6 * (1.0 - cat.sitting);
            let raised = SITTING * cat.sitting;
            transform.rotation = Quat::from_rotation_x(match part {
                Part::Body => {
                    transform.translation = HIP - Vec3::Y * 0.12 * cat.sitting;
                    raised
                }
                // Stays upright under the raised chest.
                Part::FrontLeg(phase) => swing(*phase) - raised,
                // Folded forwards along the ground.
                Part::HindLeg(phase) => swing(*phase) + (FRAC_PI_2 - SITTING) * cat.sitting,
                Part::Tail => {
                    let wave = (time.elapsed_secs() * 2.5 + cat.lot as f32).sin();
                    // Up when it walks, and along the ground when it sits.
                    0.25 + wave * 0.2 + (1.2 - SITTING) * cat.sitting
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_walks_all_the_way_around_but_not_into_the_house() {
        for front in &street::FRONTS {
            let walk = Walk::around(front);
            let steps = (walk.length() / 0.1) as usize;
            let mut before = walk.at(-0.1).0;
            for step in 0..=steps {
                let (at, direction) = walk.at(step as f32 * 0.1);
                assert!(before.distance(at) < 0.15, "jumps at {step}");
                assert!((at - before).dot(direction) >= -0.001);
                let inside = (at.x - street::HOUSE_X).abs() < 3.4 && at.y.abs() < 5.0;
                assert!(!inside, "{at}");
                // It stays on its own lot, and off the pavement.
                assert!(at.y.abs() < street::LOT / 2.0 && at.x < street::MAILBOX_X - 1.0);
                before = at;
            }
        }
    }

    #[test]
    fn it_walks_and_rests() {
        let mut cat = Cat {
            lot: 0,
            walk: Walk::around(&street::FRONTS[0]),
            along: 5.0,
            way: -1.0,
            walking: false,
            left: 0.0,
            sitting: 1.0,
            stride: 0.0,
        };
        let (mut moving, mut resting) = (0, 0);
        for _ in 0..6000 {
            let before = cat.along;
            cat.step(0.01);
            let moved = before - cat.along;
            assert!((0.0..=PACE * 0.0101).contains(&moved));
            if cat.walking {
                moving += 1;
            } else {
                assert_eq!(moved, 0.0);
                resting += 1;
            }
        }
        assert!(moving > resting && resting > 500, "{moving} {resting}");
    }
}
