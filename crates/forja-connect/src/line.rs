use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::net::Ipv4Addr;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::runtime::Runtime;
use wtransport::endpoint::endpoint_side::Client;
use wtransport::tls::Sha256Digest;
use wtransport::{ClientConfig, Connection, Endpoint, VarInt};

use crate::fingerprint::bytes_of;
use crate::settings::{WAITING_BETWEEN_SERVERS, WAITING_TO_LEAVE, Waiting, runtime, transport};
use crate::{MAX_PACKET_BYTES, Problem, State};

/// The way to a [`Door`](crate::Door).
pub struct Line {
    connection: Arc<OnceLock<Connection>>,
    news: Receiver<Result<Vec<u8>, Problem>>,
    waiting: Waiting,
    broken: Option<Problem>,
    runtime: Option<Runtime>,
}

impl Line {
    /// Starts to connect with the door at `address`, such as `game.example:4433`, and does not wait for it.
    ///
    /// With a `fingerprint`, the door has to be the one that has it. Without one, the system has to trust it, as
    /// with any page.
    ///
    /// # Errors
    ///
    /// When `fingerprint` is not one, or this computer gives no connection.
    pub fn to(address: &str, fingerprint: Option<&str>) -> Result<Self, Problem> {
        Self::with_room(address, fingerprint, WAITING_TO_LEAVE)
    }

    /// As [`Line::to`], from a server to another, which say more to each other.
    ///
    /// # Errors
    ///
    /// The same ones.
    pub fn between_servers(address: &str, fingerprint: Option<&str>) -> Result<Self, Problem> {
        Self::with_room(address, fingerprint, WAITING_BETWEEN_SERVERS)
    }

    fn with_room(address: &str, fingerprint: Option<&str>, room: usize) -> Result<Self, Problem> {
        let runtime = runtime()?;
        let endpoint = {
            let _entered = runtime.enter();
            endpoint(fingerprint, room)?
        };
        let (tell, news) = channel();
        let connection = Arc::new(OnceLock::new());
        let waiting = Waiting::default();
        let address = format!("https://{address}/");
        runtime.spawn(listen(endpoint, address, Arc::clone(&connection), waiting.clone(), tell));
        Ok(Self { connection, news, waiting, broken: None, runtime: Some(runtime) })
    }

    /// How it is doing, as far as what [`arrived`](Self::arrived) has read.
    #[must_use]
    pub fn state(&self) -> State {
        match (&self.broken, self.connection.get()) {
            (Some(problem), _) => State::Broken(problem.clone()),
            (None, Some(_)) => State::Open,
            (None, None) => State::Coming,
        }
    }

    /// The next packet that arrived, if any did.
    pub fn arrived(&mut self) -> Option<Vec<u8>> {
        match self.news.try_recv() {
            Ok(Ok(packet)) => {
                self.waiting.leave();
                Some(packet)
            }
            Ok(Err(problem)) => {
                self.broken = Some(problem);
                None
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    /// Sends a packet that may be lost. Nothing is sent before it is open, nor over [`MAX_PACKET_BYTES`].
    pub fn send(&self, packet: &[u8]) {
        if packet.len() <= MAX_PACKET_BYTES
            && let Some(connection) = self.connection.get()
        {
            // What cannot be sent is as lost as what the network loses.
            drop(connection.send_datagram(packet));
        }
    }

    /// How long a packet takes to go and come back, once it is open.
    #[must_use]
    pub fn round_trip(&self) -> Option<Duration> {
        self.connection.get().map(Connection::rtt)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.get() {
            connection.close(VarInt::from_u32(0), b"");
        }
        if let Some(runtime) = self.runtime.take() {
            // Long enough for the goodbye to leave.
            runtime.shutdown_timeout(Duration::from_millis(50));
        }
    }
}

fn endpoint(fingerprint: Option<&str>, room: usize) -> Result<Endpoint<Client>, Problem> {
    let trusted = fingerprint.map(bytes_of).transpose()?.map(Sha256Digest::new);
    let configured = |builder: wtransport::config::ClientConfigBuilder<_>| {
        let mut config = match &trusted {
            Some(digest) => builder.with_server_certificate_hashes([digest.clone()]),
            None => builder.with_native_certs(),
        }
        .build();
        config.quic_config_mut().transport_config(Arc::new(transport(room)));
        config
    };
    // Where there is no IPv6, only IPv4 is left.
    Endpoint::client(configured(ClientConfig::builder().with_bind_default()))
        .or_else(|_| {
            let anywhere = (Ipv4Addr::UNSPECIFIED, 0).into();
            Endpoint::client(configured(ClientConfig::builder().with_bind_address(anywhere)))
        })
        .map_err(|error| Problem::new("this computer gives no connection", error))
}

async fn listen(
    endpoint: Endpoint<Client>,
    address: String,
    line: Arc<OnceLock<Connection>>,
    waiting: Waiting,
    tell: Sender<Result<Vec<u8>, Problem>>,
) {
    let problem = match endpoint.connect(address).await {
        Err(error) => Problem::new("the server was not reached", error),
        Ok(connection) => {
            let connection = line.get_or_init(|| connection);
            loop {
                match connection.receive_datagram().await {
                    Err(error) => break Problem::new("the connection broke", error),
                    Ok(packet) if waiting.enter() && tell.send(Ok(packet.to_vec())).is_err() => {
                        return;
                    }
                    Ok(_) => {}
                }
            }
        }
    };
    // Nobody listens any more only when the line is being dropped.
    drop(tell.send(Err(problem)));
}

/// Sleeps for `time`. In a page, which has only one thread, it gives that back.
pub async fn pause(time: Duration) {
    std::thread::sleep(time);
}

/// A number that nobody can guess.
///
/// # Errors
///
/// When the browser gives none, for who plays in one.
pub fn secret() -> Result<[u8; 16], Problem> {
    // The seeds of the hash maps of Rust come from the randomness of the system, and are different each time.
    let half = || u128::from(RandomState::new().build_hasher().finish());
    Ok((half() << 64 | half()).to_le_bytes())
}
