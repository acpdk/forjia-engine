//! The way to a door for a page, on the connections of its browser.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::fingerprint::bytes_of;
use crate::{MAX_PACKET_BYTES, Problem, State};

/// Packets that may wait to be sent. After these, one more is not sent: what it says is in the next one.
const WAITING_TO_LEAVE: usize = 4;
/// Packets that may wait to be read.
const WAITING_TO_BE_READ: usize = 256;

// `web-sys` has these only for who builds with a flag of its own.
#[wasm_bindgen]
extern "C" {
    type WebTransport;
    #[wasm_bindgen(constructor, catch)]
    fn new(address: &str, options: &JsValue) -> Result<WebTransport, JsValue>;
    #[wasm_bindgen(method, getter)]
    fn ready(this: &WebTransport) -> Promise;
    #[wasm_bindgen(method, getter)]
    fn closed(this: &WebTransport) -> Promise;
    #[wasm_bindgen(method, getter)]
    fn datagrams(this: &WebTransport) -> JsValue;
    #[wasm_bindgen(method, catch)]
    fn close(this: &WebTransport) -> Result<(), JsValue>;

    /// The writer of what leaves and the reader of what arrives.
    type End;
    #[wasm_bindgen(method, catch)]
    fn write(this: &End, packet: &Uint8Array) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn read(this: &End) -> Result<Promise, JsValue>;

    #[wasm_bindgen(js_name = setTimeout, catch)]
    fn set_timeout(then: &Function, milliseconds: f64) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues, catch)]
    fn get_random_values(into: &Uint8Array) -> Result<JsValue, JsValue>;
}

#[derive(Default)]
struct Shared {
    writer: RefCell<Option<Rc<End>>>,
    leaving: Cell<usize>,
    arrived: RefCell<VecDeque<Vec<u8>>>,
    broken: RefCell<Option<Problem>>,
}

/// The way to a door.
pub struct Line {
    transport: WebTransport,
    shared: Rc<Shared>,
}

impl Line {
    /// Starts to connect with the door at `address`, such as `game.example:4433`, and does not wait for it.
    ///
    /// With a `fingerprint`, the door has to be the one that has it. Without one, the browser has to trust it, as
    /// with any page.
    ///
    /// # Errors
    ///
    /// When `fingerprint` is not one, or the browser gives no connection.
    pub fn to(address: &str, fingerprint: Option<&str>) -> Result<Self, Problem> {
        let options = options(fingerprint.map(bytes_of).transpose()?)
            .map_err(|error| problem("the connection was not prepared", &error))?;
        let transport = WebTransport::new(&format!("https://{address}/"), &options)
            .map_err(|error| problem("this browser gives no connection", &error))?;
        // Why it did not open arrives by `ready` too, and nobody else has to hear it.
        let closed = transport.closed();
        spawn_local(async move { drop(JsFuture::from(closed).await) });
        let shared = Rc::new(Shared::default());
        let (ready, datagrams) = (transport.ready(), transport.datagrams());
        let theirs = Rc::clone(&shared);
        spawn_local(async move {
            let what = if let Err(error) = JsFuture::from(ready).await {
                problem("the server was not reached", &error)
            } else {
                match listen(&datagrams, &theirs).await {
                    Ok(()) => Problem::new("the connection broke", "the server closed it"),
                    Err(error) => problem("the connection broke", &error),
                }
            };
            theirs.writer.replace(None);
            theirs.broken.replace(Some(what));
        });
        Ok(Self { transport, shared })
    }

    /// How it is doing.
    #[must_use]
    pub fn state(&self) -> State {
        if let Some(problem) = self.shared.broken.borrow().clone() {
            State::Broken(problem)
        } else if self.shared.writer.borrow().is_some() {
            State::Open
        } else {
            State::Coming
        }
    }

    /// The next packet that arrived, if any did.
    pub fn arrived(&mut self) -> Option<Vec<u8>> {
        self.shared.arrived.borrow_mut().pop_front()
    }

    /// Sends a packet that may be lost. Nothing is sent before it is open, nor over [`MAX_PACKET_BYTES`].
    pub fn send(&self, packet: &[u8]) {
        let leaving = self.shared.leaving.get();
        let Some(writer) = self.shared.writer.borrow().clone() else { return };
        if packet.len() > MAX_PACKET_BYTES || leaving >= WAITING_TO_LEAVE {
            return;
        }
        // What cannot be sent is as lost as what the network loses.
        if let Ok(sent) = writer.write(&Uint8Array::from(packet)) {
            self.shared.leaving.set(leaving.saturating_add(1));
            let shared = Rc::clone(&self.shared);
            spawn_local(async move {
                drop(JsFuture::from(sent).await);
                shared.leaving.set(shared.leaving.get().saturating_sub(1));
            });
        }
    }

    /// Not every browser says how long a packet takes to go and come back, so nothing.
    #[must_use]
    pub fn round_trip(&self) -> Option<Duration> {
        None
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        // One that never opened has nothing to close.
        drop(self.transport.close());
    }
}

fn options(fingerprint: Option<[u8; 32]>) -> Result<JsValue, JsValue> {
    let options = Object::new();
    // Over TCP, a lost packet would keep all the next ones waiting.
    set(&options, "requireUnreliable", &JsValue::TRUE)?;
    set(&options, "congestionControl", &"low-latency".into())?;
    if let Some(bytes) = fingerprint {
        let hash = Object::new();
        set(&hash, "algorithm", &"sha-256".into())?;
        set(&hash, "value", &Uint8Array::from(bytes.as_slice()))?;
        set(&options, "serverCertificateHashes", &Array::of1(&hash))?;
    }
    Ok(options.into())
}

/// Opens both ends of `datagrams` and keeps what arrives, until it is closed.
async fn listen(datagrams: &JsValue, shared: &Shared) -> Result<(), JsValue> {
    // Older browsers have the writable end ready, and the newer ones make it.
    let mut writable = Reflect::get(datagrams, &"writable".into())?;
    if writable.is_undefined() {
        writable = call(datagrams, "createWritable")?;
    }
    let writer: End = call(&writable, "getWriter")?.unchecked_into();
    let reader: End =
        call(&Reflect::get(datagrams, &"readable".into())?, "getReader")?.unchecked_into();
    shared.writer.replace(Some(Rc::new(writer)));
    loop {
        let read = JsFuture::from(reader.read()?).await?;
        let Ok(packet) = Reflect::get(&read, &"value".into())?.dyn_into::<Uint8Array>() else {
            return Ok(());
        };
        let mut arrived = shared.arrived.borrow_mut();
        if arrived.len() < WAITING_TO_BE_READ {
            arrived.push_back(packet.to_vec());
        }
    }
}

fn set(of: &Object, name: &str, value: &JsValue) -> Result<(), JsValue> {
    Reflect::set(of, &name.into(), value).map(drop)
}

fn call(of: &JsValue, name: &str) -> Result<JsValue, JsValue> {
    Reflect::get(of, &name.into())?.dyn_into::<Function>()?.call0(of)
}

fn problem(what: &str, error: &JsValue) -> Problem {
    let message = Reflect::get(error, &"message".into()).ok().and_then(|it| it.as_string());
    Problem::new(what, message.unwrap_or_else(|| format!("{error:?}")))
}

/// Gives the thread back to the page for `time`.
pub async fn pause(time: Duration) {
    let passed = Promise::new(&mut |resolve, _| {
        if set_timeout(&resolve, time.as_secs_f64() * 1000.0).is_err() {
            drop(resolve.call0(&JsValue::NULL));
        }
    });
    // The promise is only ever fulfilled.
    drop(JsFuture::from(passed).await);
}

/// A number that nobody can guess.
///
/// # Errors
///
/// When the browser gives none.
pub fn secret() -> Result<[u8; 16], Problem> {
    let mut bytes = [0; 16];
    let array = Uint8Array::new_with_length(16);
    get_random_values(&array).map_err(|error| problem("the browser gave no secret", &error))?;
    array.copy_to(&mut bytes);
    Ok(bytes)
}
