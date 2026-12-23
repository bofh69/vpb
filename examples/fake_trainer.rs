//! Pretends to be a WiFi trainer with a rider and a heart rate strap, to try
//! the game without hardware:
//!
//!     cargo run --example fake_trainer -- [cadence]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use mdns_sd::{ServiceDaemon, ServiceInfo};
use tokio::net::TcpListener;
use vpb::sensors::{dircon::SERVICE_TYPE, fake};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cadence = match std::env::args().nth(1) {
        Some(cadence) => cadence.parse()?,
        None => 80.0,
    };
    let listener = TcpListener::bind("0.0.0.0:0").await?;
    let port = listener.local_addr()?.port();
    let service = ServiceInfo::new(
        SERVICE_TYPE,
        "Fake trainer",
        "vpb-fake-trainer.local.",
        "",
        port,
        &[("ble-service-uuids", "0x1826,0x180D")][..],
    )?
    .enable_addr_auto();
    let daemon = ServiceDaemon::new()?;
    // Wahoo's service name is longer than the standard allows.
    daemon.set_service_name_len_max(30)?;
    daemon.register(service)?;
    println!("Pedalling at {cadence} rpm on port {port}. Press Ctrl+C to stop.");

    let state = Arc::new(Mutex::new(fake::State {
        cadence,
        heart_rate: 128,
        ..Default::default()
    }));
    let shown = state.clone();
    tokio::spawn(async move {
        let mut last = None;
        loop {
            let target = shown.lock().unwrap().target;
            if last != Some(target) {
                match target {
                    Some(watts) => println!("Target power: {watts} W"),
                    None => println!("No target power"),
                }
                last = Some(target);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    fake::serve(listener, state).await?;
    Ok(())
}
