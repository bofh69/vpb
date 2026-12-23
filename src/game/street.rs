//! The street's layout, and the rules for where newspapers end up.
//!
//! The rider goes towards negative z, with the houses on the left, at negative
//! x. One unit is one metre.

use bevy::math::{Vec2, Vec3};
use rand::{Rng, RngExt, seq::SliceRandom};

/// Houses on an ordinary day. Long workouts make for longer streets.
pub const HOUSES: usize = 50;
pub const LOT: f32 = 16.0;
/// Where the first lot begins.
pub const FIRST_LOT: f32 = -12.0;

pub const HOUSE_X: f32 = -16.5;
pub const HOUSE_FRONT: f32 = -13.25;
pub const PORCH_EDGE: f32 = -9.6;
pub const PORCH_HALF_WIDTH: f32 = 2.8;
pub const MAILBOX_X: f32 = -8.7;
/// The mailbox comes a bit before the middle of the house.
pub const MAILBOX_Z: f32 = 5.0;

/// How far left and right the rider can go.
pub const LEFTMOST: f32 = -7.4;
pub const RIGHTMOST: f32 = 4.3;
pub const ONCOMING_X: f32 = -2.3;

const GRAVITY: f32 = 9.8;
const PAPER_RADIUS: f32 = 0.15;
/// How far outside of a window a paper may hit and still break it.
const CLOSE_ENOUGH: f32 = 0.35;

/// A window on the ground floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Its middle, compared to the middle of the house.
    pub along: f32,
    /// A shop window.
    pub wide: bool,
}

impl Window {
    /// Half its size along the street and upwards.
    pub fn half_size(self) -> Vec2 {
        if self.wide {
            Vec2::new(1.38, 0.91)
        } else {
            Vec2::new(0.4, 0.71)
        }
    }

    /// How high up its middle is.
    pub fn height(self) -> f32 {
        if self.wide { 1.64 } else { 1.76 }
    }
}

/// The front of a kind of house, as the model looks.
#[derive(Debug)]
pub struct Front {
    half_width: f32,
    pub windows: &'static [Window],
}

impl Front {
    pub fn half_width(&self) -> f32 {
        self.half_width
    }
}

const fn small(along: f32) -> Window {
    Window { along, wide: false }
}

const fn wide(along: f32) -> Window {
    Window { along, wide: true }
}

/// In the order of the models' names, from A to H.
pub const FRONTS: [Front; 8] = [
    Front {
        half_width: 3.0,
        windows: &[wide(-1.0)],
    },
    Front {
        half_width: 4.0,
        windows: &[small(1.0), small(-1.0), small(-3.0)],
    },
    Front {
        half_width: 3.0,
        windows: &[small(0.0), small(-2.0)],
    },
    Front {
        half_width: 4.0,
        windows: &[small(1.0), small(-1.0), small(-3.0)],
    },
    Front {
        half_width: 5.0,
        windows: &[wide(3.0), wide(-3.0)],
    },
    Front {
        half_width: 5.0,
        windows: &[small(4.0), small(2.0), small(-2.0), small(-4.0)],
    },
    Front {
        half_width: 5.0,
        windows: &[wide(3.0), small(-2.0), small(-4.0)],
    },
    Front {
        half_width: 5.0,
        windows: &[small(4.0), small(0.0), small(-2.0), small(-4.0)],
    },
];

/// Chooses the kind of house for each lot, as indexes into `FRONTS`.
pub fn houses(count: usize, random: &mut impl Rng) -> Vec<usize> {
    (0..count)
        .map(|_| random.random_range(0..FRONTS.len()))
        .collect()
}

/// Where the last lot ends.
pub fn finish(houses: usize) -> f32 {
    FIRST_LOT - LOT * houses as f32
}

pub fn lot_z(index: usize) -> f32 {
    FIRST_LOT - LOT * (index as f32 + 0.5)
}

pub fn lot_at(z: f32, houses: usize) -> Option<usize> {
    let index = ((FIRST_LOT - z) / LOT).floor();
    (0.0..houses as f32)
        .contains(&index)
        .then_some(index as usize)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hydrant,
    Bench,
    Dumpster,
    Car,
    /// More newspapers to pick up.
    Bundle,
}

impl Kind {
    /// Half its size along x and z.
    pub fn half_size(self) -> Vec2 {
        match self {
            Self::Hydrant => Vec2::new(0.35, 0.35),
            Self::Bench => Vec2::new(0.4, 1.0),
            Self::Dumpster => Vec2::new(0.6, 0.9),
            Self::Car => Vec2::new(1.0, 2.3),
            Self::Bundle => Vec2::new(0.7, 0.7),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub kind: Kind,
    pub x: f32,
    pub z: f32,
}

/// Whether the bike touches something, given where both are along x and z.
pub fn touches(bike: Vec2, thing: Vec2, half_size: Vec2) -> bool {
    let distance = (bike - thing).abs();
    distance.x < half_size.x + 0.3 && distance.y < half_size.y + 0.8
}

/// Puts out the day's obstacles and bundles. Later days have more obstacles.
pub fn things(day: u32, houses: usize, random: &mut impl Rng) -> Vec<Thing> {
    let mut things = Vec::new();
    let chance = (0.25 + 0.07 * day as f64).min(0.8);
    for lot in 0..houses {
        let z = lot_z(lot);
        // Leave the first house free, to get going.
        if lot > 0 && random.random_bool(chance) {
            let kinds = [Kind::Hydrant, Kind::Bench, Kind::Dumpster];
            let kind = kinds[random.random_range(0..kinds.len())];
            things.push(Thing {
                kind,
                x: random.random_range(-7.4..-5.6),
                z: z + random.random_range(-7.0..0.0),
            });
        }
        if lot > 0 && random.random_bool(chance * 0.6) {
            things.push(Thing {
                kind: Kind::Car,
                x: 3.6,
                z: z + random.random_range(-5.0..5.0),
            });
        }
        if lot % 6 == 4 {
            things.push(Thing {
                kind: Kind::Bundle,
                x: random.random_range(-4.0..1.5),
                // Clear of the other things on the lot.
                z: z + 6.5,
            });
        }
    }
    things
}

/// The houses with a dog, which are spread out along the street.
pub fn dogs(day: u32, houses: usize, random: &mut impl Rng) -> Vec<usize> {
    let count = if day < 4 { 2 } else { 3 };
    // Time to get going first, and to get away before the finish.
    let (first, last) = (5, houses.saturating_sub(10));
    let stretch = last.saturating_sub(first) / count;
    (0..count)
        .map(|i| first + i * stretch + random.random_range(0..=stretch / 3))
        .collect()
}

/// Which houses subscribe on the first day.
pub fn first_subscribers(houses: usize, random: &mut impl Rng) -> Vec<bool> {
    let mut subscribers = vec![false; houses];
    subscribers[..houses * 6 / 10].fill(true);
    subscribers.shuffle(random);
    subscribers
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Mailbox(usize),
    Porch(usize),
    /// The lot, and an index into the windows of its house.
    Window(usize, usize),
    Nowhere,
}

/// The velocity of a paper thrown from a bike going at `speed`.
pub fn throw(speed: f32) -> Vec3 {
    Vec3::new(-8.5, 3.2, -speed)
}

/// The same for a paper thrown hard and high, which gets as far as the windows
/// from the left half of the road.
pub fn throw_hard(speed: f32) -> Vec3 {
    Vec3::new(-12.0, 4.8, -speed)
}

/// Moves a paper in flight, and says where it ends up once it does. Its height
/// is above the ground, whatever the ground does.
pub fn fly(
    position: &mut Vec3,
    velocity: &mut Vec3,
    seconds: f32,
    subscribers: &[bool],
    houses: &[usize],
) -> Option<Landing> {
    velocity.y -= GRAVITY * seconds;
    *position += *velocity * seconds;
    let landed = position.y <= PAPER_RADIUS;
    let Some(lot) = lot_at(position.z, subscribers.len()) else {
        return landed.then_some(Landing::Nowhere);
    };
    let along = position.z - lot_z(lot);

    // Only subscribers have a mailbox.
    if subscribers[lot]
        && (position.x - MAILBOX_X).abs() < 0.5
        && (along - MAILBOX_Z).abs() < 0.8
        && position.y < 2.0
    {
        return Some(Landing::Mailbox(lot));
    }
    let front = &FRONTS[houses[lot]];
    if position.x <= HOUSE_FRONT && along.abs() < front.half_width {
        position.x = HOUSE_FRONT;
        let hit = front.windows.iter().position(|window| {
            let miss = Vec2::new(along - window.along, position.y - window.height()).abs();
            miss.cmple(window.half_size() + CLOSE_ENOUGH).all()
        });
        // Once it falls along the wall, it breaks nothing.
        if let Some(window) = hit
            && velocity.x < 0.0
        {
            return Some(Landing::Window(lot, window));
        }
        // It drops down along the wall.
        velocity.x = 0.0;
        velocity.z = 0.0;
    }
    landed.then(|| {
        let on_porch =
            (HOUSE_FRONT..PORCH_EDGE).contains(&position.x) && along.abs() < PORCH_HALF_WIDTH;
        if on_porch {
            Landing::Porch(lot)
        } else {
            Landing::Nowhere
        }
    })
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::StdRng};

    use super::*;

    /// Throws from `x`, `lead` metres before the middle of the third lot.
    fn throw_from(x: f32, lead: f32, speed: f32) -> Landing {
        launch(x, lead, throw(speed), 1)
    }

    /// The same with any velocity, at a street with one kind of house.
    fn launch(x: f32, lead: f32, mut velocity: Vec3, house: usize) -> Landing {
        let mut position = Vec3::new(x, 1.4, lot_z(2) + lead);
        for _ in 0..600 {
            let landing = fly(
                &mut position,
                &mut velocity,
                1.0 / 60.0,
                &[true; HOUSES],
                &[house; HOUSES],
            );
            if let Some(landing) = landing {
                return landing;
            }
        }
        panic!("the paper never landed");
    }

    #[test]
    fn papers_land_where_expected() {
        // From the left lane it reaches the porch, if thrown early enough.
        assert_eq!(throw_from(-2.5, 6.0, 6.5), Landing::Porch(2));
        assert_eq!(throw_from(-2.5, 0.0, 6.5), Landing::Nowhere);
        // From the right lane it falls short.
        assert_eq!(throw_from(3.0, 6.0, 6.5), Landing::Nowhere);
        // Close to the houses it breaks a window.
        assert_eq!(throw_from(LEFTMOST, 4.0, 6.5), Landing::Window(2, 1));
        // The mailbox is passed on the way.
        assert_eq!(throw_from(-2.5, 5.0 + 0.73 * 6.5, 6.5), Landing::Mailbox(2));
    }

    #[test]
    fn every_window_can_be_hit_from_the_road() {
        for (house, front) in FRONTS.iter().enumerate() {
            for (index, window) in front.windows.iter().enumerate() {
                for x in [LEFTMOST, -5.0, ONCOMING_X, -1.0] {
                    for speed in [3.0, 6.5, 11.0] {
                        let time = (x - HOUSE_FRONT) / 12.0;
                        let lead = window.along + time * speed;
                        let landing = launch(x, lead, throw_hard(speed), house);
                        // Unless the mailbox is in the way.
                        assert!(
                            matches!(landing, Landing::Window(2, hit) if hit == index)
                                || landing == Landing::Mailbox(2),
                            "{landing:?} at window {index} of {house} from {x} at {speed}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn walls_and_doors_do_not_break() {
        // The door of the second kind of house.
        let time = (ONCOMING_X - HOUSE_FRONT) / 12.0;
        let landing = launch(ONCOMING_X, 3.0 + time * 6.0, throw_hard(6.0), 1);
        assert_eq!(landing, Landing::Nowhere);
    }

    #[test]
    fn lots_cover_the_street() {
        assert_eq!(lot_at(0.0, HOUSES), None);
        assert_eq!(lot_at(finish(HOUSES) - 1.0, HOUSES), None);
        for lot in 0..HOUSES {
            assert_eq!(lot_at(lot_z(lot), HOUSES), Some(lot));
        }
    }

    #[test]
    fn there_is_always_a_way_through() {
        let mut random = StdRng::seed_from_u64(1);
        for day in 1..=7 {
            let things = things(day, HOUSES, &mut random);
            for step in 0..(HOUSES * LOT as usize) {
                let z = FIRST_LOT - step as f32;
                let free = (0..=20).any(|i| {
                    let x = LEFTMOST + (RIGHTMOST - LEFTMOST) * i as f32 / 20.0;
                    // Not relying on the lane with oncoming traffic.
                    let clear_of_traffic = (x - ONCOMING_X).abs() > 1.3;
                    clear_of_traffic
                        && things.iter().all(|thing| {
                            thing.kind == Kind::Bundle
                                || !touches(
                                    Vec2::new(x, z),
                                    Vec2::new(thing.x, thing.z),
                                    thing.kind.half_size(),
                                )
                        })
                });
                assert!(free, "blocked at {z} on day {day}");
            }
        }
    }

    #[test]
    fn days_get_harder() {
        let count = |day| {
            let mut random = StdRng::seed_from_u64(7);
            things(day, HOUSES, &mut random).len()
        };
        assert!(count(7) > count(1));
    }

    #[test]
    fn some_houses_subscribe() {
        let subscribers = first_subscribers(HOUSES, &mut StdRng::seed_from_u64(3));
        assert_eq!(subscribers.iter().filter(|house| **house).count(), 30);
    }

    #[test]
    fn dogs_are_spread_out() {
        let mut random = rand::rng();
        for day in 1..=7 {
            for houses in [HOUSES, 300] {
                let dogs = dogs(day, houses, &mut random);
                assert!(dogs.len() >= 2);
                assert!(dogs[0] >= 5 && dogs[dogs.len() - 1] < houses - 8);
                assert!(dogs.windows(2).all(|pair| pair[1] - pair[0] >= 7));
            }
        }
    }
}
