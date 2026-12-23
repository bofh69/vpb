//! How pedalling becomes speed, and speed becomes load on the trainer.

/// Turns of the wheel for one turn of the crank.
pub const GEARS: [f32; 12] = [
    1.2, 1.4, 1.6, 1.8, 2.05, 2.3, 2.6, 2.9, 3.25, 3.65, 4.1, 4.6,
];
pub const FIRST_GEAR: usize = 4;

const WHEEL_CIRCUMFERENCE: f32 = 2.1;
/// Weight of the bike and rider, 85 kg, in newtons.
const WEIGHT: f32 = 834.0;
const ROLLING: f32 = 4.2;
/// Half the air density times the drag area.
const AIR: f32 = 0.216;
/// The rider is assumed to pedal this fast if nothing measures it.
const ASSUMED_CADENCE: f32 = 80.0;

const LIGHTEST_LOAD: f32 = 25.0;
const HEAVIEST_LOAD: f32 = 600.0;

/// Speed in m/s when pedalling at `cadence`. `gear` is an index into `GEARS`.
pub fn speed_from_cadence(cadence: f32, gear: usize) -> f32 {
    cadence / 60.0 * GEARS[gear] * WHEEL_CIRCUMFERENCE
}

/// The watts it takes to hold a speed. Negative when a downhill gives more
/// than enough.
pub fn power_at(speed: f32, grade: f32) -> f32 {
    (ROLLING + WEIGHT * grade + AIR * speed * speed) * speed
}

/// The speed a bike rolls at down a hill without pedalling.
pub fn rolling_speed(grade: f32) -> f32 {
    ((-WEIGHT * grade - ROLLING) / AIR).max(0.0).sqrt()
}

/// The speed in m/s that `power` watts can hold.
pub fn speed_from_power(power: f32, grade: f32) -> f32 {
    let (mut low, mut high) = (rolling_speed(grade), 30.0);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if power_at(middle, grade) < power {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// The grade at which `power` watts hold a speed.
pub fn grade_at(power: f32, speed: f32) -> f32 {
    (power / speed - ROLLING - AIR * speed * speed) / WEIGHT
}

/// The speed the rider is pedalling for, or rolling to.
pub fn wanted_speed(cadence: Option<f32>, power: Option<f32>, gear: usize, grade: f32) -> f32 {
    match (cadence, power) {
        (Some(cadence), _) => speed_from_cadence(cadence, gear).max(rolling_speed(grade)),
        (None, power) => speed_from_power(power.unwrap_or(0.0), grade),
    }
}

/// How much a full brake slows the bike, in m/s².
const HARDEST_BRAKING: f32 = 7.0;

/// Moves the speed towards what the rider is pedalling for. The bike picks up
/// speed fairly quickly, but rolls on when the rider stops, though not for long
/// on an uphill. `brake` goes from 0 to 1: a light one makes the bike a bit
/// slower than the pedalling asks for, and a full one stops it.
pub fn step_speed(speed: f32, wanted: f32, grade: f32, brake: f32, seconds: f32) -> f32 {
    let time_constant = if wanted > speed {
        0.9
    } else {
        2.5 / (1.0 + 25.0 * grade.max(0.0))
    };
    let mut change = (wanted - speed) * (1.0 - (-seconds / time_constant).exp());
    if change > 0.0 {
        change *= 1.0 - brake;
    }
    let next = (speed + change - HARDEST_BRAKING * brake * seconds).max(0.0);
    if wanted < 0.01 && next < 0.2 {
        0.0
    } else {
        next
    }
}

/// Target power for the trainer: what the road would demand at this cadence and
/// gear, so pedalling faster, shifting up and hills are all felt in the legs.
/// `effort` scales it, 1.0 being realistic. With a workout's `target`, it stays
/// below half as much again, so that a hill met in a high gear is no wall.
pub fn trainer_load(
    cadence: Option<f32>,
    gear: usize,
    grade: f32,
    effort: f32,
    target: Option<f32>,
) -> i16 {
    let speed = speed_from_cadence(cadence.unwrap_or(ASSUMED_CADENCE), gear);
    let watts = (power_at(speed, grade) * effort)
        .min(target.map_or(HEAVIEST_LOAD, |target| target * 1.5))
        .clamp(LIGHTEST_LOAD, HEAVIEST_LOAD);
    // Rounded, so that small changes in cadence do not make it hunt.
    (watts / 5.0).round() as i16 * 5
}

/// The trainer's load in ERG mode: the power asked for, whatever the gear and
/// cadence. It gets easier for a rider who almost stops, or the pedals would be
/// too heavy to get going again.
pub fn erg_load(watts: f32, cadence: Option<f32>) -> i16 {
    let ease = cadence.map_or(1.0, |cadence| ((cadence - 20.0) / 30.0).clamp(0.4, 1.0));
    (watts * ease).clamp(LIGHTEST_LOAD, HEAVIEST_LOAD).round() as i16
}

/// The speed the rider is pedalling for in ERG mode. The trainer decides the
/// power, so the speed is what that gives on this road, and more or less for
/// those who pedal faster or slower than they usually do.
pub fn erg_speed(watts: f32, grade: f32, cadence: Option<f32>, usual: f32) -> f32 {
    let pace = cadence.map_or(1.0, |cadence| (cadence / usual).min(1.5));
    (speed_from_power(watts, grade) * pace).max(rolling_speed(grade))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_brake_slows_a_little() {
        // The speed it settles at, while still pedalling for 7 m/s.
        let settled = |brake: f32| {
            (0..1200).fold(7.0, |speed, _| {
                step_speed(speed, 7.0, 0.0, brake, 1.0 / 60.0)
            })
        };
        assert!((settled(0.0) - 7.0).abs() < 0.01);
        assert!((5.0..6.8).contains(&settled(0.1)), "{}", settled(0.1));
        assert!((1.0..settled(0.1)).contains(&settled(0.3)));
        assert_eq!(settled(1.0), 0.0);
        // And a harder one also stops it sooner.
        let after = |brake| step_speed(7.0, 0.0, 0.0, brake, 0.3);
        assert!(after(1.0) < after(0.5) && after(0.5) < after(0.0));
    }

    #[test]
    fn faster_pedalling_and_higher_gears_are_faster_and_harder() {
        for gear in 1..GEARS.len() {
            assert!(speed_from_cadence(80.0, gear) > speed_from_cadence(80.0, gear - 1));
            assert!(
                trainer_load(Some(90.0), gear, 0.0, 1.0, None)
                    >= trainer_load(Some(90.0), gear - 1, 0.0, 1.0, None)
            );
        }
        assert!(speed_from_cadence(90.0, 5) > speed_from_cadence(80.0, 5));
        assert!(
            trainer_load(Some(90.0), 8, 0.0, 1.0, None)
                > trainer_load(Some(70.0), 8, 0.0, 1.0, None)
        );
    }

    #[test]
    fn realistic_numbers() {
        // 30 km/h takes a bit over 150 W.
        let power = power_at(30.0 / 3.6, 0.0);
        assert!((150.0..180.0).contains(&power), "{power}");
        assert!((speed_from_power(power, 0.0) * 3.6 - 30.0).abs() < 0.1);
    }

    #[test]
    fn load_stays_within_limits() {
        assert_eq!(trainer_load(Some(0.0), 0, 0.0, 1.0, None), 25);
        assert_eq!(trainer_load(Some(200.0), 11, 0.0, 1.5, None), 600);
    }

    #[test]
    fn gears_still_matter_without_a_cadence_sensor() {
        assert!(trainer_load(None, 8, 0.0, 1.0, None) > trainer_load(None, 4, 0.0, 1.0, None));
        assert!(wanted_speed(None, Some(200.0), 4, 0.0) > wanted_speed(None, Some(100.0), 4, 0.0));
    }

    #[test]
    fn speed_follows_the_rider() {
        let mut speed = 0.0;
        for _ in 0..300 {
            speed = step_speed(speed, 7.0, 0.0, 0.0, 1.0 / 60.0);
        }
        assert!((speed - 7.0).abs() < 0.1);
        let rolling = step_speed(speed, 0.0, 0.0, 0.0, 0.5);
        let braking = step_speed(speed, 0.0, 0.0, 1.0, 0.5);
        assert!(braking < rolling && rolling < speed);
        for _ in 0..1200 {
            speed = step_speed(speed, 0.0, 0.0, 0.0, 1.0 / 60.0);
        }
        assert_eq!(speed, 0.0);
    }

    #[test]
    fn hills_change_the_load() {
        let load = |grade| trainer_load(Some(85.0), 4, grade, 1.0, None);
        assert!(load(0.05) > load(0.02) && load(0.02) > load(0.0));
        assert!(load(-0.02) < load(0.0));
        // Shifting down makes a hill easier.
        assert!(trainer_load(Some(85.0), 2, 0.05, 1.0, None) < load(0.05));
    }

    #[test]
    fn no_walls_in_a_workout() {
        assert_eq!(trainer_load(Some(85.0), 11, 0.07, 1.0, Some(200.0)), 300);
        assert_eq!(trainer_load(Some(85.0), 11, 0.07, 1.0, None), 600);
    }

    #[test]
    fn erg_mode_holds_the_power() {
        for cadence in [None, Some(50.0), Some(85.0), Some(120.0)] {
            assert_eq!(erg_load(183.0, cadence), 183);
        }
        // Easier to get going again.
        assert_eq!(erg_load(200.0, Some(0.0)), 80);
        assert_eq!(erg_load(2000.0, Some(90.0)), 600);
    }

    #[test]
    fn erg_mode_speed() {
        let usual = erg_speed(150.0, 0.0, Some(80.0), 80.0);
        assert_eq!(usual, speed_from_power(150.0, 0.0));
        assert_eq!(erg_speed(150.0, 0.0, None, 80.0), usual);
        assert!(erg_speed(200.0, 0.0, Some(80.0), 80.0) > usual);
        assert!(erg_speed(150.0, 0.03, Some(80.0), 80.0) < usual);
        assert!(erg_speed(150.0, 0.0, Some(95.0), 80.0) > usual * 1.15);
        assert_eq!(erg_speed(150.0, 0.0, Some(0.0), 80.0), 0.0);
        assert_eq!(
            erg_speed(150.0, -0.02, Some(0.0), 80.0),
            rolling_speed(-0.02)
        );
    }

    #[test]
    fn rolling_downhill() {
        assert_eq!(rolling_speed(0.0), 0.0);
        let speed = rolling_speed(-0.02);
        assert!((6.0..9.0).contains(&speed), "{speed}");
        assert!(power_at(speed, -0.02).abs() < 0.1);
        assert_eq!(wanted_speed(Some(0.0), None, 4, -0.02), speed);
        assert_eq!(wanted_speed(Some(0.0), None, 4, 0.05), 0.0);
        assert!(speed_from_power(150.0, -0.02) > speed_from_power(150.0, 0.0));
    }

    #[test]
    fn stops_sooner_on_an_uphill() {
        assert!(step_speed(6.0, 0.0, 0.06, 0.0, 0.5) < step_speed(6.0, 0.0, 0.0, 0.0, 0.5));
    }
}
