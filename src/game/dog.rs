//! Dogs that run out from a house and chase the rider, until they get tired.

use std::{collections::VecDeque, f32::consts::TAU};

use bevy::prelude::*;

use super::{
    Day, Rider, Round, crash, physics,
    scenery::{AHEAD, Art, OfTheDay},
    sound, street,
    terrain::Terrain,
};
use crate::sensors::Sensors;

/// How much more power than before it takes to get away.
const HARDER: f32 = 1.3;
/// In ERG mode the shifters go to 150 % of the power asked for, and the dog must
/// be possible to get away from with less.
const HARDEST_ERG: f32 = 1.4;
/// Nobody has to ride harder than this, as a share of FTP.
const HARDEST: f32 = 1.5;
/// What even the slowest rider has to do, in watts.
const EASIEST: f32 = 40.0;
/// How long the rider must keep the speed up.
const STAMINA: f32 = 7.0;
/// How fast a dog tires when the rider is too slow, compared to that.
const SLOW_TIRING: f32 = 0.2;
/// The dog's speed compared to what the rider needs.
const PACE: f32 = 0.96;
/// Where it falls in behind the rider, and how far back it may get, in metres.
const GAP: f32 = 7.0;
const LONGEST_GAP: f32 = 9.0;
/// Close enough to bite.
const BITE: f32 = 1.5;
const POINTS: u32 = 200;
/// Drawn larger than life, like the bike.
const SIZE: f32 = 1.7;

/// Where dogs still wait.
#[derive(Resource, Default)]
pub struct Dogs {
    lots: VecDeque<usize>,
    all: Vec<usize>,
    /// The rider's power for the last while, to compare with.
    usual: f32,
    /// The rider's intensity in ERG mode, before the chase.
    intensity: f32,
}

impl Dogs {
    pub fn new(lots: Vec<usize>) -> Self {
        Self {
            all: lots.clone(),
            lots: lots.into(),
            usual: 0.0,
            intensity: 1.0,
        }
    }

    pub fn live_at(&self, lot: usize) -> bool {
        self.all.contains(&lot)
    }
}

/// A dog after the rider.
#[derive(Clone, Copy, Debug)]
pub struct Chase {
    /// What it takes to get away, in watts.
    pub power: f32,
    /// From 0 to 1, when the dog gives up.
    pub tired: f32,
    /// The speed needed here, in m/s.
    pub speed: f32,
}

impl Chase {
    fn new(usual: f32, ftp: f32, grade: f32) -> Self {
        let power = (usual * HARDER).min(ftp * HARDEST).max(EASIEST);
        Self {
            power,
            tired: 0.0,
            speed: physics::speed_from_power(power, grade),
        }
    }

    /// In ERG mode the workout decides the power, so what it takes follows that.
    /// `watts` is what it asks for now, and `intensity` what the rider had
    /// chosen when the dog came.
    fn follow_erg(&mut self, watts: f32, intensity: f32, ftp: f32) {
        let share = (intensity * HARDER).min(HARDEST_ERG);
        self.power = (watts * share).min(ftp * HARDEST);
    }

    /// Tires the dog, and gives its speed.
    fn step(&mut self, rider_speed: f32, grade: f32, seconds: f32) -> f32 {
        // The same power on a hill as on the flat.
        self.speed = physics::speed_from_power(self.power, grade);
        let rate = if rider_speed >= self.speed {
            1.0
        } else {
            SLOW_TIRING
        };
        self.tired = (self.tired + rate * seconds / STAMINA).min(1.0);
        self.speed * PACE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// At the door.
    Waiting,
    /// On its way from the house to the road.
    RunningOut,
    Chasing,
    Finished,
}

#[derive(Component)]
pub struct Dog {
    state: State,
    speed: f32,
    stride: f32,
}

#[derive(Component)]
pub enum Limb {
    /// The number says when in a stride it moves.
    Leg(f32),
    Tail,
}

#[derive(Resource)]
pub struct DogArt {
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>, Transform)>,
    leg: Handle<Mesh>,
    tail: Handle<Mesh>,
    fur: Handle<StandardMaterial>,
}

pub fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.9,
            ..default()
        })
    };
    let fur = paint(Color::srgb(0.5, 0.28, 0.12));
    let light = paint(Color::srgb(0.9, 0.78, 0.6));
    let black = paint(Color::srgb(0.06, 0.05, 0.05));
    let red = paint(Color::srgb(0.85, 0.1, 0.12));
    let mut part = |size: Vec3, material: &Handle<StandardMaterial>, at: Vec3| {
        (
            meshes.add(Cuboid::from_size(size)),
            material.clone(),
            Transform::from_translation(at),
        )
    };
    // It looks towards negative z.
    let mut parts = vec![
        part(Vec3::new(0.24, 0.24, 0.62), &fur, Vec3::new(0.0, 0.46, 0.0)),
        part(Vec3::new(0.2, 0.06, 0.5), &light, Vec3::new(0.0, 0.33, 0.0)),
        part(Vec3::new(0.2, 0.05, 0.2), &red, Vec3::new(0.0, 0.6, -0.3)),
        part(
            Vec3::new(0.24, 0.22, 0.24),
            &fur,
            Vec3::new(0.0, 0.73, -0.38),
        ),
        part(
            Vec3::new(0.13, 0.11, 0.17),
            &light,
            Vec3::new(0.0, 0.68, -0.57),
        ),
        part(
            Vec3::new(0.06, 0.05, 0.04),
            &black,
            Vec3::new(0.0, 0.73, -0.66),
        ),
    ];
    for side in [-1.0, 1.0] {
        let ear = Vec3::new(side * 0.13, 0.78, -0.34);
        parts.push(part(Vec3::new(0.05, 0.18, 0.11), &black, ear));
        let eye = Vec3::new(side * 0.06, 0.77, -0.5);
        parts.push(part(Vec3::new(0.035, 0.035, 0.02), &black, eye));
    }
    commands.insert_resource(DogArt {
        parts,
        leg: meshes.add(Cuboid::new(0.08, 0.36, 0.09)),
        tail: meshes.add(Cuboid::new(0.06, 0.34, 0.06)),
        fur,
    });
}

fn spawn(commands: &mut Commands, art: &DogArt, transform: Transform) {
    commands
        .spawn((
            OfTheDay,
            Dog {
                state: State::Waiting,
                speed: 0.0,
                stride: 0.0,
            },
            transform.with_scale(Vec3::splat(SIZE)),
            Visibility::default(),
        ))
        .with_children(|dog| {
            for (mesh, material, transform) in &art.parts {
                dog.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    *transform,
                ));
            }
            let mut limb = |limb: Limb, at: Vec3, mesh: &Handle<Mesh>, end: f32| {
                // Turns around the end that sits on the body.
                dog.spawn((limb, Transform::from_translation(at), Visibility::default()))
                    .with_child((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(art.fur.clone()),
                        Transform::from_xyz(0.0, end, 0.0),
                    ));
            };
            for (x, z, phase) in [
                (-0.08, -0.24, 0.0),
                (0.08, -0.24, 0.12),
                (-0.08, 0.25, 0.5),
                (0.08, 0.25, 0.62),
            ] {
                limb(Limb::Leg(phase), Vec3::new(x, 0.36, z), &art.leg, -0.18);
            }
            limb(Limb::Tail, Vec3::new(0.0, 0.54, 0.3), &art.tail, 0.17);
        });
}

/// Turns a dog towards where it is going, given along x and z.
fn facing(direction: Vec2) -> Quat {
    Quat::from_rotation_y(f32::atan2(-direction.x, -direction.y))
}

pub fn chase(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<Art>,
    dog_art: Res<DogArt>,
    terrain: Res<Terrain>,
    mut round: ResMut<Round>,
    mut day: ResMut<Day>,
    mut dogs: ResMut<Dogs>,
    sensors: Res<Sensors>,
    rider: Single<(&mut Rider, &Transform)>,
    mut all: Query<(&mut Dog, &mut Transform), Without<Rider>>,
) {
    let seconds = time.delta_secs();
    let (mut rider, at) = rider.into_inner();
    let at = at.translation.xz();
    let ftp = round.settings.ftp as f32;

    while let Some(lot) = dogs.lots.front().copied()
        && street::lot_z(lot) > at.y - AHEAD
    {
        dogs.lots.pop_front();
        // On the lawn, next to the door.
        let mut place = terrain.standing(street::HOUSE_FRONT + 1.0, street::lot_z(lot) - 1.6, 0.0);
        place.rotation = facing(Vec2::X);
        spawn(&mut commands, &dog_art, place);
    }

    if day.chase.is_none() && rider.crashed <= 0.0 {
        let power = physics::power_at(rider.speed, terrain.grade(at.y)).max(0.0);
        dogs.usual += (power - dogs.usual) * (1.0 - (-seconds / 5.0).exp());
        dogs.intensity = rider.intensity;
    }
    let erg = round
        .is_erg(&sensors)
        .then(|| round.erg_power(terrain.effort(at.y)));

    for (mut dog, mut transform) in &mut all {
        let mut place = transform.translation.xz();
        let old = place;
        match dog.state {
            State::Waiting => {
                // It lets the rider pass first, and only one at a time gives chase.
                let free = day.chase.is_none() && rider.crashed <= 0.0 && rider.safe <= 0.0;
                if at.y < place.y - 1.0 {
                    if free && rider.speed > 1.0 && place.y - at.y < 6.0 {
                        dog.state = State::RunningOut;
                        let grade = terrain.grade(at.y);
                        let mut chase = Chase::new(dogs.usual, ftp, grade);
                        if let Some(watts) = erg {
                            chase.follow_erg(watts, dogs.intensity, ftp);
                            chase.speed = physics::speed_from_power(chase.power, grade);
                        }
                        day.chase = Some(chase);
                        day.say("A dog! Ride faster!");
                        sound(&mut commands, &art.bark);
                    } else {
                        dog.state = State::Finished;
                    }
                }
            }
            State::RunningOut | State::Chasing if rider.crashed > 0.0 => {
                dog.state = State::Finished;
                day.chase = None;
            }
            State::RunningOut => {
                let goal = Vec2::new(at.x, (at.y + GAP).min(place.y));
                dog.speed = rider.speed + 6.0;
                place = place.move_towards(goal, dog.speed * seconds);
                if place.distance(goal) < 0.5 {
                    dog.state = State::Chasing;
                }
            }
            State::Chasing => {
                let Some(chase) = &mut day.chase else {
                    dog.state = State::Finished;
                    continue;
                };
                if let Some(watts) = erg {
                    chase.follow_erg(watts, dogs.intensity, ftp);
                }
                dog.speed = chase.step(rider.speed, terrain.grade(place.y), seconds);
                place.y = (place.y - dog.speed * seconds).min(at.y + LONGEST_GAP);
                place.x += (at.x - place.x) * (1.0 - (-seconds * 2.0).exp());
                if chase.tired >= 1.0 {
                    dog.state = State::Finished;
                    day.chase = None;
                    round.score += POINTS;
                    day.say(format!("The dog is tired! +{POINTS}"));
                    sound(&mut commands, &art.pickup);
                } else if place.y - at.y < BITE {
                    dog.state = State::Finished;
                    day.chase = None;
                    if rider.safe <= 0.0 {
                        sound(&mut commands, &art.bark);
                        crash(
                            &mut commands,
                            &art,
                            &mut round,
                            &mut day,
                            &mut rider,
                            "The dog got you!",
                        );
                    }
                }
            }
            State::Finished => {
                // Trots to a stop.
                dog.speed = (dog.speed - 9.0 * seconds).max(0.0);
                place.y -= dog.speed * seconds;
                if dog.speed > 0.0 {
                    place.y = place.y.max(at.y + BITE);
                }
            }
        }
        let moved = place - old;
        dog.stride += moved.length() / 2.2;
        transform.translation = Vec3::new(place.x, terrain.height(place.y), place.y);
        if moved.length() > 0.001 {
            let turned = terrain.tilt(place.y) * facing(moved);
            let share = 1.0 - (-seconds * 10.0).exp();
            transform.rotation = transform.rotation.slerp(turned, share);
        }
    }
}

/// Moves legs and tails.
pub fn animate(
    time: Res<Time>,
    dogs: Query<(&Dog, &Children)>,
    mut limbs: Query<(&Limb, &mut Transform)>,
) {
    for (dog, children) in &dogs {
        for child in children {
            let Ok((limb, mut transform)) = limbs.get_mut(*child) else {
                continue;
            };
            transform.rotation = match limb {
                Limb::Leg(phase) => {
                    let swing = (dog.speed / 5.0).min(1.0) * 0.9;
                    Quat::from_rotation_x(((dog.stride + phase) * TAU).sin() * swing)
                }
                Limb::Tail => {
                    let wag = (time.elapsed_secs() * 14.0).sin() * 0.5;
                    Quat::from_rotation_x(0.7) * Quat::from_rotation_z(wag)
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rides at a share of the speed needed. Gives the seconds until the dog
    /// gets tired, or nothing if it bites.
    fn ride(chase: &mut Chase, grade: f32, speed: impl Fn(&Chase) -> f32) -> Option<f32> {
        let mut gap = GAP;
        for step in 1..6000 {
            let rider = speed(chase);
            let dog = chase.step(rider, grade, 0.01);
            gap = (gap + (rider - dog) * 0.01).min(LONGEST_GAP);
            if chase.tired >= 1.0 {
                return Some(step as f32 * 0.01);
            }
            if gap < BITE {
                return None;
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn riding_faster_for_a_while_tires_it() {
        for (power, grade) in [(30.0, 0.0), (120.0, 0.0), (250.0, 0.06), (80.0, -0.02)] {
            let mut chase = Chase::new(power, 200.0, grade);
            let time = ride(&mut chase, grade, |chase| chase.speed * 1.01).unwrap();
            assert!((time - STAMINA).abs() < 0.1, "{time}");
        }
    }

    #[test]
    fn it_catches_those_who_do_not_ride_faster() {
        for power in [80.0, 120.0, 200.0] {
            let usual = physics::speed_from_power(power, 0.0);
            let mut chase = Chase::new(power, 200.0, 0.0);
            // One or two gears faster is enough.
            let faster = chase.speed / usual;
            assert!((1.05..1.25).contains(&faster), "{faster}");
            assert_eq!(ride(&mut chase, 0.0, |_| usual), None);
            // There is time to react.
            assert!(chase.tired > 4.0 * SLOW_TIRING / STAMINA);
        }
    }

    #[test]
    fn nobody_has_to_ride_all_out() {
        assert_eq!(Chase::new(500.0, 200.0, 0.0).power, 300.0);
        assert_eq!(Chase::new(0.0, 200.0, 0.0).power, EASIEST);
        // An uphill asks for less speed, not more power.
        let chase = Chase::new(200.0, 200.0, 0.0);
        assert!(Chase::new(200.0, 200.0, 0.06).speed < chase.speed * 0.7);
    }

    #[test]
    fn the_shifters_are_enough_in_erg_mode() {
        // It came at the end of a hard interval, and then an easy one began.
        let mut chase = Chase::new(240.0, 200.0, 0.0);
        chase.follow_erg(80.0, 1.0, 200.0);
        assert_eq!(chase.power, 104.0);
        // Even for those who had already turned the power up.
        chase.follow_erg(80.0, 1.4, 200.0);
        let speed = physics::erg_speed(80.0 * 1.5, 0.0, Some(80.0), 80.0);
        assert!(ride(&mut chase, 0.0, |_| speed).is_some());
        chase.follow_erg(300.0, 1.0, 200.0);
        assert_eq!(chase.power, 300.0);
    }

    #[test]
    fn they_look_where_they_run() {
        for direction in [Vec2::X, Vec2::NEG_Y, Vec2::new(0.6, -0.8)] {
            let nose = facing(direction) * Vec3::NEG_Z;
            assert!(nose.xz().distance(direction) < 1e-5);
        }
    }
}
