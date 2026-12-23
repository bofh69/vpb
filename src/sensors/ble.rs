//! Bluetooth LE scanning and connections.

use std::time::Duration;

use btleplug::{
    Result,
    api::{
        Central, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter,
        WriteType, bleuuid::uuid_from_u16,
    },
    platform::{Adapter, Manager, Peripheral},
};
use futures::StreamExt;
use tokio::{
    sync::{Mutex, OnceCell, mpsc},
    task::JoinHandle,
    time::interval,
};
use uuid::Uuid;

use super::{Notification, decode, ride};

/// The company that adds data to its announcements.
const ZWIFT: u16 = 0x094A;
/// The UUIDs of its characteristics are this, with a number first.
const ZWIFT_BASE: u128 = 0x00000000_19CA_4651_86E5_FA29DCDD09D1;
const FIRMWARE: u16 = 0x2A26;

/// The UUID with this short form.
fn long_uuid(short: u16) -> Uuid {
    match short {
        ride::BUTTONS..=ride::ANSWERS => Uuid::from_u128(ZWIFT_BASE | u128::from(short) << 96),
        _ => uuid_from_u16(short),
    }
}

/// The short form of a UUID, if it is a standard one or one of a Zwift Ride's.
pub fn short_uuid(uuid: Uuid) -> Option<u16> {
    let short = (uuid.as_u128() >> 96) as u16;
    (long_uuid(short) == uuid).then_some(short)
}

#[derive(Default)]
pub struct Radio {
    adapter: OnceCell<Adapter>,
    /// Whether to scan. Also held while connecting, as many adapters cannot
    /// scan and connect at once.
    scanning: Mutex<bool>,
}

impl Radio {
    async fn adapter(&self) -> Result<&Adapter> {
        self.adapter
            .get_or_try_init(|| async {
                let adapters = Manager::new().await?.adapters().await?;
                adapters
                    .into_iter()
                    .next()
                    .ok_or(btleplug::Error::NotSupported("no Bluetooth adapter".into()))
            })
            .await
    }

    pub async fn start_scan(&self) -> Result<()> {
        let adapter = self.adapter().await?;
        let mut scanning = self.scanning.lock().await;
        if !*scanning {
            adapter.start_scan(filter()).await?;
            *scanning = true;
        }
        Ok(())
    }

    pub async fn stop_scan(&self) {
        let mut scanning = self.scanning.lock().await;
        if std::mem::take(&mut *scanning)
            && let Ok(adapter) = self.adapter().await
        {
            let _ = adapter.stop_scan().await;
        }
    }

    /// The devices heard so far that offer a service the game can use.
    pub async fn found(&self) -> Result<Vec<(Peripheral, String, Vec<u16>)>> {
        let mut found = Vec::new();
        for peripheral in self.adapter().await?.peripherals().await? {
            let Ok(Some(properties)) = peripheral.properties().await else {
                continue;
            };
            // The system also lists devices it remembers but cannot hear now.
            if properties.rssi.is_none() {
                continue;
            }
            let mut services: Vec<u16> = properties
                .services
                .into_iter()
                .filter_map(short_uuid)
                .filter(|service| decode::SERVICES.contains(service))
                .collect();
            let name = properties
                .local_name
                .unwrap_or_else(|| properties.address.to_string());
            // Trainers can have the same service, so that is not enough.
            let kind = properties
                .manufacturer_data
                .get(&ZWIFT)
                .and_then(|data| data.first().copied());
            if ride::is_ride(kind, &name) {
                services.push(ride::CONTROLLER);
            }
            if !services.is_empty() {
                found.push((peripheral, name, services));
            }
        }
        Ok(found)
    }

    pub async fn connect(
        &self,
        peripheral: Peripheral,
        controller: bool,
    ) -> Result<(Client, mpsc::Receiver<Notification>)> {
        let adapter = self.adapter().await?;
        let scanning = self.scanning.lock().await;
        if *scanning {
            let _ = adapter.stop_scan().await;
        }
        let result = Client::connect(peripheral, controller).await;
        if *scanning {
            let _ = adapter.start_scan(filter()).await;
        }
        result
    }
}

fn filter() -> ScanFilter {
    let mut services = decode::SERVICES.map(uuid_from_u16).to_vec();
    // Older ones announce the longer of these.
    services.push(uuid_from_u16(ride::CONTROLLER));
    services.push(Uuid::from_u128(ZWIFT_BASE | 1 << 96));
    ScanFilter { services }
}

fn find(peripheral: &Peripheral, characteristic: u16) -> Option<Characteristic> {
    let uuid = long_uuid(characteristic);
    peripheral
        .characteristics()
        .into_iter()
        .find(|candidate| candidate.uuid == uuid)
}

/// Makes a Zwift Ride tell about its buttons.
async fn greet(peripheral: &Peripheral) -> Result<()> {
    let firmware = match find(peripheral, FIRMWARE) {
        Some(firmware) => peripheral.read(&firmware).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let firmware = String::from_utf8_lossy(&firmware).into_owned();
    let newer = ride::is_locked_version(&firmware);
    let (Some(commands), Some(_)) = (
        find(peripheral, ride::COMMANDS),
        find(peripheral, ride::BUTTONS),
    ) else {
        // It hides them.
        let problem = if newer {
            "locked, ride with it in Zwift first"
        } else {
            "it does not show its buttons"
        };
        return Err(btleplug::Error::Other(problem.into()));
    };
    for command in [ride::GREETING, ride::START]
        .into_iter()
        .take(1 + usize::from(newer))
    {
        peripheral
            .write(&commands, command, WriteType::WithoutResponse)
            .await?;
    }
    Ok(())
}

pub struct Client {
    peripheral: Peripheral,
    forwarder: JoinHandle<()>,
}

impl Client {
    async fn connect(
        peripheral: Peripheral,
        controller: bool,
    ) -> Result<(Self, mpsc::Receiver<Notification>)> {
        if !peripheral.is_connected().await? {
            peripheral.connect().await?;
        }
        match Self::subscribe(&peripheral, controller).await {
            Ok((forwarder, notifications)) => Ok((
                Self {
                    peripheral,
                    forwarder,
                },
                notifications,
            )),
            Err(error) => {
                let _ = peripheral.disconnect().await;
                Err(error)
            }
        }
    }

    async fn subscribe(
        peripheral: &Peripheral,
        controller: bool,
    ) -> Result<(JoinHandle<()>, mpsc::Receiver<Notification>)> {
        peripheral.discover_services().await?;
        let mut stream = peripheral.notifications().await?;
        let mut subscribed = 0;
        for characteristic in peripheral.characteristics() {
            let wanted: &[u16] = if controller {
                &[ride::BUTTONS, ride::ANSWERS]
            } else {
                &decode::NOTIFYING
            };
            let wanted =
                short_uuid(characteristic.uuid).is_some_and(|short| wanted.contains(&short));
            if wanted
                && characteristic
                    .properties
                    .intersects(CharPropFlags::NOTIFY | CharPropFlags::INDICATE)
            {
                peripheral.subscribe(&characteristic).await?;
                subscribed += 1;
            }
        }
        if controller {
            greet(peripheral).await?;
        }
        if subscribed == 0 {
            return Err(btleplug::Error::NotSupported(
                "it has no sensor data the game can use".into(),
            ));
        }
        let (sender, notifications) = mpsc::channel(64);
        let device = peripheral.clone();
        let forwarder = tokio::spawn(async move {
            // Not every platform ends the stream when the device goes away.
            let mut check = interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    notification = stream.next() => {
                        let Some(notification) = notification else { break };
                        if let Some(short) = short_uuid(notification.uuid)
                            && sender.send((short, notification.value)).await.is_err()
                        {
                            break;
                        }
                    }
                    _ = check.tick() => {
                        if !device.is_connected().await.unwrap_or(false) {
                            break;
                        }
                    }
                }
            }
        });
        Ok((forwarder, notifications))
    }

    pub async fn write(&self, characteristic: u16, value: &[u8]) -> Result<()> {
        let target =
            find(&self.peripheral, characteristic).ok_or(btleplug::Error::NoSuchCharacteristic)?;
        self.peripheral
            .write(&target, value, WriteType::WithResponse)
            .await
    }

    pub async fn close(&self) {
        let _ = self.peripheral.disconnect().await;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_standard_uuids_have_a_short_form() {
        assert_eq!(short_uuid(uuid_from_u16(0x1826)), Some(0x1826));
        assert_eq!(
            short_uuid(Uuid::from_u128(0xa026ee07_0a7d_4ab3_97fa_f1500f9feb8b)),
            None
        );
        for short in [ride::BUTTONS, ride::COMMANDS, ride::ANSWERS] {
            let long = format!("{short:08x}-19ca-4651-86e5-fa29dcdd09d1");
            assert_eq!(long_uuid(short).to_string(), long);
            assert_eq!(short_uuid(long.parse().unwrap()), Some(short));
        }
    }
}
