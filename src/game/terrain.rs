//! The hills: how a workout becomes a landscape.
//!
//! The street is made of flat tiles that lean, so that everything standing on
//! it can be placed exactly. Tiles have their middles where houses have theirs,
//! and in between two houses.

use bevy::prelude::*;

use super::{
    physics,
    street::{FIRST_LOT, LOT},
    workout::Workout,
};

pub const TILE: f32 = LOT / 2.0;
/// Free parts of a workout are taken to be ridden at this share of FTP.
const FREE_EFFORT: f32 = 0.6;
/// The speed in m/s of an easy cadence in the lowest gear.
const SLOWEST: f32 = 3.4;
/// Neighbouring tiles that are averaged, to round off the hills.
const SMOOTHING: usize = 2;

/// What the road is like at one tile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tile {
    /// 0.05 is a 5 % uphill.
    pub grade: f32,
    /// The workout's effort here, as a share of FTP.
    pub effort: Option<f32>,
    /// How much is left of the workout's current part where the tile begins,
    /// and how long the tile takes at the target. In seconds.
    left: Option<f32>,
    seconds: f32,
}

/// How steep the road is for an effort. An easy endurance pace is flat.
pub fn grade_for(effort: f32) -> f32 {
    let above = effort - 0.65;
    let slope = if above > 0.0 { 0.12 } else { 0.08 };
    (above * slope).clamp(-0.02, 0.08)
}

/// Real grades are hard to see from above, so they are drawn steeper.
fn drawn_slope(grade: f32) -> f32 {
    grade * if grade > 0.0 { 3.5 } else { 6.0 }
}

/// Lays a workout out along the road. Each part gets as long as it takes to
/// ride at the effort it asks for.
pub fn profile(workout: &Workout, ftp: f32) -> Vec<Tile> {
    let mut tiles = Vec::new();
    let mut seconds = 0.0;
    let length = workout.seconds();
    while seconds < length {
        let effort = workout.effort_at(seconds);
        let power = effort.unwrap_or(FREE_EFFORT) * ftp;
        // Not so steep that the lowest gear is too heavy for this rider.
        let steepest = physics::grade_at(power, SLOWEST);
        let grade = effort.map_or(0.0, grade_for).min(steepest);
        let speed = physics::speed_from_power(power, grade).max(1.5);
        let took = TILE / speed;
        tiles.push(Tile {
            grade,
            effort,
            left: workout.left_at(seconds),
            seconds: took,
        });
        seconds += took;
    }
    let sharp: Vec<f32> = tiles.iter().map(|tile| tile.grade).collect();
    for (i, tile) in tiles.iter_mut().enumerate() {
        let near = &sharp[i.saturating_sub(SMOOTHING)..(i + SMOOTHING + 1).min(sharp.len())];
        tile.grade = near.iter().sum::<f32>() / near.len() as f32;
    }
    tiles
}

/// One day's stretch of road.
#[derive(Resource, Default)]
pub struct Terrain {
    tiles: Vec<Tile>,
    /// Heights of the edges between tiles, one more than there are tiles.
    heights: Vec<f32>,
}

/// Tiles before the first house, behind the start.
const BEFORE: i32 = 8;

impl Terrain {
    /// Takes the part of a profile that starts after `skip` tiles, for a day
    /// with this many houses.
    pub fn new(profile: &[Tile], skip: usize, houses: usize) -> Self {
        let count = BEFORE as usize + houses * 2 + 20;
        let tiles: Vec<Tile> = (0..count)
            .map(|i| {
                (skip + i)
                    .checked_sub(BEFORE as usize)
                    .and_then(|i| profile.get(i).copied())
                    .unwrap_or_default()
            })
            .collect();
        let mut heights = vec![0.0];
        for tile in &tiles {
            let last = heights[heights.len() - 1];
            heights.push(last + drawn_slope(tile.grade) * TILE);
        }
        Self { tiles, heights }
    }

    /// How many tiles a day uses up.
    pub fn tiles_per_day(houses: usize) -> usize {
        houses * 2
    }

    /// Tiles are numbered along the road; number 1 is at the first house.
    pub fn number_at(z: f32) -> i32 {
        ((FIRST_LOT - z) / TILE).round() as i32
    }

    pub fn middle(number: i32) -> f32 {
        FIRST_LOT - number as f32 * TILE
    }

    /// Position in tiles from the first edge.
    fn along(z: f32) -> f32 {
        (FIRST_LOT - z) / TILE + 0.5 + BEFORE as f32
    }

    fn tile(&self, z: f32) -> Tile {
        let index = Self::along(z).floor();
        if index < 0.0 {
            return Tile::default();
        }
        self.tiles.get(index as usize).copied().unwrap_or_default()
    }

    pub fn effort(&self, z: f32) -> Option<f32> {
        self.tile(z).effort
    }

    /// How long the workout's current part goes on, in seconds, for a rider who
    /// keeps to the target.
    pub fn left(&self, z: f32) -> Option<f32> {
        let tile = self.tile(z);
        let ridden = Self::along(z).rem_euclid(1.0) * tile.seconds;
        Some((tile.left? - ridden).max(0.0))
    }

    /// The grade at a place, changing evenly from tile to tile.
    pub fn grade(&self, z: f32) -> f32 {
        let from_middle = Self::along(z).rem_euclid(1.0) - 0.5;
        let here = self.tile(z).grade;
        let next = self.tile(z - TILE * from_middle.signum()).grade;
        here + (next - here) * from_middle.abs()
    }

    pub fn height(&self, z: f32) -> f32 {
        let Some(last) = self.heights.len().checked_sub(1) else {
            return 0.0;
        };
        let along = Self::along(z).clamp(0.0, last as f32);
        let index = (along as usize).min(last - 1);
        let (from, to) = (self.heights[index], self.heights[index + 1]);
        from + (to - from) * (along - index as f32)
    }

    /// The lean of whatever lies on the road at a place.
    pub fn tilt(&self, z: f32) -> Quat {
        Quat::from_rotation_x(drawn_slope(self.tile(z).grade).atan())
    }

    /// The transform for something that lies on the road, `above` it.
    pub fn lying(&self, x: f32, z: f32, above: f32) -> Transform {
        let tilt = self.tilt(z);
        Transform::from_translation(Vec3::new(x, self.height(z), z) + tilt * Vec3::Y * above)
            .with_rotation(tilt)
    }

    /// The transform for something that stands upright.
    pub fn standing(&self, x: f32, z: f32, above: f32) -> Transform {
        Transform::from_xyz(x, self.height(z) + above, z)
    }

    /// Splits a stretch of road where it changes slope. Gives the middle and
    /// the length of each piece.
    pub fn pieces(from: f32, to: f32) -> Vec<(f32, f32)> {
        let (near, far) = (from.max(to), from.min(to));
        let mut pieces = Vec::new();
        let mut start = near;
        while start > far + 0.001 {
            let number = Self::number_at(start - 0.001);
            let end = (Self::middle(number) - TILE / 2.0).max(far);
            pieces.push(((start + end) / 2.0, start - end));
            start = end;
        }
        pieces
    }

    /// How much longer something must be drawn to cover its length on a slope.
    pub fn stretch(&self, z: f32) -> f32 {
        drawn_slope(self.tile(z).grade).hypot(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::street, *};

    const FTP: f32 = 200.0;

    fn workout() -> Workout {
        Workout::parse(
            r#"<workout_file><workout>
                <SteadyState Duration="120" Power="0.4"/>
                <SteadyState Duration="120" Power="1.1"/>
                <FreeRide Duration="60"/>
            </workout></workout_file>"#,
            "test",
        )
        .unwrap()
    }

    #[test]
    fn hard_is_up_and_easy_is_down() {
        assert!(grade_for(0.4) < 0.0);
        assert!(grade_for(0.65).abs() < 1e-6);
        assert!(grade_for(1.0) > 0.03);
        assert!(grade_for(1.2) > grade_for(1.0));
        assert_eq!(grade_for(5.0), 0.08);
    }

    #[test]
    fn riding_at_the_target_takes_as_long_as_the_workout() {
        let tiles = profile(&workout(), FTP);
        let mut seconds = [0.0; 3];
        for tile in &tiles {
            let (part, effort) = match tile.effort {
                Some(effort) if effort < 0.5 => (0, effort),
                Some(effort) => (1, effort),
                None => (2, FREE_EFFORT),
            };
            seconds[part] += TILE / physics::speed_from_power(effort * FTP, tile.grade);
        }
        for (seconds, wanted) in seconds.into_iter().zip([120.0, 120.0, 60.0]) {
            assert!((seconds - wanted).abs() < 8.0, "{seconds} for {wanted}");
        }
    }

    #[test]
    fn the_lowest_gear_is_enough_for_everybody() {
        for ftp in [50.0, 100.0, 150.0, 300.0] {
            for tile in profile(&workout(), ftp) {
                let Some(effort) = tile.effort.filter(|effort| *effort > 1.0) else {
                    continue;
                };
                assert!(physics::power_at(SLOWEST, tile.grade) <= effort * ftp + 1.0);
            }
        }
    }

    #[test]
    fn the_land_follows_the_grade() {
        let terrain = Terrain::new(&profile(&workout(), FTP), 0, 200);
        let down = Terrain::middle(20);
        assert!(terrain.grade(down) < 0.0);
        assert!(terrain.height(down - 20.0) < terrain.height(down));
        let up = (0..400)
            .map(Terrain::middle)
            .find(|z| terrain.grade(*z) > 0.05)
            .unwrap();
        assert!(terrain.height(up - 5.0) > terrain.height(up));
        // The ground has no steps, and neither has the resistance.
        for i in 0..4000 {
            let z = 30.0 - i as f32 * 0.5;
            let step = (terrain.height(z) - terrain.height(z - 0.5)).abs();
            assert!(step < 0.2, "step of {step} at {z}");
            let change = (terrain.grade(z) - terrain.grade(z - 0.5)).abs();
            assert!(change < 0.003, "change of {change} at {z}");
        }
    }

    #[test]
    fn things_that_lie_meet_the_ground() {
        let terrain = Terrain::new(&profile(&workout(), FTP), 0, 100);
        for number in 0..150 {
            let z = Terrain::middle(number);
            let end =
                terrain.lying(0.0, z, 0.0) * Vec3::new(0.0, 0.0, -TILE / 2.0 * terrain.stretch(z));
            assert!((end.y - terrain.height(end.z)).abs() < 0.01);
        }
    }

    #[test]
    fn the_next_day_goes_on_where_the_last_ended() {
        let tiles = profile(&workout(), FTP);
        let houses = 20;
        let first = Terrain::new(&tiles, 0, houses);
        let second = Terrain::new(&tiles, Terrain::tiles_per_day(houses), houses);
        let day = LOT * houses as f32;
        assert_eq!(first.grade(-day - 30.0), second.grade(-30.0));
        assert!(second.effort(street::lot_z(0)).is_some());
    }

    #[test]
    fn flat_without_a_workout() {
        let terrain = Terrain::new(&[], 0, 50);
        assert_eq!(terrain.height(-300.0), 0.0);
        assert_eq!(terrain.grade(-300.0), 0.0);
        assert_eq!(terrain.effort(-300.0), None);
    }

    #[test]
    fn pieces_cover_a_stretch() {
        let pieces = Terrain::pieces(-12.0, -28.0);
        assert_eq!(pieces, [(-14.0, 4.0), (-20.0, 8.0), (-26.0, 4.0)]);
    }

    #[test]
    fn counts_down_each_part() {
        let workout = Workout::parse(
            "<workout_file><workout><SteadyState Duration='60' Power='0.6'/><SteadyState Duration='40' Power='0.9'/></workout></workout_file>",
            "two",
        )
        .unwrap();
        assert_eq!(workout.left_at(59.0), Some(1.0));
        assert_eq!(workout.left_at(60.0), Some(40.0));
        assert_eq!(workout.left_at(100.0), None);

        let terrain = Terrain::new(&profile(&workout, 200.0), 0, 100);
        let start = Terrain::middle(0) + TILE / 2.0;
        let lefts: Vec<f32> = (0..1500)
            .map_while(|i| terrain.left(start - 0.01 - i as f32 * 0.5))
            .collect();
        assert!((lefts[0] - 60.0).abs() < 0.1, "{}", lefts[0]);
        // Up only once, when the second part begins, and never in leaps.
        let ups = lefts.windows(2).filter(|pair| pair[1] > pair[0] + 0.01);
        assert_eq!(ups.count(), 1);
        let down = |pair: &[f32]| pair[0] - pair[1] < 0.3;
        assert!(lefts.windows(2).all(down));
        assert!(lefts[lefts.len() - 1] < 0.5);
        assert_eq!(Terrain::default().left(0.0), None);
    }
}
