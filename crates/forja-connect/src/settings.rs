use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};
use wtransport::quinn::{IdleTimeout, TransportConfig, VarInt};

use crate::{MAX_PACKET_BYTES, Problem};

/// Without news for this long, the other side is gone.
const LONGEST_SILENCE_MS: u32 = 10_000;
/// Packets that may wait to be sent when the network takes no more. After these, the oldest is thrown away: what
/// it says is in the next one.
pub const WAITING_TO_LEAVE: usize = 4;
/// The same between two servers, which say more at once.
pub const WAITING_BETWEEN_SERVERS: usize = 32;
/// Packets of one computer that may wait to be read. A game reads them many times a second, so more than
/// these come from somebody who only wants to be a nuisance.
const WAITING_TO_BE_READ: usize = 256;

/// How both sides use the connection: little memory for each, and nothing that keeps a packet waiting. No more than
/// `waiting` packets wait to be sent.
pub fn transport(waiting: usize) -> TransportConfig {
    let mut transport = TransportConfig::default();
    transport
        .max_idle_timeout(Some(IdleTimeout::from(VarInt::from_u32(LONGEST_SILENCE_MS))))
        .keep_alive_interval(Some(Duration::from_secs(2)))
        .datagram_send_buffer_size(MAX_PACKET_BYTES.saturating_mul(waiting))
        .datagram_receive_buffer_size(Some(64 * 1024))
        // The game uses no streams, but WebTransport opens a few to agree on the connection.
        .max_concurrent_bidi_streams(VarInt::from_u32(4))
        .max_concurrent_uni_streams(VarInt::from_u32(8))
        .stream_receive_window(VarInt::from_u32(16 * 1024))
        .receive_window(VarInt::from_u32(64 * 1024));
    transport
}

/// The network of one door or line, in a thread that only does that.
pub fn runtime() -> Result<Runtime, Problem> {
    // One worker: with none, nothing would move while nobody waits.
    Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("network")
        .enable_all()
        .build()
        .map_err(|error| Problem::new("the thread of the network could not start", error))
}

/// How many packets of one computer wait to be read.
#[derive(Clone, Default)]
pub struct Waiting(Arc<AtomicUsize>);

impl Waiting {
    /// Whether there is room for one more, which then counts.
    pub fn enter(&self) -> bool {
        let room =
            |waiting: usize| (waiting < WAITING_TO_BE_READ).then(|| waiting.saturating_add(1));
        self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, room).is_ok()
    }

    pub fn leave(&self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
