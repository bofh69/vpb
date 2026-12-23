//! How pedalling becomes speed, and speed becomes load on the trainer.

/// Turns of the wheel for one turn of the crank.
pub const GEARS: [f32; 12] = [
    1.2, 1.4, 1.6, 1.8, 2.05, 2.3, 2.6, 2.9, 3.25, 3.65, 4.1, 4.6,
];
pub const FIRST_GEAR: usize = 4;

const WHEEL_CIRCUMFERENCE: f32 = 2.1;
/// Rolling resistance of a 85 kg bike and rider, in newtons.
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

/// The watts it takes to hold a speed on a flat road.
pub fn power_at(speed: f32) -> f32 {
    (ROLLING + AIR * speed * speed) * speed
}

/// The speed in m/s that `power` watts can hold on a flat road.
pub fn speed_from_power(power: f32) -> f32 {
    let (mut low, mut high) = (0.0, 30.0);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if power_at(middle) < power {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// The speed the rider is pedalling for.
pub fn wanted_speed(cadence: Option<f32>, power: Option<f32>, gear: usize) -> f32 {
    match (cadence, power) {
        (Some(cadence), _) => speed_from_cadence(cadence, gear),
        (None, Some(power)) => speed_from_power(power),
        (None, None) => 0.0,
    }
}

/// Moves the speed towards what the rider is pedalling for. The bike picks up
/// speed fairly quickly, but rolls on when the rider stops.
pub fn step_speed(speed: f32, wanted: f32, braking: bool, seconds: f32) -> f32 {
    if braking {
        return (speed - 7.0 * seconds).max(0.0);
    }
    let time_constant = if wanted > speed { 0.9 } else { 2.5 };
    let next = speed + (wanted - speed) * (1.0 - (-seconds / time_constant).exp());
    if wanted == 0.0 && next < 0.2 {
        0.0
    } else {
        next
    }
}

/// Target power for the trainer: what the road would demand at this cadence and
/// gear, so both pedalling faster and shifting up are felt in the legs.
/// `effort` scales it, 1.0 being realistic.
pub fn trainer_load(cadence: Option<f32>, gear: usize, effort: f32) -> i16 {
    let speed = speed_from_cadence(cadence.unwrap_or(ASSUMED_CADENCE), gear);
    let watts = (power_at(speed) * effort).clamp(LIGHTEST_LOAD, HEAVIEST_LOAD);
    // Rounded, so that small changes in cadence do not make it hunt.
    (watts / 5.0).round() as i16 * 5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_pedalling_and_higher_gears_are_faster_and_harder() {
        for gear in 1..GEARS.len() {
            assert!(speed_from_cadence(80.0, gear) > speed_from_cadence(80.0, gear - 1));
            assert!(trainer_load(Some(90.0), gear, 1.0) >= trainer_load(Some(90.0), gear - 1, 1.0));
        }
        assert!(speed_from_cadence(90.0, 5) > speed_from_cadence(80.0, 5));
        assert!(trainer_load(Some(90.0), 8, 1.0) > trainer_load(Some(70.0), 8, 1.0));
    }

    #[test]
    fn realistic_numbers() {
        // 30 km/h takes a bit over 150 W.
        let power = power_at(30.0 / 3.6);
        assert!((150.0..180.0).contains(&power), "{power}");
        assert!((speed_from_power(power) * 3.6 - 30.0).abs() < 0.1);
    }

    #[test]
    fn load_stays_within_limits() {
        assert_eq!(trainer_load(Some(0.0), 0, 1.0), 25);
        assert_eq!(trainer_load(Some(200.0), 11, 1.5), 600);
    }

    #[test]
    fn gears_still_matter_without_a_cadence_sensor() {
        assert!(trainer_load(None, 8, 1.0) > trainer_load(None, 4, 1.0));
        assert!(wanted_speed(None, Some(200.0), 4) > wanted_speed(None, Some(100.0), 4));
    }

    #[test]
    fn speed_follows_the_rider() {
        let mut speed = 0.0;
        for _ in 0..300 {
            speed = step_speed(speed, 7.0, false, 1.0 / 60.0);
        }
        assert!((speed - 7.0).abs() < 0.1);
        let rolling = step_speed(speed, 0.0, false, 0.5);
        let braking = step_speed(speed, 0.0, true, 0.5);
        assert!(braking < rolling && rolling < speed);
        for _ in 0..1200 {
            speed = step_speed(speed, 0.0, false, 1.0 / 60.0);
        }
        assert_eq!(speed, 0.0);
    }
}
