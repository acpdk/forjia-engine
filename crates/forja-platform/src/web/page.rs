//! What the page gives to the game and what the game tells to the page.

use std::path::PathBuf;

use js_sys::{Array, Function, JSON, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{RequestCache, RequestInit, Response, UrlSearchParams};

use super::{failure, window};
use crate::PlatformError;

/// The list of the files of the game, and the folder where they are, both beside the page.
const LIST: &str = "files.json";
const FOLDER: &str = "files";
/// The arguments of the address of the page: `?argument=run&argument=scene.json`.
const ARGUMENT: &str = "argument";
/// The function of the page that gets the answer of the game.
const ANSWER: &str = "forjaAnswer";

/// Runs `work` without stopping the page.
pub fn start(work: impl Future<Output = ()> + 'static) {
    spawn_local(work);
}

/// The command line in the address of the page, or nothing.
pub fn arguments() -> Vec<String> {
    let search = web_sys::window().and_then(|it| it.location().search().ok());
    let given = search.and_then(|it| UrlSearchParams::new_with_str(&it).ok());
    given.iter().flat_map(|it| it.get_all(ARGUMENT)).filter_map(|it| it.as_string()).collect()
}

/// Brings every file of the game.
///
/// # Errors
/// When one does not arrive.
pub async fn files() -> Result<Vec<(PathBuf, Vec<u8>)>, PlatformError> {
    let list = bring(LIST).await?;
    let list = JSON::parse(&String::from_utf8_lossy(&list)).map_err(failure)?;
    let names: Vec<String> = Array::from(&list).iter().filter_map(|it| it.as_string()).collect();
    // All are asked for before the first is waited for.
    let asked: Vec<_> = names.iter().map(|name| ask(&address(name))).collect();
    let mut files = Vec::new();
    for (name, asked) in names.into_iter().zip(asked) {
        let bytes = receive(&name, asked?).await?;
        files.push((PathBuf::from(name), bytes));
    }
    Ok(files)
}

/// Gives the page the answer of the command, in JSON, and the exit code of the program.
pub fn answer(text: &str, code: u8) {
    web_sys::console::log_1(&text.into());
    let page = js_sys::global();
    let hear = Reflect::get(&page, &ANSWER.into()).and_then(JsCast::dyn_into::<Function>);
    if let Ok(hear) = hear {
        drop(hear.call2(&JsValue::NULL, &text.into(), &code.into()));
    }
}

/// Writes in the console of the browser.
pub fn warn(text: &str) {
    web_sys::console::warn_1(&text.into());
}

/// The address of a file of the game, whose name may have spaces or a `#`.
fn address(name: &str) -> String {
    let parts = name.split('/').map(|it| String::from(js_sys::encode_uri_component(it)));
    [FOLDER.to_string()].into_iter().chain(parts).collect::<Vec<_>>().join("/")
}

pub(super) async fn bring(address: &str) -> Result<Vec<u8>, PlatformError> {
    receive(address, ask(address)?).await
}

fn ask(address: &str) -> Result<js_sys::Promise, PlatformError> {
    let options = RequestInit::new();
    // A game that was made again must not mix its new files with the old ones.
    options.set_cache(RequestCache::NoCache);
    Ok(window()?.fetch_with_str_and_init(address, &options))
}

async fn receive(name: &str, asked: js_sys::Promise) -> Result<Vec<u8>, PlatformError> {
    let because = |error: PlatformError| PlatformError(format!("{name} did not arrive: {error}"));
    let wrong = |error: JsValue| because(failure(error));
    let answer: Response = JsFuture::from(asked).await.map_err(wrong)?.unchecked_into();
    if !answer.ok() {
        return Err(because(PlatformError(format!("the server answered {}", answer.status()))));
    }
    let bytes = JsFuture::from(answer.array_buffer().map_err(wrong)?).await.map_err(wrong)?;
    Ok(Uint8Array::new(&bytes).to_vec())
}
