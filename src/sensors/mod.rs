//! Finds and talks to trainers and sensors on a background thread.

mod ble;
pub mod decode;
pub mod dircon;
pub mod fake;
pub mod ride;
mod worker;

use std::{
    collections::BTreeMap,
    sync::{Mutex, mpsc as std_mpsc},
    thread::JoinHandle,
};

use bevy::prelude::*;
use tokio::sync::mpsc;

use crate::controls;
use decode::Reading;
use ride::{Pressed, RideButtons};

/// A characteristic's short UUID and its value.
type Notification = (u16, Vec<u8>);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Bluetooth,
    Network,
}

impl Via {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bluetooth => "Bluetooth",
            Self::Network => "WiFi",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    pub via: Via,
    /// Short UUIDs of the services it announces.
    pub services: Vec<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    /// Tried again shortly.
    Failed(String),
}

#[derive(Debug)]
enum Command {
    StartScan,
    StopScan,
    Connect(DeviceId),
    Disconnect(DeviceId),
    Load(Load),
    Shutdown,
}

#[derive(Debug)]
enum Event {
    Found(DeviceInfo),
    State(DeviceId, ConnectionState),
    Reading(DeviceId, Reading),
    /// From the Zwift Ride.
    Buttons(Pressed),
    Problem(String),
}

/// How hard the trainer should be to pedal.
#[derive(Clone, Debug, Default, PartialEq)]
struct Load {
    trainer: Option<DeviceId>,
    /// `None` leaves the trainer alone.
    watts: Option<i16>,
}

/// A device to use, which may not have been found yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub id: DeviceId,
    pub name: String,
}

/// What a device is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Trainer,
    Power,
    Cadence,
    HeartRate,
    /// A Zwift Ride's buttons.
    Buttons,
}

impl Slot {
    pub const ALL: [Self; 5] = [
        Self::Trainer,
        Self::Power,
        Self::Cadence,
        Self::HeartRate,
        Self::Buttons,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Trainer => "Trainer",
            Self::Power => "Power",
            Self::Cadence => "Cadence",
            Self::HeartRate => "Heart rate",
            Self::Buttons => "Zwift Ride",
        }
    }

    pub fn fits(self, device: &DeviceInfo) -> bool {
        let services: &[u16] = match self {
            Self::Trainer => &[decode::FITNESS_MACHINE],
            Self::Power => &[decode::CYCLING_POWER, decode::FITNESS_MACHINE],
            // Many power meters and trainers also measure cadence.
            Self::Cadence => &[
                decode::CYCLING_CADENCE,
                decode::CYCLING_POWER,
                decode::FITNESS_MACHINE,
            ],
            Self::HeartRate => &[decode::HEART_RATE],
            Self::Buttons => &[ride::CONTROLLER],
        };
        services
            .iter()
            .any(|service| device.services.contains(service))
    }
}

#[derive(Clone, Debug)]
pub struct Device {
    pub info: DeviceInfo,
    pub state: ConnectionState,
    pub reading: Reading,
}

#[derive(Resource)]
pub struct Sensors {
    commands: mpsc::UnboundedSender<Command>,
    events: Mutex<std_mpsc::Receiver<Event>>,
    thread: Option<JoinHandle<()>>,
    pub devices: BTreeMap<DeviceId, Device>,
    slots: [Option<Chosen>; Slot::ALL.len()],
    /// Whether the player is looking for devices.
    browsing: bool,
    scanning: bool,
    /// What has been pressed since the last frame, in order.
    presses: Vec<Pressed>,
    load: Load,
    /// The latest thing that went wrong.
    pub problem: Option<String>,
    /// Goes up when anything but the readings changes.
    pub revision: u32,
}

impl Default for Sensors {
    fn default() -> Self {
        let (mut sensors, command_rx, event_tx) = Self::without_thread();
        let thread = std::thread::Builder::new()
            .name("sensors".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build();
                match runtime {
                    Ok(runtime) => {
                        runtime.block_on(worker::run(command_rx, event_tx));
                        runtime.shutdown_timeout(std::time::Duration::from_millis(500));
                    }
                    Err(error) => {
                        let _ = event_tx.send(Event::Problem(format!("Sensors: {error}")));
                    }
                }
            })
            .expect("the system can start a thread");
        sensors.thread = Some(thread);
        sensors
    }
}

impl Sensors {
    /// Also gives the ends that the background thread should have.
    fn without_thread() -> (
        Self,
        mpsc::UnboundedReceiver<Command>,
        std_mpsc::Sender<Event>,
    ) {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = std_mpsc::channel();
        let sensors = Self {
            commands,
            events: Mutex::new(events),
            thread: None,
            devices: BTreeMap::new(),
            slots: Default::default(),
            browsing: false,
            scanning: false,
            presses: Vec::new(),
            load: Load::default(),
            problem: None,
            revision: 0,
        };
        (sensors, command_rx, event_tx)
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Looks for all kinds of devices. Without it, only those that are chosen
    /// but not found yet are looked for.
    pub fn scan(&mut self, on: bool) {
        self.browsing = on;
        self.update_scan();
    }

    fn update_scan(&mut self) {
        let missing = |chosen: &Chosen| !self.devices.contains_key(&chosen.id);
        let wanted = self.browsing || self.slots.iter().flatten().any(missing);
        if wanted != self.scanning {
            self.scanning = wanted;
            if wanted {
                self.problem = None;
            }
            self.send(if wanted {
                Command::StartScan
            } else {
                Command::StopScan
            });
        }
    }

    /// Uses these devices, in the order of `Slot::ALL`, as soon as they are found.
    pub fn expect(&mut self, chosen: [Option<Chosen>; Slot::ALL.len()]) {
        self.slots = chosen;
        self.revision += 1;
        self.update_scan();
    }

    pub fn chosen(&self) -> &[Option<Chosen>; Slot::ALL.len()] {
        &self.slots
    }

    /// The devices in use and whether they are connected. One that is used for
    /// several things is only given once.
    pub fn in_use(&self) -> Vec<(&Chosen, bool)> {
        let mut devices: Vec<(&Chosen, bool)> = Vec::new();
        for chosen in self.slots.iter().flatten() {
            if devices.iter().all(|(other, _)| other.id != chosen.id) {
                let connected = self
                    .devices
                    .get(&chosen.id)
                    .is_some_and(|device| device.state == ConnectionState::Connected);
                devices.push((chosen, connected));
            }
        }
        devices
    }

    fn uses(&self, id: &DeviceId) -> bool {
        self.slots.iter().flatten().any(|chosen| chosen.id == *id)
    }

    /// Handles what the background thread has reported.
    pub fn poll(&mut self) {
        let events: Vec<Event> = self
            .events
            .get_mut()
            .expect("nothing panics with the lock")
            .try_iter()
            .collect();
        for event in events {
            match event {
                Event::Reading(id, reading) => {
                    if let Some(device) = self.devices.get_mut(&id) {
                        device.reading = reading;
                    }
                    continue;
                }
                Event::Buttons(pressed) => {
                    self.presses.push(pressed);
                    continue;
                }
                Event::Found(info) => {
                    info!("found {} over {}", info.name, info.via.label());
                    let id = info.id.clone();
                    self.devices.insert(
                        id.clone(),
                        Device {
                            info,
                            state: ConnectionState::default(),
                            reading: Reading::default(),
                        },
                    );
                    self.update_scan();
                    if self.uses(&id) {
                        self.send(Command::Connect(id));
                    }
                }
                Event::State(id, state) => {
                    if let Some(device) = self.devices.get_mut(&id) {
                        info!("{}: {state:?}", device.info.name);
                        if state != ConnectionState::Connected {
                            device.reading = Reading::default();
                            if device.info.services.contains(&ride::CONTROLLER) {
                                // Nothing may stay pressed.
                                self.presses.push(Pressed::default());
                            }
                        }
                        device.state = state;
                    }
                }
                Event::Problem(problem) => {
                    warn!("{problem}");
                    self.problem = Some(problem);
                }
            }
            self.revision += 1;
        }
    }

    pub fn slot(&self, slot: Slot) -> Option<&Device> {
        self.devices.get(&self.slots[slot as usize].as_ref()?.id)
    }

    /// Uses a device for a slot and connects to it, or empties the slot.
    pub fn assign(&mut self, slot: Slot, id: Option<DeviceId>) {
        let chosen = id.clone().map(|id| Chosen {
            name: self
                .devices
                .get(&id)
                .map_or_else(String::new, |device| device.info.name.clone()),
            id,
        });
        let previous = std::mem::replace(&mut self.slots[slot as usize], chosen);
        if let Some(previous) = previous
            && !self.uses(&previous.id)
        {
            self.send(Command::Disconnect(previous.id));
        }
        if let Some(id) = id {
            self.send(Command::Connect(id));
        }
        self.update_scan();
        self.problem = None;
        self.revision += 1;
        let watts = self.load.watts;
        self.set_load(watts);
    }

    /// Reads a value from the first of the slots whose device reports it.
    fn first(&self, slots: &[Slot], value: impl Fn(&Reading) -> Option<f32>) -> Option<f32> {
        slots
            .iter()
            .filter_map(|slot| self.slot(*slot))
            .find_map(|device| value(&device.reading))
    }

    pub fn power(&self) -> Option<f32> {
        self.first(&[Slot::Power, Slot::Trainer], |reading| reading.power)
    }

    pub fn cadence(&self) -> Option<f32> {
        self.first(&[Slot::Cadence, Slot::Trainer, Slot::Power], |reading| {
            reading.cadence
        })
    }

    pub fn heart_rate(&self) -> Option<f32> {
        self.first(&[Slot::HeartRate, Slot::Trainer], |reading| {
            reading.heart_rate
        })
    }

    /// Whether the rider's effort should come from a device. Stays true while
    /// the connection is lost, so that the keyboard does not take over.
    pub fn has_rider(&self) -> bool {
        [Slot::Trainer, Slot::Power, Slot::Cadence]
            .iter()
            .any(|slot| self.slot(*slot).is_some())
    }

    /// Sets the trainer's target power, or lets go of it.
    pub fn set_load(&mut self, watts: Option<i16>) {
        let load = Load {
            trainer: self.slots[Slot::Trainer as usize]
                .as_ref()
                .map(|chosen| chosen.id.clone()),
            watts,
        };
        if load != self.load {
            self.load = load.clone();
            self.send(Command::Load(load));
        }
    }

    /// Releases the trainer and disconnects from everything.
    pub fn shut_down(&mut self) {
        self.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Sensors {
    fn drop(&mut self) {
        self.shut_down();
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Sensors>()
        .init_resource::<RideButtons>()
        .add_systems(PreUpdate, poll.before(controls::read))
        .add_systems(Last, shut_down);
}

fn poll(mut sensors: ResMut<Sensors>, mut buttons: ResMut<RideButtons>) {
    sensors.poll();
    for pressed in sensors.presses.drain(..) {
        buttons.update(pressed);
    }
}

fn shut_down(mut exits: MessageReader<AppExit>, mut sensors: ResMut<Sensors>) {
    if exits.read().next().is_some() {
        sensors.shut_down();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(id: &str, services: &[u16]) -> Event {
        Event::Found(DeviceInfo {
            id: DeviceId(id.into()),
            name: format!("Name of {id}"),
            via: Via::Bluetooth,
            services: services.to_vec(),
        })
    }

    fn sent(commands: &mut mpsc::UnboundedReceiver<Command>) -> Vec<String> {
        std::iter::from_fn(|| commands.try_recv().ok())
            .map(|command| format!("{command:?}"))
            .collect()
    }

    #[test]
    fn connects_to_what_was_used_last_time() {
        let chosen = |id: &str| {
            Some(Chosen {
                id: DeviceId(id.into()),
                name: format!("Name of {id}"),
            })
        };
        let (mut sensors, mut commands, events) = Sensors::without_thread();
        sensors.expect([None, None, None, None, None]);
        assert!(sent(&mut commands).is_empty());
        assert!(sensors.in_use().is_empty());

        // The trainer also measures the cadence.
        sensors.expect([chosen("a"), None, chosen("a"), chosen("b"), None]);
        assert_eq!(sent(&mut commands), ["StartScan"]);
        let connected = |sensors: &Sensors| {
            let devices = sensors.in_use();
            (devices.iter().filter(|(_, on)| *on).count(), devices.len())
        };
        assert_eq!(connected(&sensors), (0, 2));
        // The keyboard works until the trainer turns up.
        assert!(!sensors.has_rider());

        // Somebody else's is left alone.
        events.send(found("c", &[decode::FITNESS_MACHINE])).unwrap();
        events.send(found("a", &[decode::FITNESS_MACHINE])).unwrap();
        sensors.poll();
        assert_eq!(sent(&mut commands), [r#"Connect(DeviceId("a"))"#]);
        assert!(sensors.has_rider());
        events
            .send(Event::State(
                DeviceId("a".into()),
                ConnectionState::Connected,
            ))
            .unwrap();
        events.send(found("b", &[decode::HEART_RATE])).unwrap();
        sensors.poll();
        assert_eq!(
            sent(&mut commands),
            ["StopScan", r#"Connect(DeviceId("b"))"#]
        );
        assert_eq!(connected(&sensors), (1, 2));
    }

    #[test]
    fn stops_looking_for_what_is_forgotten() {
        let (mut sensors, mut commands, _events) = Sensors::without_thread();
        let mut chosen = [const { None }; Slot::ALL.len()];
        chosen[Slot::HeartRate as usize] = Some(Chosen {
            id: DeviceId("b".into()),
            name: "Strap".into(),
        });
        sensors.expect(chosen);
        // Leaving the devices screen does not stop the search.
        sensors.scan(true);
        sensors.scan(false);
        assert_eq!(sent(&mut commands), ["StartScan"]);
        sensors.assign(Slot::HeartRate, None);
        assert!(sent(&mut commands).contains(&"StopScan".to_owned()));
        assert!(sensors.in_use().is_empty());
    }
}
