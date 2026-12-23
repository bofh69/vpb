//! A pretend network trainer, for the tests and for trying the game without
//! hardware. See `examples/fake_trainer.rs`.

use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::interval,
};

use super::{
    decode::{
        CONTROL_POINT, FITNESS_MACHINE, HEART_RATE, HEART_RATE_MEASUREMENT, INDOOR_BIKE_DATA,
    },
    dircon::{
        DISCOVER_CHARACTERISTICS, DISCOVER_SERVICES, ENABLE_NOTIFICATIONS, Message, NOTIFICATION,
        WRITE, short_uuid, wire_uuid,
    },
};

#[derive(Debug, Default)]
pub struct State {
    pub cadence: f32,
    pub heart_rate: u8,
    /// Whether a client has asked for control.
    pub controlled: bool,
    /// The target power it was last given.
    pub target: Option<i16>,
}

/// Serves clients one at a time, as real trainers do.
pub async fn serve(listener: TcpListener, state: Arc<Mutex<State>>) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let _ = client(stream, &state).await;
        let mut state = state.lock().unwrap();
        state.controlled = false;
        state.target = None;
    }
}

fn notification(characteristic: u16, value: &[u8]) -> Message {
    Message {
        kind: NOTIFICATION,
        sequence: 0,
        response: 0,
        data: [&wire_uuid(characteristic)[..], value].concat(),
    }
}

async fn client(stream: TcpStream, state: &Mutex<State>) -> io::Result<()> {
    let (mut read, mut write) = stream.into_split();
    let (request_tx, mut requests) = mpsc::channel(8);
    tokio::spawn(async move {
        while let Ok(message) = Message::read(&mut read).await {
            if request_tx.send(message).await.is_err() {
                break;
            }
        }
    });
    let mut enabled = Vec::new();
    let mut tick = interval(Duration::from_millis(250));
    loop {
        let mut replies = Vec::new();
        tokio::select! {
            _ = tick.tick() => {
                let state = state.lock().unwrap();
                let cadence = (state.cadence * 2.0) as u16;
                let power = if state.cadence > 0.0 { state.target.unwrap_or(90) } else { 0 };
                // Speed, cadence and power are present.
                let mut bike = vec![0x44, 0, 0, 0];
                bike.extend(cadence.to_le_bytes());
                bike.extend(power.to_le_bytes());
                if enabled.contains(&INDOOR_BIKE_DATA) {
                    replies.push(notification(INDOOR_BIKE_DATA, &bike));
                }
                if enabled.contains(&HEART_RATE_MEASUREMENT) {
                    let value = [0, state.heart_rate];
                    replies.push(notification(HEART_RATE_MEASUREMENT, &value));
                }
            }
            request = requests.recv() => {
                let Some(request) = request else { return Ok(()) };
                answer(request, state, &mut enabled, &mut replies);
            }
        }
        for reply in replies {
            write.write_all(&reply.encode()).await?;
        }
    }
}

fn answer(
    mut request: Message,
    state: &Mutex<State>,
    enabled: &mut Vec<u16>,
    replies: &mut Vec<Message>,
) {
    let uuid = short_uuid(&request.data);
    let mut indication = None;
    match (request.kind, uuid) {
        (DISCOVER_SERVICES, _) => {
            request.data = [FITNESS_MACHINE, HEART_RATE].map(wire_uuid).concat();
        }
        (DISCOVER_CHARACTERISTICS, Some(service)) => {
            const WRITABLE: u8 = 2;
            const NOTIFIES: u8 = 4;
            let characteristics: &[(u16, u8)] = match service {
                FITNESS_MACHINE => &[(INDOOR_BIKE_DATA, NOTIFIES), (CONTROL_POINT, WRITABLE)],
                _ => &[(HEART_RATE_MEASUREMENT, NOTIFIES)],
            };
            for (characteristic, properties) in characteristics {
                request.data.extend(wire_uuid(*characteristic));
                request.data.push(*properties);
            }
        }
        (ENABLE_NOTIFICATIONS, Some(characteristic)) => {
            enabled.push(characteristic);
            request.data.truncate(16);
        }
        (WRITE, Some(CONTROL_POINT)) => {
            indication = control(&request.data[16..], &mut state.lock().unwrap());
            request.data.truncate(16);
        }
        // Characteristic not found.
        _ => request.response = 4,
    }
    replies.push(request);
    replies.extend(indication);
}

fn control(command: &[u8], state: &mut State) -> Option<Message> {
    let (opcode, operand) = command.split_first()?;
    let result = match (opcode, operand) {
        (0, _) => {
            state.controlled = true;
            1
        }
        // Control not permitted.
        _ if !state.controlled => 5,
        (1, _) => {
            state.controlled = false;
            state.target = None;
            1
        }
        (5, [low, high]) => {
            state.target = Some(i16::from_le_bytes([*low, *high]));
            1
        }
        (7, _) => 1,
        // Not supported.
        _ => 2,
    };
    Some(notification(CONTROL_POINT, &[0x80, *opcode, result]))
}
