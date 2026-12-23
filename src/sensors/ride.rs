//! The buttons of a Zwift Ride's handlebars.
//!
//! It sends a message when a button changes: a type, and then a protobuf with a
//! map of the buttons, in which a 0 is a pressed one, and how far the paddles
//! are pushed. The left side also sends what is pressed on the right one.

use bevy::prelude::Resource;

/// The service it announces.
pub const CONTROLLER: u16 = 0xFC82;
/// Its characteristics have UUIDs of Zwift's own. These are their first parts.
pub const BUTTONS: u16 = 2;
pub const COMMANDS: u16 = 3;
pub const ANSWERS: u16 = 4;
/// It says nothing until it has been greeted.
pub const GREETING: &[u8] = b"RideOn";
/// Newer ones also need this.
pub const START: &[u8] = &[0xFF, 0x04, 0x00];

const KEYPAD: u8 = 0x23;

pub const LEFT: u32 = 0x1;
pub const UP: u32 = 0x2;
pub const RIGHT: u32 = 0x4;
pub const DOWN: u32 = 0x8;
pub const A: u32 = 0x10;
pub const B: u32 = 0x20;
pub const Y: u32 = 0x40;
pub const Z: u32 = 0x80;
/// The two shifters of each side.
pub const LEFT_SHIFTERS: u32 = 0x100 | 0x200;
pub const RIGHT_SHIFTERS: u32 = 0x1000 | 0x2000;
/// The buttons with a lightning bolt, one on each side.
pub const BOLTS: u32 = 0x400 | 0x4000;

const NAMES: [(u32, &str); 11] = [
    (LEFT, "left"),
    (UP, "up"),
    (RIGHT, "right"),
    (DOWN, "down"),
    (A, "A"),
    (B, "B"),
    (Y, "Y"),
    (Z, "Z"),
    (LEFT_SHIFTERS, "left shifter"),
    (RIGHT_SHIFTERS, "right shifter"),
    (BOLTS, "bolt"),
];

/// Paddles seldom rest exactly in the middle, so this much is ignored.
const DEAD: f32 = 0.25;

/// How far a paddle is pushed one way, beginning gently where the dead zone ends.
fn live(push: f32) -> f32 {
    ((push - DEAD) / (1.0 - DEAD)).max(0.0)
}

/// What is pressed at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pressed {
    pub buttons: u32,
    /// How far the left and right paddles are pushed: from -1, all the way in
    /// towards the middle of the handlebars, to 1, all the way out.
    pub paddles: [f32; 2],
}

/// What is pressed now, and what was since the game last looked.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RideButtons {
    now: Pressed,
    new: u32,
}

impl RideButtons {
    pub fn update(&mut self, pressed: Pressed) {
        // It repeats itself while a button is held.
        self.new |= pressed.buttons & !self.now.buttons;
        self.now = pressed;
    }

    /// The buttons pressed since the last call, however briefly.
    pub fn take_new(&mut self) -> u32 {
        std::mem::take(&mut self.new)
    }

    pub fn held(&self, buttons: u32) -> bool {
        self.now.buttons & buttons != 0
    }

    /// Steering, by pushing the paddles out: from -1 for the left one to 1 for
    /// the right one.
    pub fn steer(&self) -> f32 {
        let [left, right] = self.now.paddles.map(live);
        right - left
    }

    /// Braking, by pushing a paddle in: from 0 to 1. The hardest push counts.
    pub fn brake(&self) -> f32 {
        let [left, right] = self.now.paddles.map(|push| live(-push));
        left.max(right)
    }

    /// The names of what is pressed, to see that it works.
    pub fn names(&self) -> String {
        let mut names: Vec<&str> = NAMES
            .iter()
            .filter(|(button, _)| self.held(*button))
            .map(|(_, name)| *name)
            .collect();
        for (push, inwards, outwards) in [
            (self.now.paddles[0], "left paddle in", "left paddle out"),
            (self.now.paddles[1], "right paddle in", "right paddle out"),
        ] {
            if push < -DEAD {
                names.push(inwards);
            } else if push > DEAD {
                names.push(outwards);
            }
        }
        names.join(", ")
    }
}

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = data.split_first()?;
        *data = rest;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Reads a field of a protobuf: its number and value.
fn field<'a>(data: &mut &'a [u8]) -> Option<(u64, Value<'a>)> {
    let key = varint(data)?;
    let mut bytes = |length: usize| {
        let (value, rest) = data.split_at_checked(length)?;
        *data = rest;
        Some(Value::Bytes(value))
    };
    let value = match key & 7 {
        0 => Value::Number(varint(data)?),
        1 => bytes(8)?,
        2 => {
            let length = usize::try_from(varint(data)?).ok()?;
            let (value, rest) = data.split_at_checked(length)?;
            *data = rest;
            Value::Bytes(value)
        }
        5 => bytes(4)?,
        _ => return None,
    };
    Some((key >> 3, value))
}

/// Which paddle, and how far it is pushed to the right. Zeros are left out of messages.
fn paddle(mut data: &[u8]) -> Option<(usize, f32)> {
    let (mut side, mut push) = (0, 0);
    while !data.is_empty() {
        match field(&mut data)? {
            (1, Value::Number(value)) => side = value,
            // Signed numbers alternate between positive and negative.
            (2, Value::Number(value)) => push = (value >> 1) as i64 ^ -((value & 1) as i64),
            _ => {}
        }
    }
    Some((
        usize::try_from(side).ok()?,
        (push as f32 / 100.0).clamp(-1.0, 1.0),
    ))
}

/// Reads a message. `None` if it is not about the buttons, or broken.
pub fn decode(message: &[u8]) -> Option<Pressed> {
    let (&KEYPAD, mut data) = message.split_first()? else {
        return None;
    };
    let mut pressed = Pressed::default();
    let mut known = false;
    while !data.is_empty() {
        match field(&mut data)? {
            (1, Value::Number(map)) => {
                pressed.buttons = !(map as u32);
                known = true;
            }
            (3, Value::Bytes(data)) => {
                let (side, push) = paddle(data)?;
                if let Some(paddle) = pressed.paddles.get_mut(side) {
                    // To the left is out for the left one.
                    *paddle = if side == 0 { -push } else { push };
                }
            }
            _ => {}
        }
    }
    known.then_some(pressed)
}

/// Whether an announcement is from the side to connect to. `kind` is the first
/// byte that Zwift adds to it.
pub fn is_ride(kind: Option<u8>, name: &str) -> bool {
    const LEFT_SIDE: u8 = 8;
    const RIGHT_SIDE: u8 = 7;
    match kind {
        Some(LEFT_SIDE) => true,
        Some(RIGHT_SIDE) => false,
        _ => name.contains("Zwift Ride") || name.contains("Zwift SF2"),
    }
}

/// From this version of its firmware on, it only works with other programs
/// after Zwift has unlocked it.
pub fn is_locked_version(firmware: &str) -> bool {
    let mut numbers = firmware
        .trim_matches(|c: char| c.is_whitespace() || c == '\0')
        .split('.')
        .map(|number| number.parse::<u32>().unwrap_or(0));
    let version = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    version >= (1, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: [u8; 7] = [0x23, 0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];

    fn buttons(message: &[u8]) -> u32 {
        decode(message).unwrap().buttons
    }

    #[test]
    fn reads_buttons() {
        assert_eq!(decode(&IDLE), Some(Pressed::default()));
        assert_eq!(buttons(&[0x23, 0x08, 0xFF, 0xDF, 0xFF, 0xFF, 0x0F]), 0x1000);
        assert_eq!(buttons(&[0x23, 0x08, 0xFF, 0xFD, 0xFF, 0xFF, 0x0F]), 0x100);
        assert_eq!(
            buttons(&[0x23, 0x08, 0xEE, 0xFF, 0xFF, 0xFF, 0x0F]),
            LEFT | A
        );
    }

    #[test]
    fn reads_paddles() {
        let paddles = |rest: &[u8]| decode(&[&IDLE, rest].concat()).unwrap().paddles;
        // The left one all the way, as -100.
        assert_eq!(paddles(&[0x1A, 3, 0x10, 0xC7, 0x01]), [1.0, 0.0]);
        // The other way, as 100.
        assert_eq!(paddles(&[0x1A, 3, 0x10, 0xC8, 0x01]), [-1.0, 0.0]);
        // The right one a bit, as 10 and -10.
        assert_eq!(paddles(&[0x1A, 4, 0x08, 1, 0x10, 20]), [0.0, 0.1]);
        assert_eq!(paddles(&[0x1A, 4, 0x08, 1, 0x10, 19]), [0.0, -0.1]);
        // At rest, along with two that do not exist.
        let rest = [0x1A, 0, 0x1A, 2, 8, 1, 0x1A, 2, 8, 2, 0x1A, 2, 8, 3];
        assert_eq!(paddles(&rest), [0.0, 0.0]);
    }

    #[test]
    fn ignores_other_and_broken_messages() {
        for message in [
            &b""[..],
            b"RideOn\x01\x03",
            &[0x15],
            &[0x19, 0x08, 0x00, 0x10, 0x5A],
            &[0x23],
            &IDLE[..4],
            &[0x23, 0x1A, 200, 1],
            &[
                0x23, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            ],
        ] {
            assert_eq!(decode(message), None, "{message:?}");
        }
    }

    #[test]
    fn a_press_counts_once() {
        let press = |buttons| Pressed {
            buttons,
            ..Default::default()
        };
        let mut ride = RideButtons::default();
        ride.update(press(A));
        ride.update(press(A));
        assert_eq!(ride.take_new(), A);
        ride.update(press(A | B));
        assert_eq!(ride.take_new(), B);
        assert!(ride.held(A) && ride.held(B));
        assert_eq!(ride.names(), "A, B");
        // Pressed and let go between two frames.
        ride.update(press(0));
        ride.update(press(Z));
        ride.update(press(0));
        assert_eq!(ride.take_new(), Z);
        assert_eq!(ride.take_new(), 0);
    }

    #[test]
    fn paddles_steer_and_brake() {
        let mut ride = RideButtons::default();
        let mut push = |left, right| {
            ride.update(Pressed {
                buttons: 0,
                paddles: [left, right],
            });
            (ride.steer(), ride.brake())
        };
        // They have a dead zone.
        assert_eq!(push(0.2, -0.2), (0.0, 0.0));
        assert_eq!(push(1.0, 0.0), (-1.0, 0.0));
        assert_eq!(push(0.0, 1.0), (1.0, 0.0));
        assert!((0.3..0.4).contains(&push(0.0, 0.5).0));
        assert_eq!(push(-1.0, 0.0), (0.0, 1.0));
        assert_eq!(push(0.0, -1.0), (0.0, 1.0));
        assert!((0.3..0.4).contains(&push(-0.5, 0.0).1));
        assert_eq!(push(-0.5, -1.0), (0.0, 1.0));
        // Steering while braking.
        assert_eq!(push(1.0, -1.0), (-1.0, 1.0));
    }

    #[test]
    fn knows_a_ride_from_other_devices() {
        assert!(is_ride(Some(8), ""));
        assert!(is_ride(None, "Zwift Ride"));
        // The right side, a Click, and a trainer with Zwift's service.
        assert!(!is_ride(Some(7), "Zwift Ride"));
        assert!(!is_ride(Some(9), "Zwift Click"));
        assert!(!is_ride(None, "KICKR CORE 1234"));
        assert!(!is_locked_version("1.2.0.24"));
        assert!(is_locked_version("1.3.0\0") && is_locked_version("2.0"));
        assert!(!is_locked_version(""));
    }
}
