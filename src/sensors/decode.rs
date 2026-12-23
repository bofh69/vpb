//! Turns raw characteristic values into power, cadence and heart rate.
//!
//! Bluetooth and Wahoo's network protocol carry the same bytes, so this is
//! shared by both.

use std::time::{Duration, Instant};

use ftms::measurement::{
    MeasurementField, MeasurementKind, MeasurementOptions, decode_measurement,
};

pub const FITNESS_MACHINE: u16 = 0x1826;
pub const CYCLING_POWER: u16 = 0x1818;
pub const CYCLING_CADENCE: u16 = 0x1816;
pub const HEART_RATE: u16 = 0x180D;
pub const SERVICES: [u16; 4] = [FITNESS_MACHINE, CYCLING_POWER, CYCLING_CADENCE, HEART_RATE];

pub const INDOOR_BIKE_DATA: u16 = 0x2AD2;
pub const CONTROL_POINT: u16 = 0x2AD9;
pub const POWER_MEASUREMENT: u16 = 0x2A63;
pub const CADENCE_MEASUREMENT: u16 = 0x2A5B;
pub const HEART_RATE_MEASUREMENT: u16 = 0x2A37;
/// The characteristics worth subscribing to.
pub const NOTIFYING: [u16; 5] = [
    CONTROL_POINT,
    INDOOR_BIKE_DATA,
    POWER_MEASUREMENT,
    CADENCE_MEASUREMENT,
    HEART_RATE_MEASUREMENT,
];

/// A value that has not been refreshed for this long is no longer shown.
const STALE: Duration = Duration::from_secs(4);
/// Without a new crank event for this long, the rider has stopped pedalling.
const CRANK_STOPPED: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Watts.
    pub power: Option<f32>,
    /// Revolutions per minute.
    pub cadence: Option<f32>,
    /// Beats per minute.
    pub heart_rate: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Timed(Option<(f32, Instant)>);

impl Timed {
    fn set(&mut self, value: f32, now: Instant) {
        self.0 = Some((value, now));
    }

    fn get(&self, now: Instant) -> Option<f32> {
        self.0
            .filter(|(_, at)| now.saturating_duration_since(*at) < STALE)
            .map(|(value, _)| value)
    }
}

/// Cadence from the cumulative crank counters of power and cadence sensors.
#[derive(Clone, Copy, Debug, Default)]
struct Crank {
    last: Option<(u16, u16)>,
    moved: Option<Instant>,
}

impl Crank {
    /// `time` is in 1/1024 s. Both counters wrap around.
    fn feed(&mut self, revolutions: u16, time: u16, now: Instant) -> Option<f32> {
        let Some((last_revolutions, last_time)) = self.last.replace((revolutions, time)) else {
            self.moved = Some(now);
            return None;
        };
        let turns = revolutions.wrapping_sub(last_revolutions);
        let ticks = time.wrapping_sub(last_time);
        if turns == 0 || ticks == 0 {
            let still = self
                .moved
                .is_none_or(|at| now.saturating_duration_since(at) > CRANK_STOPPED);
            return still.then_some(0.0);
        }
        self.moved = Some(now);
        let rpm = f32::from(turns) * 60.0 * 1024.0 / f32::from(ticks);
        // A sensor that was reset can appear to jump.
        (rpm < 250.0).then_some(rpm)
    }
}

/// Keeps the latest values from one device.
#[derive(Debug, Default)]
pub struct Decoder {
    ftms_power: Timed,
    ftms_cadence: Timed,
    ftms_heart_rate: Timed,
    power: Timed,
    cadence: Timed,
    heart_rate: Timed,
    power_crank: Crank,
    cadence_crank: Crank,
}

impl Decoder {
    /// Takes one notification. Values it does not understand are ignored.
    pub fn feed(&mut self, characteristic: u16, data: &[u8], now: Instant) {
        match characteristic {
            INDOOR_BIKE_DATA => self.indoor_bike(data, now),
            POWER_MEASUREMENT => {
                self.cycling_power(data, now);
            }
            CADENCE_MEASUREMENT => {
                self.cycling_cadence(data, now);
            }
            HEART_RATE_MEASUREMENT => {
                if let Some(bpm) = heart_rate(data) {
                    self.heart_rate.set(f32::from(bpm), now);
                }
            }
            _ => {}
        }
    }

    /// The device's current values. A trainer can report the same value through
    /// several services; the Fitness Machine one is preferred.
    pub fn reading(&self, now: Instant) -> Reading {
        Reading {
            power: self.ftms_power.get(now).or(self.power.get(now)),
            cadence: self.ftms_cadence.get(now).or(self.cadence.get(now)),
            heart_rate: self
                .heart_rate
                .get(now)
                .or(self.ftms_heart_rate.get(now))
                .filter(|bpm| *bpm > 0.0),
        }
    }

    fn indoor_bike(&mut self, data: &[u8], now: Instant) {
        let Ok(raw) = decode_measurement(
            MeasurementKind::IndoorBike,
            data,
            MeasurementOptions::default(),
        ) else {
            return;
        };
        let value = |field: MeasurementField| {
            (raw.present & !raw.unavailable & field.mask() != 0)
                .then(|| raw.values[field.index()] as f32)
        };
        if let Some(watts) = value(MeasurementField::Power) {
            self.ftms_power.set(watts.max(0.0), now);
        }
        if let Some(half_turns) = value(MeasurementField::Cadence) {
            self.ftms_cadence.set(half_turns / 2.0, now);
        }
        if let Some(bpm) = value(MeasurementField::HeartRate) {
            self.ftms_heart_rate.set(bpm, now);
        }
    }

    fn cycling_power(&mut self, data: &[u8], now: Instant) -> Option<()> {
        let flags = u16_at(data, 0)?;
        self.power
            .set(f32::from(u16_at(data, 2)? as i16).max(0.0), now);
        let mut at = 4;
        for (bit, size) in [(0, 1), (2, 2), (4, 6)] {
            if flags & (1 << bit) != 0 {
                at += size;
            }
        }
        if flags & (1 << 5) != 0 {
            let rpm = self
                .power_crank
                .feed(u16_at(data, at)?, u16_at(data, at + 2)?, now);
            if let Some(rpm) = rpm {
                self.cadence.set(rpm, now);
            }
        }
        Some(())
    }

    fn cycling_cadence(&mut self, data: &[u8], now: Instant) -> Option<()> {
        let flags = *data.first()?;
        let at = if flags & 1 != 0 { 7 } else { 1 };
        if flags & 2 != 0 {
            let rpm = self
                .cadence_crank
                .feed(u16_at(data, at)?, u16_at(data, at + 2)?, now);
            if let Some(rpm) = rpm {
                self.cadence.set(rpm, now);
            }
        }
        Some(())
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

fn heart_rate(data: &[u8]) -> Option<u16> {
    if data.first()? & 1 == 0 {
        data.get(1).map(|bpm| u16::from(*bpm))
    } else {
        u16_at(data, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indoor_bike_data() {
        let now = Instant::now();
        let mut decoder = Decoder::default();
        // Speed, cadence (0.5 rpm) and power.
        decoder.feed(
            INDOOR_BIKE_DATA,
            &[0x44, 0, 0xC4, 0x09, 170, 0, 200, 0],
            now,
        );
        let reading = decoder.reading(now);
        assert_eq!(reading.cadence, Some(85.0));
        assert_eq!(reading.power, Some(200.0));
        assert_eq!(reading.heart_rate, None);
    }

    #[test]
    fn values_go_stale() {
        let now = Instant::now();
        let mut decoder = Decoder::default();
        decoder.feed(HEART_RATE_MEASUREMENT, &[0, 140], now);
        assert_eq!(decoder.reading(now).heart_rate, Some(140.0));
        assert_eq!(decoder.reading(now + STALE).heart_rate, None);
    }

    #[test]
    fn wide_heart_rate() {
        assert_eq!(heart_rate(&[1, 0x2C, 0x01]), Some(300));
        assert_eq!(heart_rate(&[1, 0x2C]), None);
        assert_eq!(heart_rate(&[]), None);
    }

    #[test]
    fn crank_cadence_across_wraparound() {
        let start = Instant::now();
        let mut decoder = Decoder::default();
        decoder.feed(CADENCE_MEASUREMENT, &[2, 0xFF, 0xFF, 0x00, 0xFE], start);
        assert_eq!(decoder.reading(start).cadence, None);
        // One turn in 1024 ticks is 60 rpm.
        let next = start + Duration::from_secs(1);
        decoder.feed(CADENCE_MEASUREMENT, &[2, 0, 0, 0x00, 0x02], next);
        assert_eq!(decoder.reading(next).cadence, Some(60.0));
    }

    #[test]
    fn stopped_crank_reads_zero() {
        let start = Instant::now();
        let mut decoder = Decoder::default();
        let packet = [2, 5, 0, 0, 4];
        decoder.feed(CADENCE_MEASUREMENT, &packet, start);
        let later = start + Duration::from_secs(3);
        decoder.feed(CADENCE_MEASUREMENT, &packet, later);
        assert_eq!(decoder.reading(later).cadence, Some(0.0));
    }

    #[test]
    fn power_meter_with_optional_fields() {
        let start = Instant::now();
        let mut decoder = Decoder::default();
        // Pedal balance, wheel and crank data present.
        let packet = |turns: u8, time: u16| {
            let mut data = vec![0b11_0001, 0, 250, 0, 50, 1, 0, 0, 0, 0, 0, turns, 0];
            data.extend(time.to_le_bytes());
            data
        };
        decoder.feed(POWER_MEASUREMENT, &packet(1, 0), start);
        decoder.feed(POWER_MEASUREMENT, &packet(2, 768), start);
        assert_eq!(decoder.reading(start).power, Some(250.0));
        assert_eq!(decoder.reading(start).cadence, Some(80.0));
    }

    #[test]
    fn truncated_packets_do_not_panic() {
        let now = Instant::now();
        let mut decoder = Decoder::default();
        for characteristic in NOTIFYING {
            for length in 0..12 {
                decoder.feed(characteristic, &vec![0xFF; length], now);
            }
        }
    }
}
