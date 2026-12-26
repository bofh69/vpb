//! What the player wants, from the keyboard, game controllers and a Zwift Ride.

use bevy::{input::InputSystems, prelude::*};

use crate::sensors::ride::{self, RideButtons};

/// How far a stick is pushed to count as a press in the menus, and how far back
/// it must come before the next one.
const PUSHED: f32 = 0.6;
const LET_GO: f32 = 0.35;

/// Sticks seldom rest exactly in the middle, so this much is ignored.
const DEAD: f32 = 0.15;

/// This frame's wishes. All but the first three are only true in the frame when
/// something is pressed.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Controls {
    /// From -1, all the way left, to 1.
    pub steer: f32,
    /// From -1 for slower to 1 for faster, for riders without sensors.
    pub cadence: f32,
    /// From 0 to 1, as hard as it goes.
    pub brake: f32,
    pub shift_up: bool,
    pub shift_down: bool,
    pub throw: bool,
    /// Hard enough to break a window.
    pub throw_hard: bool,
    pub pause: bool,
    // In the menus:
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// From -1 for down to 1 for up, for as long as it is held.
    pub scroll: f32,
    pub choose: bool,
    pub back: bool,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Controls>()
        .init_resource::<RideButtons>()
        .add_systems(PreUpdate, read.after(InputSystems));
}

/// Begins gently where the dead zone ends.
fn live(axis: f32) -> f32 {
    ((axis.abs() - DEAD) / (1.0 - DEAD)).max(0.0) * axis.signum()
}

/// Up, down, left and right.
fn directions(stick: Vec2) -> [f32; 4] {
    [stick.y, -stick.y, -stick.x, stick.x]
}

pub fn read(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut ride: ResMut<RideButtons>,
    mut controls: ResMut<Controls>,
    mut pushed: Local<[bool; 4]>,
) {
    use GamepadButton as Button;
    let held = |options: [KeyCode; 2]| f32::from(keys.any_pressed(options));
    let pad_pressed = |button: Button| pads.iter().any(|pad| pad.just_pressed(button));

    let mut steer =
        held([KeyCode::ArrowRight, KeyCode::KeyD]) - held([KeyCode::ArrowLeft, KeyCode::KeyA]);
    let mut cadence = held([KeyCode::KeyW; 2]) - held([KeyCode::KeyS; 2]);
    let mut brake = held([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut scroll = held([KeyCode::ArrowUp; 2]) - held([KeyCode::ArrowDown; 2]);
    let mut furthest = [0.0_f32; 4];
    for pad in &pads {
        steer += live(pad.left_stick().x) + pad.dpad().x;
        cadence += live(pad.right_stick().y);
        scroll += live(pad.left_stick().y) + pad.dpad().y;
        brake = brake
            .max(live(pad.get(Button::LeftTrigger2).unwrap_or(0.0)))
            .max(f32::from(pad.pressed(Button::East)));
        for (furthest, push) in furthest.iter_mut().zip(directions(pad.left_stick())) {
            *furthest = furthest.max(push);
        }
    }
    let new = ride.take_new();
    let ride_pressed = |buttons: u32| new & buttons != 0;
    let ride_held = |button: u32| f32::from(ride.held(button));
    steer += ride_held(ride::RIGHT) - ride_held(ride::LEFT) + ride.steer();
    cadence += ride_held(ride::UP) - ride_held(ride::DOWN);
    scroll += ride_held(ride::UP) - ride_held(ride::DOWN);
    brake = brake.max(ride.brake());

    let mut stick = [false; 4];
    for i in 0..4 {
        stick[i] = furthest[i] > PUSHED && !pushed[i];
        pushed[i] = furthest[i] > if pushed[i] { LET_GO } else { PUSHED };
    }

    *controls = Controls {
        steer: steer.clamp(-1.0, 1.0),
        cadence: cadence.clamp(-1.0, 1.0),
        brake: brake.clamp(0.0, 1.0),
        shift_up: keys.just_pressed(KeyCode::ArrowUp)
            || pad_pressed(Button::RightTrigger)
            || ride_pressed(ride::RIGHT_SHIFTERS),
        shift_down: keys.just_pressed(KeyCode::ArrowDown)
            || pad_pressed(Button::LeftTrigger)
            || ride_pressed(ride::LEFT_SHIFTERS),
        throw: keys.just_pressed(KeyCode::Space)
            || pad_pressed(Button::South)
            || pad_pressed(Button::RightTrigger2)
            || ride_pressed(ride::Z | ride::BOLTS),
        throw_hard: keys.just_pressed(KeyCode::KeyE)
            || pad_pressed(Button::West)
            || ride_pressed(ride::Y),
        pause: keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyP])
            || pad_pressed(Button::Start)
            || ride_pressed(ride::B),
        up: keys.just_pressed(KeyCode::ArrowUp)
            || pad_pressed(Button::DPadUp)
            || stick[0]
            || ride_pressed(ride::UP),
        down: keys.just_pressed(KeyCode::ArrowDown)
            || pad_pressed(Button::DPadDown)
            || stick[1]
            || ride_pressed(ride::DOWN),
        left: keys.just_pressed(KeyCode::ArrowLeft)
            || pad_pressed(Button::DPadLeft)
            || stick[2]
            || ride_pressed(ride::LEFT),
        right: keys.just_pressed(KeyCode::ArrowRight)
            || pad_pressed(Button::DPadRight)
            || stick[3]
            || ride_pressed(ride::RIGHT),
        scroll: scroll.clamp(-1.0, 1.0),
        choose: keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
            || pad_pressed(Button::South)
            || ride_pressed(ride::A),
        back: keys.just_pressed(KeyCode::Escape)
            || pad_pressed(Button::East)
            || pad_pressed(Button::Start)
            || ride_pressed(ride::B),
    };
}

#[cfg(test)]
mod tests {
    use bevy::input::{
        InputPlugin,
        gamepad::{
            GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
            RawGamepadButtonChangedEvent, RawGamepadEvent,
        },
    };

    use super::*;

    struct Pad(App, Entity);

    impl Pad {
        fn new() -> Self {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, InputPlugin, plugin));
            let pad = app.world_mut().spawn_empty().id();
            app.world_mut().write_message(GamepadConnectionEvent::new(
                pad,
                GamepadConnection::Connected {
                    name: "Test".into(),
                    vendor_id: None,
                    product_id: None,
                },
            ));
            app.update();
            Self(app, pad)
        }

        fn update(&mut self) -> Controls {
            self.0.update();
            self.0.world().resource::<Controls>().clone()
        }

        fn button(&mut self, button: GamepadButton, value: f32) -> Controls {
            let event = RawGamepadButtonChangedEvent::new(self.1, button, value);
            self.0
                .world_mut()
                .write_message(RawGamepadEvent::from(event));
            self.update()
        }

        fn axis(&mut self, axis: GamepadAxis, value: f32) -> Controls {
            let event = RawGamepadAxisChangedEvent::new(self.1, axis, value);
            self.0
                .world_mut()
                .write_message(RawGamepadEvent::from(event));
            self.update()
        }
    }

    #[test]
    fn a_button_counts_once() {
        let mut pad = Pad::new();
        for (button, wish) in [
            (
                GamepadButton::South,
                (|c| c.throw && c.choose) as fn(&Controls) -> bool,
            ),
            (GamepadButton::RightTrigger, |c| c.shift_up && !c.up),
            (GamepadButton::LeftTrigger, |c| c.shift_down && !c.down),
            (GamepadButton::West, |c| c.throw_hard && !c.throw),
            (GamepadButton::Start, |c| c.pause && c.back),
            (GamepadButton::DPadUp, |c| c.up && !c.shift_up),
        ] {
            assert!(wish(&pad.button(button, 1.0)), "{button:?}");
            assert!(!wish(&pad.update()), "{button:?} held");
            assert_eq!(pad.button(button, 0.0), Controls::default());
        }
    }

    #[test]
    fn steering_is_gradual() {
        let mut pad = Pad::new();
        let half = pad.axis(GamepadAxis::LeftStickX, 0.5).steer;
        assert!((0.3..0.7).contains(&half), "{half}");
        assert_eq!(pad.axis(GamepadAxis::LeftStickX, -1.0).steer, -1.0);
        // A worn stick that does not quite come back does not turn the bike.
        assert_eq!(pad.axis(GamepadAxis::LeftStickX, 0.12).steer, 0.0);
        assert_eq!(pad.button(GamepadButton::DPadRight, 1.0).steer, 1.0);
    }

    #[test]
    fn brakes_while_held() {
        let mut pad = Pad::new();
        for button in [GamepadButton::LeftTrigger2, GamepadButton::East] {
            assert_eq!(pad.button(button, 1.0).brake, 1.0);
            assert_eq!(pad.update().brake, 1.0);
            assert_eq!(pad.button(button, 0.0).brake, 0.0);
        }
    }

    #[test]
    fn the_trigger_brakes_gradually() {
        let mut pad = Pad::new();
        let light = pad.button(GamepadButton::LeftTrigger2, 0.3).brake;
        let half = pad.button(GamepadButton::LeftTrigger2, 0.6).brake;
        assert!(0.0 < light && light < half && half < 1.0, "{light} {half}");
        assert_eq!(pad.button(GamepadButton::LeftTrigger2, 0.1).brake, 0.0);
    }

    #[test]
    fn the_stick_moves_one_step_in_menus() {
        let mut pad = Pad::new();
        assert!(pad.axis(GamepadAxis::LeftStickY, -0.9).down);
        assert!(!pad.update().down);
        // Shaking a bit does not count as a new push.
        assert!(!pad.axis(GamepadAxis::LeftStickY, -0.5).down);
        assert!(!pad.axis(GamepadAxis::LeftStickY, -0.9).down);
        pad.axis(GamepadAxis::LeftStickY, 0.0);
        assert!(pad.axis(GamepadAxis::LeftStickY, -0.9).down);
    }

    #[test]
    fn a_zwift_ride_works_too() {
        let mut pad = Pad::new();
        let mut press = |buttons, paddles| {
            pad.0
                .world_mut()
                .resource_mut::<RideButtons>()
                .update(ride::Pressed { buttons, paddles });
            (pad.update(), pad.update())
        };
        for (button, wish) in [
            (ride::A, (|c| c.choose && !c.throw) as fn(&Controls) -> bool),
            (ride::Z, |c| c.throw && !c.throw_hard && !c.pause && !c.back),
            (0x400, |c| c.throw && !c.choose),
            (0x4000, |c| c.throw && !c.choose),
            (ride::Y, |c| c.throw_hard && !c.throw),
            (ride::B, |c| c.pause && c.back && c.brake == 0.0),
            (0x100, |c| c.shift_down && !c.down),
            (0x200, |c| c.shift_down && !c.down),
            (0x1000, |c| c.shift_up && !c.up),
            (0x2000, |c| c.shift_up && !c.up),
            (ride::UP, |c| c.up && !c.shift_up),
            (ride::DOWN, |c| c.down && !c.shift_down),
            (ride::LEFT, |c| c.left),
            (ride::RIGHT, |c| c.right),
        ] {
            let (first, held) = press(button, [0.0; 2]);
            assert!(wish(&first), "{button:#x}");
            assert!(!wish(&held), "{button:#x} held");
            assert_eq!(press(0, [0.0; 2]).0, Controls::default());
        }
        for paddles in [[-1.0, 0.0], [0.0, -1.0]] {
            let (first, held) = press(0, paddles);
            assert_eq!((first.brake, held.brake, held.steer), (1.0, 1.0, 0.0));
        }
        assert_eq!(press(ride::LEFT, [0.0; 2]).1.steer, -1.0);
        assert_eq!(press(0, [1.0, 0.0]).1.steer, -1.0);
        assert_eq!(press(0, [1.0, 0.0]).1.brake, 0.0);
        let light = press(0, [-0.5, 0.0]).1.brake;
        assert!((0.3..0.4).contains(&light), "{light}");
        assert_eq!(press(0, [0.0, 1.0]).1.steer, 1.0);
    }

    #[test]
    fn the_keyboard_still_works() {
        let mut pad = Pad::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyA);
        keys.press(KeyCode::ShiftLeft);
        pad.0.insert_resource(keys);
        let controls = pad.update();
        assert_eq!(controls.steer, -1.0);
        assert_eq!(controls.brake, 1.0);
    }
}
