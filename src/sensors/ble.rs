//! Bluetooth LE scanning and connections.

use std::time::Duration;

use btleplug::{
    Result,
    api::{
        Central, CharPropFlags, Manager as _, Peripheral as _, ScanFilter, WriteType,
        bleuuid::uuid_from_u16,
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

use super::{Notification, decode};

/// The short form of a UUID, if it is a standard one.
pub fn short_uuid(uuid: Uuid) -> Option<u16> {
    let short = (uuid.as_u128() >> 96) as u16;
    (uuid_from_u16(short) == uuid).then_some(short)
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
            let services: Vec<u16> = properties
                .services
                .into_iter()
                .filter_map(short_uuid)
                .filter(|service| decode::SERVICES.contains(service))
                .collect();
            if !services.is_empty() {
                let name = properties
                    .local_name
                    .unwrap_or_else(|| properties.address.to_string());
                found.push((peripheral, name, services));
            }
        }
        Ok(found)
    }

    pub async fn connect(
        &self,
        peripheral: Peripheral,
    ) -> Result<(Client, mpsc::Receiver<Notification>)> {
        let adapter = self.adapter().await?;
        let scanning = self.scanning.lock().await;
        if *scanning {
            let _ = adapter.stop_scan().await;
        }
        let result = Client::connect(peripheral).await;
        if *scanning {
            let _ = adapter.start_scan(filter()).await;
        }
        result
    }
}

fn filter() -> ScanFilter {
    ScanFilter {
        services: decode::SERVICES.map(uuid_from_u16).to_vec(),
    }
}

pub struct Client {
    peripheral: Peripheral,
    forwarder: JoinHandle<()>,
}

impl Client {
    async fn connect(peripheral: Peripheral) -> Result<(Self, mpsc::Receiver<Notification>)> {
        if !peripheral.is_connected().await? {
            peripheral.connect().await?;
        }
        match Self::subscribe(&peripheral).await {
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
    ) -> Result<(JoinHandle<()>, mpsc::Receiver<Notification>)> {
        peripheral.discover_services().await?;
        let mut stream = peripheral.notifications().await?;
        let mut subscribed = 0;
        for characteristic in peripheral.characteristics() {
            let wanted = short_uuid(characteristic.uuid)
                .is_some_and(|short| decode::NOTIFYING.contains(&short));
            if wanted
                && characteristic
                    .properties
                    .intersects(CharPropFlags::NOTIFY | CharPropFlags::INDICATE)
            {
                peripheral.subscribe(&characteristic).await?;
                subscribed += 1;
            }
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
        let uuid = uuid_from_u16(characteristic);
        let target = self
            .peripheral
            .characteristics()
            .into_iter()
            .find(|candidate| candidate.uuid == uuid)
            .ok_or(btleplug::Error::NoSuchCharacteristic)?;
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
    }
}
