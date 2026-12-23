//! Client for the network protocol of Wahoo trainers ("Direct Connect"), which
//! is essentially Bluetooth GATT over TCP.
//!
//! Unofficial specification: <https://github.com/elfrances/wahoo-fitness-tnp>

use std::{io, net::SocketAddr, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, tcp::OwnedWriteHalf},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};

use super::{Notification, decode};

pub const SERVICE_TYPE: &str = "_wahoo-fitness-tnp._tcp.local.";

pub const DISCOVER_SERVICES: u8 = 1;
pub const DISCOVER_CHARACTERISTICS: u8 = 2;
pub const WRITE: u8 = 4;
pub const ENABLE_NOTIFICATIONS: u8 = 5;
pub const NOTIFICATION: u8 = 6;

const VERSION: u8 = 1;
const HEADER: usize = 6;
const CAN_NOTIFY: u8 = 4;
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: u8,
    pub sequence: u8,
    pub response: u8,
    pub data: Vec<u8>,
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        let length = u16::try_from(self.data.len()).expect("messages are small");
        let mut bytes = Vec::with_capacity(HEADER + self.data.len());
        bytes.extend([VERSION, self.kind, self.sequence, self.response]);
        bytes.extend(length.to_be_bytes());
        bytes.extend(&self.data);
        bytes
    }

    pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Self> {
        let mut header = [0; HEADER];
        stream.read_exact(&mut header).await?;
        let [version, kind, sequence, response, high, low] = header;
        if version != VERSION {
            return Err(io::Error::other(format!(
                "unsupported protocol version {version}"
            )));
        }
        let mut data = vec![0; usize::from(u16::from_be_bytes([high, low]))];
        stream.read_exact(&mut data).await?;
        Ok(Self {
            kind,
            sequence,
            response,
            data,
        })
    }
}

/// The 16 bytes of a standard UUID. Unlike over Bluetooth, they are sent in the
/// order they are written.
pub fn wire_uuid(short: u16) -> [u8; 16] {
    let [high, low] = short.to_be_bytes();
    let mut bytes = [
        0, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB,
    ];
    bytes[2] = high;
    bytes[3] = low;
    bytes
}

/// The short form of a UUID at the start of `bytes`, if it is a standard one.
pub fn short_uuid(bytes: &[u8]) -> Option<u16> {
    let uuid = bytes.get(..16)?;
    let short = u16::from_be_bytes([uuid[2], uuid[3]]);
    (uuid == wire_uuid(short)).then_some(short)
}

pub struct Client {
    writer: OwnedWriteHalf,
    replies: mpsc::Receiver<Message>,
    reader: JoinHandle<()>,
    sequence: u8,
}

impl Client {
    /// Connects and subscribes to everything the game can use.
    pub async fn connect(address: SocketAddr) -> io::Result<(Self, mpsc::Receiver<Notification>)> {
        let stream = TcpStream::connect(address).await?;
        // Small messages must not wait to be merged with later ones.
        stream.set_nodelay(true)?;
        let (mut read, writer) = stream.into_split();
        let (reply_tx, replies) = mpsc::channel(8);
        let (notify_tx, notifications) = mpsc::channel(64);
        // Ends when the connection does, which closes both channels.
        let reader = tokio::spawn(async move {
            while let Ok(message) = Message::read(&mut read).await {
                if message.kind == NOTIFICATION {
                    if let Some(characteristic) = short_uuid(&message.data)
                        && notify_tx
                            .send((characteristic, message.data[16..].to_vec()))
                            .await
                            .is_err()
                    {
                        break;
                    }
                } else if reply_tx.send(message).await.is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            writer,
            replies,
            reader,
            sequence: 0,
        };
        client.subscribe().await?;
        Ok((client, notifications))
    }

    async fn subscribe(&mut self) -> io::Result<()> {
        let services = self.request(DISCOVER_SERVICES, Vec::new()).await?;
        let mut subscribed = 0;
        for service in services
            .as_chunks::<16>()
            .0
            .iter()
            .filter_map(|uuid| short_uuid(uuid))
        {
            if !decode::SERVICES.contains(&service) {
                continue;
            }
            let found = self
                .request(DISCOVER_CHARACTERISTICS, wire_uuid(service).to_vec())
                .await?;
            // The service's UUID, then a UUID and a byte of properties for each.
            for entry in found.get(16..).unwrap_or_default().as_chunks::<17>().0 {
                let Some(characteristic) = short_uuid(entry) else {
                    continue;
                };
                let wanted = decode::NOTIFYING.contains(&characteristic);
                // The control point's replies matter even if it is only marked writable.
                if wanted
                    && (entry[16] & CAN_NOTIFY != 0 || characteristic == decode::CONTROL_POINT)
                {
                    let mut data = wire_uuid(characteristic).to_vec();
                    data.push(1);
                    self.request(ENABLE_NOTIFICATIONS, data).await?;
                    subscribed += 1;
                }
            }
        }
        if subscribed == 0 {
            return Err(io::Error::other("it has no sensor data the game can use"));
        }
        Ok(())
    }

    pub async fn write(&mut self, characteristic: u16, value: &[u8]) -> io::Result<()> {
        let mut data = wire_uuid(characteristic).to_vec();
        data.extend(value);
        self.request(WRITE, data).await.map(drop)
    }

    async fn request(&mut self, kind: u8, data: Vec<u8>) -> io::Result<Vec<u8>> {
        self.sequence = self.sequence.wrapping_add(1);
        let message = Message {
            kind,
            sequence: self.sequence,
            response: 0,
            data,
        };
        self.writer.write_all(&message.encode()).await?;
        let reply = timeout(REPLY_TIMEOUT, async {
            loop {
                match self.replies.recv().await {
                    // Skip a late reply to an earlier request.
                    Some(reply) if reply.sequence != self.sequence => {}
                    reply => break reply,
                }
            }
        })
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the trainer did not answer"))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the connection was closed"))?;
        if reply.response != 0 {
            return Err(io::Error::other(format!(
                "the trainer refused a request (code {})",
                reply.response
            )));
        }
        Ok(reply.data)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_are_in_written_order() {
        let bytes = wire_uuid(0x1826);
        assert_eq!(bytes[..8], [0, 0, 0x18, 0x26, 0, 0, 0x10, 0]);
        assert_eq!(short_uuid(&bytes), Some(0x1826));
        assert_eq!(short_uuid(&[0xA0; 16]), None);
        assert_eq!(short_uuid(&bytes[..15]), None);
    }

    #[tokio::test]
    async fn messages_round_trip() {
        let message = Message {
            kind: WRITE,
            sequence: 7,
            response: 0,
            data: vec![1, 2, 3],
        };
        let bytes = message.encode();
        assert_eq!(bytes, [1, 4, 7, 0, 0, 3, 1, 2, 3]);
        assert_eq!(Message::read(&mut &bytes[..]).await.unwrap(), message);
        assert!(Message::read(&mut &bytes[..8]).await.is_err());
    }
}
