//! Lists the trainers and sensors that can be found:
//!
//!     cargo run --example scan -- [seconds]

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use vpb::sensors::Sensors;

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .map_or(15, |seconds| seconds.parse().expect("a number of seconds"));
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut sensors = Sensors::default();
    sensors.scan(true);
    let mut shown = Vec::new();
    while Instant::now() < end {
        sensors.poll();
        if let Some(problem) = sensors.problem.take() {
            println!("{problem}");
        }
        for device in sensors.devices.values() {
            if !shown.contains(&device.info.id) {
                let info = &device.info;
                println!(
                    "{} ({}) {:04X?}",
                    info.name,
                    info.via.label(),
                    info.services
                );
                shown.push(info.id.clone());
            }
        }
        sleep(Duration::from_millis(100));
    }
    println!("{} found", shown.len());
}
