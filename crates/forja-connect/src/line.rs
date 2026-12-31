use std::net::Ipv4Addr;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::runtime::Runtime;
use wtransport::endpoint::endpoint_side::Client;
use wtransport::tls::Sha256Digest;
use wtransport::{ClientConfig, Connection, Endpoint, VarInt};

use crate::settings::{Waiting, runtime, transport};
use crate::{MAX_PACKET_BYTES, Problem};

/// How a [`Line`] is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Nothing is known of the other side yet.
    Coming,
    /// Packets go and come.
    Open,
    /// It will not open again: another line has to be made.
    Broken(Problem),
}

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
        let runtime = runtime()?;
        let endpoint = {
            let _entered = runtime.enter();
            endpoint(fingerprint)?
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

fn endpoint(fingerprint: Option<&str>) -> Result<Endpoint<Client>, Problem> {
    let trusted = fingerprint.map(digest).transpose()?;
    let configured = |builder: wtransport::config::ClientConfigBuilder<_>| {
        let mut config = match &trusted {
            Some(digest) => builder.with_server_certificate_hashes([digest.clone()]),
            None => builder.with_native_certs(),
        }
        .build();
        config.quic_config_mut().transport_config(Arc::new(transport()));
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

/// The bytes that 64 digits write.
fn digest(fingerprint: &str) -> Result<Sha256Digest, Problem> {
    let wrong = || Problem::new("the fingerprint must be 64 digits from 0 to f", fingerprint);
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(wrong());
    }
    let mut bytes = [0; 32];
    for (byte, digits) in bytes.iter_mut().zip(fingerprint.as_bytes().chunks(2)) {
        let digits = std::str::from_utf8(digits).map_err(|_| wrong())?;
        *byte = u8::from_str_radix(digits, 16).map_err(|_| wrong())?;
    }
    Ok(Sha256Digest::new(bytes))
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
