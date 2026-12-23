//! Connects to a Zwift Ride and shows which buttons are pressed on it:
//!
//!     cargo run --example zwift_ride -- [seconds]

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use bevy::prelude::*;
use vpb::sensors::{self, ConnectionState, Sensors, Slot, ride::RideButtons};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .map_or(60, |seconds| seconds.parse().expect("a number of seconds"));
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, sensors::plugin));
    app.world_mut().resource_mut::<Sensors>().scan(true);
    println!("Searching. Press a button on it to wake it up.");
    let mut state = ConnectionState::Disconnected;
    let mut names = String::new();
    while Instant::now() < end {
        app.update();
        let mut sensors = app.world_mut().resource_mut::<Sensors>();
        if let Some(problem) = sensors.problem.take() {
            println!("{problem}");
        }
        if let Some(device) = sensors.slot(Slot::Buttons) {
            if device.state != state {
                state = device.state.clone();
                println!("{}: {state:?}", device.info.name);
            }
        } else {
            let ride = sensors
                .devices
                .values()
                .find(|device| Slot::Buttons.fits(&device.info))
                .map(|device| device.info.id.clone());
            if ride.is_some() {
                sensors.assign(Slot::Buttons, ride);
                sensors.scan(false);
            }
        }
        let new = app.world().resource::<RideButtons>().names();
        if new != names {
            names = new;
            println!("Pressed: {names}");
        }
        sleep(Duration::from_millis(10));
    }
}
