//! The background thread's side: finds devices and keeps them connected.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, mpsc as std_mpsc},
    time::{Duration, Instant},
};

use btleplug::{api::Peripheral as _, platform::Peripheral};
use ftms::{ControlOptions, ControlRequest, decode_control_response, encode_control_request};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{interval, sleep, timeout},
};

use super::{
    Command, ConnectionState, DeviceId, DeviceInfo, Event, Load, Notification, Via, ble,
    decode::{self, Decoder},
    dircon, ride,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const WRITE_TIMEOUT: Duration = Duration::from_secs(6);
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// Control point commands.
const REQUEST_CONTROL: u8 = 0;
const RESET: u8 = 1;
const SET_TARGET_POWER: u8 = 5;
const START: u8 = 7;
const SUCCESS: u8 = 1;
const CONTROL_NOT_PERMITTED: u8 = 5;

type Error = Box<dyn std::error::Error + Send + Sync>;
type Events = std_mpsc::Sender<Event>;

#[derive(Clone)]
enum Target {
    Bluetooth {
        peripheral: Peripheral,
        controller: bool,
    },
    Network(SocketAddr),
}

#[derive(Default)]
struct Shared {
    radio: ble::Radio,
    targets: Mutex<HashMap<DeviceId, Target>>,
}

impl Shared {
    fn found(&self, info: DeviceInfo, target: Target, events: &Events) {
        let new = self
            .targets
            .lock()
            .unwrap()
            .insert(info.id.clone(), target)
            .is_none();
        if new {
            let _ = events.send(Event::Found(info));
        }
    }
}

struct Session {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

pub async fn run(mut commands: mpsc::UnboundedReceiver<Command>, events: Events) {
    let shared = Arc::new(Shared::default());
    let (load_tx, load) = watch::channel(Load::default());
    let mut sessions: HashMap<DeviceId, Session> = HashMap::new();
    let mut scans: Vec<JoinHandle<()>> = Vec::new();

    while let Some(command) = commands.recv().await {
        match command {
            Command::StartScan if scans.is_empty() => {
                scans.push(tokio::spawn(scan_bluetooth(shared.clone(), events.clone())));
                scans.push(tokio::spawn(scan_network(shared.clone(), events.clone())));
            }
            Command::StartScan => {}
            Command::StopScan => {
                scans.drain(..).for_each(|scan| scan.abort());
                // This waits while something is being connected to.
                let shared = shared.clone();
                tokio::spawn(async move { shared.radio.stop_scan().await });
            }
            Command::Connect(id) => {
                if sessions.contains_key(&id) {
                    continue;
                }
                let target = shared.targets.lock().unwrap().get(&id).cloned();
                if let Some(target) = target {
                    let (stop, stopped) = watch::channel(false);
                    let task = tokio::spawn(keep_connected(
                        shared.clone(),
                        id.clone(),
                        target,
                        events.clone(),
                        load.clone(),
                        stopped,
                    ));
                    sessions.insert(id, Session { stop, task });
                }
            }
            Command::Disconnect(id) => {
                if let Some(session) = sessions.remove(&id) {
                    end(session).await;
                }
            }
            Command::Load(new) => {
                load_tx.send_replace(new);
            }
            Command::Shutdown => break,
        }
    }
    scans.drain(..).for_each(|scan| scan.abort());
    futures::future::join_all(sessions.into_values().map(end)).await;
}

/// Lets a session release the trainer, but does not wait forever for it.
async fn end(mut session: Session) {
    session.stop.send_replace(true);
    if timeout(Duration::from_secs(3), &mut session.task)
        .await
        .is_err()
    {
        session.task.abort();
    }
}

async fn scan_bluetooth(shared: Arc<Shared>, events: Events) {
    let mut problem = String::new();
    loop {
        let result = async {
            shared.radio.start_scan().await?;
            shared.radio.found().await
        }
        .await;
        match result {
            Ok(found) => {
                problem.clear();
                for (peripheral, name, services) in found {
                    let info = DeviceInfo {
                        id: DeviceId(format!("ble:{}", peripheral.id())),
                        name,
                        via: Via::Bluetooth,
                        services,
                    };
                    let target = Target::Bluetooth {
                        peripheral,
                        controller: info.services.contains(&ride::CONTROLLER),
                    };
                    shared.found(info, target, &events);
                }
            }
            Err(error) => {
                let text = format!("Bluetooth: {error}");
                if text != problem {
                    let _ = events.send(Event::Problem(text.clone()));
                    problem = text;
                }
            }
        }
        sleep(Duration::from_secs(1)).await;
    }
}

async fn scan_network(shared: Arc<Shared>, events: Events) {
    // Kept until the scan is aborted.
    struct Daemon(ServiceDaemon);
    impl Drop for Daemon {
        fn drop(&mut self) {
            let _ = self.0.shutdown();
        }
    }
    let browse = ServiceDaemon::new().map(Daemon).and_then(|daemon| {
        let results = daemon.0.browse(dircon::SERVICE_TYPE)?;
        Ok((daemon, results))
    });
    let (_daemon, results) = match browse {
        Ok(browse) => browse,
        Err(error) => {
            let _ = events.send(Event::Problem(format!("Network search: {error}")));
            return;
        }
    };
    while let Ok(event) = results.recv_async().await {
        let ServiceEvent::ServiceResolved(service) = event else {
            continue;
        };
        let addresses = service.get_addresses_v4();
        let Some(address) = addresses.iter().min() else {
            continue;
        };
        let address = SocketAddr::new(IpAddr::V4(*address), service.get_port());
        let name = service
            .get_fullname()
            .strip_suffix(dircon::SERVICE_TYPE)
            .unwrap_or(service.get_fullname())
            .trim_end_matches('.')
            .replace('\\', "");
        let services = service
            .get_property_val_str("ble-service-uuids")
            .map(parse_services)
            .filter(|services| !services.is_empty())
            .unwrap_or_else(|| vec![decode::FITNESS_MACHINE]);
        let info = DeviceInfo {
            id: DeviceId(format!("net:{}", service.get_fullname())),
            name,
            via: Via::Network,
            services,
        };
        shared.found(info, Target::Network(address), &events);
    }
}

/// Parses a list such as `0x1826,0x1818`, which may also hold full UUIDs.
fn parse_services(list: &str) -> Vec<u16> {
    list.split(',')
        .filter_map(|item| {
            let item = item.trim();
            let hex = item.strip_prefix("0x").unwrap_or(item);
            let short = hex.split('-').next()?;
            u16::try_from(u32::from_str_radix(short, 16).ok()?).ok()
        })
        .filter(|service| decode::SERVICES.contains(service))
        .collect()
}

enum Link {
    Bluetooth(ble::Client),
    Network(dircon::Client),
}

impl Link {
    async fn open(
        shared: &Shared,
        target: &Target,
    ) -> Result<(Self, mpsc::Receiver<Notification>), Error> {
        Ok(match target {
            Target::Bluetooth {
                peripheral,
                controller,
            } => {
                let (client, notifications) = shared
                    .radio
                    .connect(peripheral.clone(), *controller)
                    .await?;
                (Self::Bluetooth(client), notifications)
            }
            Target::Network(address) => {
                let (client, notifications) = dircon::Client::connect(*address).await?;
                (Self::Network(client), notifications)
            }
        })
    }

    async fn write(&mut self, characteristic: u16, value: &[u8]) -> Result<(), Error> {
        timeout(WRITE_TIMEOUT, async {
            match self {
                Self::Bluetooth(client) => client.write(characteristic, value).await?,
                Self::Network(client) => client.write(characteristic, value).await?,
            }
            Ok(())
        })
        .await?
    }

    async fn control(&mut self, opcode: u8, operand: Option<i32>) -> Result<(), Error> {
        let mut operands = [0; 5];
        operands[0] = operand.unwrap_or(0);
        let request = ControlRequest {
            opcode,
            operands,
            operand_count: usize::from(operand.is_some()),
        };
        let mut buffer = [0; 11];
        let length = encode_control_request(request, ControlOptions::default(), &mut buffer)
            .map_err(|error| format!("{error:?}"))?;
        self.write(decode::CONTROL_POINT, &buffer[..length]).await
    }

    async fn close(self) {
        if let Self::Bluetooth(client) = self {
            client.close().await;
        }
    }
}

async fn keep_connected(
    shared: Arc<Shared>,
    id: DeviceId,
    target: Target,
    events: Events,
    mut load: watch::Receiver<Load>,
    mut stopped: watch::Receiver<bool>,
) {
    let state = |state| {
        let _ = events.send(Event::State(id.clone(), state));
    };
    loop {
        state(ConnectionState::Connecting);
        let opened = tokio::select! {
            opened = timeout(CONNECT_TIMEOUT, Link::open(&shared, &target)) => opened,
            _ = stopped.changed() => break,
        };
        let problem = match opened {
            Ok(Ok((link, notifications))) => {
                state(ConnectionState::Connected);
                match session(link, notifications, &id, &events, &mut load, &mut stopped).await {
                    Ok(()) => break,
                    Err(error) => error.to_string(),
                }
            }
            Ok(Err(error)) => error.to_string(),
            Err(_) => "no answer".to_owned(),
        };
        state(ConnectionState::Failed(problem));
        tokio::select! {
            () = sleep(RETRY_DELAY) => {}
            _ = stopped.changed() => break,
        }
    }
    state(ConnectionState::Disconnected);
}

/// Runs one connection. Returns `Ok` when asked to stop.
async fn session(
    mut link: Link,
    mut notifications: mpsc::Receiver<Notification>,
    id: &DeviceId,
    events: &Events,
    load: &mut watch::Receiver<Load>,
    stopped: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    let mut decoder = Decoder::default();
    let mut tick = interval(Duration::from_secs(1));
    let mut in_control = false;
    let mut sent = None;

    let result = loop {
        tokio::select! {
            _ = stopped.changed() => break Ok(()),
            notification = notifications.recv() => {
                let Some((characteristic, data)) = notification else {
                    break Err("the connection was lost".into());
                };
                if characteristic == decode::CONTROL_POINT {
                    if let Ok(reply) = decode_control_response(&data)
                        && reply.result_code != SUCCESS
                    {
                        if reply.result_code == CONTROL_NOT_PERMITTED {
                            // Another app took over, or the trainer forgot us. Ask again.
                            in_control = false;
                            sent = None;
                        } else if reply.request_opcode == SET_TARGET_POWER {
                            let _ = events.send(Event::Problem(
                                "The trainer refused to change its resistance".into(),
                            ));
                        }
                    }
                } else if [ride::BUTTONS, ride::ANSWERS].contains(&characteristic) {
                    if let Some(pressed) = ride::decode(&data) {
                        let _ = events.send(Event::Buttons(pressed));
                    }
                } else {
                    decoder.feed(characteristic, &data, Instant::now());
                    let reading = decoder.reading(Instant::now());
                    let _ = events.send(Event::Reading(id.clone(), reading));
                }
            }
            // Once a second is as often as trainers can follow.
            _ = tick.tick() => {
                let reading = decoder.reading(Instant::now());
                let _ = events.send(Event::Reading(id.clone(), reading));
                let wanted = load.borrow().clone();
                let watts = wanted.watts.filter(|_| wanted.trainer.as_ref() == Some(id));
                let result = async {
                    match watts {
                        Some(watts) => {
                            if !in_control {
                                link.control(REQUEST_CONTROL, None).await?;
                                link.control(START, None).await?;
                                in_control = true;
                            }
                            if sent != Some(watts) {
                                link.control(SET_TARGET_POWER, Some(i32::from(watts))).await?;
                                sent = Some(watts);
                            }
                        }
                        None if in_control => {
                            in_control = false;
                            sent = None;
                            link.control(RESET, None).await?;
                        }
                        None => {}
                    }
                    Ok(())
                }
                .await;
                if let Err(error) = result {
                    break Err(error);
                }
            }
        }
    };
    if result.is_ok() && in_control {
        // Do not leave the trainer holding a high load.
        let _ = link.control(RESET, None).await;
    }
    link.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::{super::fake, *};

    #[test]
    fn service_lists() {
        assert_eq!(parse_services("0x1826,0x1818"), [0x1826, 0x1818]);
        assert_eq!(
            parse_services("00001826-0000-1000-8000-00805F9B34FB, 0x180D"),
            [0x1826, 0x180D]
        );
        assert_eq!(
            parse_services("A026EE0B-0A7D-4AB3-97FA-F1500F9FEB8B,junk,"),
            [] as [u16; 0]
        );
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..80 {
            if done() {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out waiting for {what}");
    }

    /// Runs the whole path to a pretend trainer: connecting, reading, setting
    /// the load, surviving a lost connection and letting go.
    #[tokio::test]
    async fn rides_on_a_network_trainer() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(fake::State {
            cadence: 80.0,
            heart_rate: 130,
            ..Default::default()
        }));
        let mut server = tokio::spawn(fake::serve(listener, state.clone()));

        let id = DeviceId("net:test".into());
        let (events, received) = std_mpsc::channel();
        let (load_tx, load) = watch::channel(Load {
            trainer: Some(id.clone()),
            watts: Some(150),
        });
        let (stop, stopped) = watch::channel(false);
        let client = tokio::spawn(keep_connected(
            Arc::new(Shared::default()),
            id.clone(),
            Target::Network(address),
            events,
            load,
            stopped,
        ));

        let mut reading = super::super::Reading::default();
        let mut latest = || {
            for event in received.try_iter() {
                if let Event::Reading(_, new) = event {
                    reading = new;
                }
            }
            reading
        };
        until("the load", || state.lock().unwrap().target == Some(150)).await;
        until("the readings", || latest().power == Some(150.0)).await;
        assert_eq!(latest().cadence, Some(80.0));
        assert_eq!(latest().heart_rate, Some(130.0));

        // Another app takes control; the game asks for it back.
        state.lock().unwrap().controlled = false;
        load_tx.send_replace(Load {
            trainer: Some(id.clone()),
            watts: Some(200),
        });
        until("control again", || {
            state.lock().unwrap().target == Some(200)
        })
        .await;

        // The trainer restarts.
        server.abort();
        let _ = (&mut server).await;
        *state.lock().unwrap() = fake::State::default();
        let listener = tokio::net::TcpListener::bind(address).await.unwrap();
        tokio::spawn(fake::serve(listener, state.clone()));
        for _ in 0..2 {
            // Reconnecting waits a few seconds, longer than `until` does.
            sleep(Duration::from_secs(2)).await;
        }
        until("a new connection", || {
            state.lock().unwrap().target == Some(200)
        })
        .await;

        // Only the device used as trainer gets a load.
        load_tx.send_replace(Load {
            trainer: None,
            watts: Some(200),
        });
        until("the release", || !state.lock().unwrap().controlled).await;

        stop.send_replace(true);
        timeout(Duration::from_secs(2), client)
            .await
            .unwrap()
            .unwrap();
    }
}
