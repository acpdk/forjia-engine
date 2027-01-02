use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::runtime::Runtime;
use tokio::task::JoinHandle;
use wtransport::endpoint::IncomingSession;
use wtransport::endpoint::endpoint_side::Server;
use wtransport::tls::{Certificate, CertificateChain, PrivateKey, Sha256DigestFmt};
use wtransport::{Connection, Endpoint, ServerConfig, VarInt};

use crate::fingerprint::bytes;
use crate::settings::{WAITING_TO_LEAVE, Waiting, runtime, transport};
use crate::{MAX_PACKET_BYTES, Problem};

/// Who does not finish coming in after this long is left outside.
const LONGEST_WELCOME: Duration = Duration::from_secs(5);
/// Computers of one home or office that may be in at once, so that one alone does not fill the game.
const FROM_ONE_ADDRESS: usize = 16;

/// Somebody who came in through a [`Door`]. Nobody else ever gets the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Visitor(u64);

/// What happened at a [`Door`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Somebody is in, and may be spoken to.
    Came(Visitor),
    /// A packet as it was sent, from the one who sent it and nobody else.
    Said(Visitor, Vec<u8>),
    /// They left or their connection broke. They may come back as somebody else.
    Went(Visitor),
}

/// What a door shows to prove that it is itself.
pub struct Identity(wtransport::Identity);

impl Identity {
    /// A new one that nobody vouches for, for 14 days, which is what browsers take. Who comes has to know its
    /// [`Door::fingerprint`]. `names` are the names or addresses of this computer.
    ///
    /// # Errors
    ///
    /// When one of `names` cannot be the name of a computer.
    pub fn new(names: &[&str]) -> Result<Self, Problem> {
        wtransport::Identity::self_signed(names)
            .map(Self)
            .map_err(|error| Problem::new("a name of the server is not valid", error))
    }

    /// What [`Identity::to_text`] wrote.
    ///
    /// # Errors
    ///
    /// When it is not that.
    pub fn from_text(text: &str) -> Result<Self, Problem> {
        let read = || {
            let (certificate, key) = text.split_once(':')?;
            let certificate = Certificate::from_der(bytes(certificate)?).ok()?;
            let key = PrivateKey::from_der_pkcs8(bytes(key)?);
            Some(Self(wtransport::Identity::new(CertificateChain::single(certificate), key)))
        };
        read().ok_or_else(|| Problem::new("the identity of a server is not valid", "it is damaged"))
    }

    /// To be the same after starting again, or in another computer. Whoever has it can pass for this server.
    #[must_use]
    pub fn to_text(&self) -> String {
        let certificate = self.0.certificate_chain().as_slice().first();
        let digits =
            |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let certificate = certificate.map(|it| digits(it.der())).unwrap_or_default();
        format!("{certificate}:{}", digits(self.0.private_key().secret_der()))
    }

    /// What tells it from any other: 64 digits, from 0 to f.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let certificate = self.0.certificate_chain().as_slice().first();
        let digits = certificate.map(|it| it.hash().fmt(Sha256DigestFmt::DottedHex));
        digits.unwrap_or_default().replace(':', "")
    }
}

/// Everybody who is in, and who is coming in.
#[derive(Default)]
struct Inside {
    next: u64,
    /// The connection is missing while they are coming in.
    visitors: BTreeMap<Visitor, (IpAddr, Option<Connection>)>,
}

/// Takes in whoever comes, and carries what they and the game say.
pub struct Door {
    inside: Arc<Mutex<Inside>>,
    news: Receiver<(Event, Option<Waiting>)>,
    endpoint: Arc<Endpoint<Server>>,
    welcome: JoinHandle<()>,
    address: SocketAddr,
    fingerprint: String,
    runtime: Option<Runtime>,
}

impl Door {
    /// Opens a door at `address` for `places` visitors at most.
    ///
    /// # Errors
    ///
    /// When the address is taken or is not of this computer.
    pub fn open(address: SocketAddr, identity: &Identity, places: usize) -> Result<Self, Problem> {
        let fingerprint = identity.fingerprint();
        let config = ServerConfig::builder()
            .with_bind_address(address)
            .with_custom_transport(identity.0.clone_identity(), transport(WAITING_TO_LEAVE))
            .build();
        let runtime = runtime()?;
        let entered = runtime.enter();
        let shut = |error| Problem::new("the server could not open its address", error);
        let endpoint = Arc::new(Endpoint::server(config).map_err(shut)?);
        let address = endpoint.local_addr().map_err(shut)?;
        drop(entered);

        let inside = Arc::new(Mutex::new(Inside::default()));
        let (tell, news) = channel();
        let (door, everybody) = (Arc::clone(&endpoint), Arc::clone(&inside));
        let welcome = runtime.spawn(async move {
            loop {
                let incoming = door.accept().await;
                let from = incoming.remote_address().ip();
                let Some(visitor) = enter(&everybody, from, places) else {
                    incoming.refuse();
                    continue;
                };
                tokio::spawn(attend(incoming, visitor, Arc::clone(&everybody), tell.clone()));
            }
        });
        Ok(Self { inside, news, endpoint, welcome, address, fingerprint, runtime: Some(runtime) })
    }

    /// Where it is, with the port that the system chose when 0 was asked for.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// What tells this door from any other that says to be it: 64 digits, from 0 to f.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// What happened next, if anything did.
    pub fn news(&mut self) -> Option<Event> {
        self.news.try_recv().ok().map(read)
    }

    /// As [`news`](Self::news), but waits for it for as long as `time`.
    pub fn wait(&mut self, time: Duration) -> Option<Event> {
        self.news.recv_timeout(time).ok().map(read)
    }

    /// Sends a packet that may be lost. Nothing is sent to who has left, nor over [`MAX_PACKET_BYTES`].
    pub fn send(&self, to: Visitor, packet: &[u8]) {
        if packet.len() > MAX_PACKET_BYTES {
            return;
        }
        if let Some((_, Some(connection))) = lock(&self.inside).visitors.get(&to) {
            // What cannot be sent is as lost as what the network loses.
            drop(connection.send_datagram(packet));
        }
    }

    /// Puts somebody out. Their [`Event::Went`] comes as if they had left.
    pub fn put_out(&self, visitor: Visitor) {
        if let Some((_, Some(connection))) = lock(&self.inside).visitors.get(&visitor) {
            connection.close(VarInt::from_u32(0), b"");
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // Whoever takes people in does not expect a closed door.
            self.welcome.abort();
            drop(runtime.block_on(&mut self.welcome));
            self.endpoint.close(VarInt::from_u32(0), b"");
            // Long enough to say goodbye, so that nobody waits for a server that is gone.
            runtime.block_on(async {
                drop(
                    tokio::time::timeout(Duration::from_millis(200), self.endpoint.wait_idle())
                        .await,
                );
            });
            runtime.shutdown_background();
        }
    }
}

fn read((event, waiting): (Event, Option<Waiting>)) -> Event {
    if let Some(waiting) = waiting {
        waiting.leave();
    }
    event
}

/// Whoever stops while holding it leaves nothing half done.
fn lock(inside: &Mutex<Inside>) -> MutexGuard<'_, Inside> {
    inside.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A place for somebody who comes `from` there, if there is one.
fn enter(inside: &Mutex<Inside>, from: IpAddr, places: usize) -> Option<Visitor> {
    let mut inside = lock(inside);
    let neighbours = inside.visitors.values().filter(|(address, _)| *address == from).count();
    if inside.visitors.len() >= places || neighbours >= FROM_ONE_ADDRESS {
        return None;
    }
    let visitor = Visitor(inside.next);
    inside.next = inside.next.saturating_add(1);
    inside.visitors.insert(visitor, (from, None));
    Some(visitor)
}

async fn attend(
    incoming: IncomingSession,
    visitor: Visitor,
    inside: Arc<Mutex<Inside>>,
    tell: Sender<(Event, Option<Waiting>)>,
) {
    let welcome = async { incoming.await.ok()?.accept().await.ok() };
    if let Ok(Some(connection)) = tokio::time::timeout(LONGEST_WELCOME, welcome).await {
        if let Some((_, place)) = lock(&inside).visitors.get_mut(&visitor) {
            *place = Some(connection.clone());
        }
        // Nobody listens any more only when the door is being closed.
        let mut heard = tell.send((Event::Came(visitor), None)).is_ok();
        let waiting = Waiting::default();
        while heard && let Ok(packet) = connection.receive_datagram().await {
            if waiting.enter() {
                heard = tell
                    .send((Event::Said(visitor, packet.to_vec()), Some(waiting.clone())))
                    .is_ok();
            }
        }
        drop(tell.send((Event::Went(visitor), None)));
    }
    lock(&inside).visitors.remove(&visitor);
}
