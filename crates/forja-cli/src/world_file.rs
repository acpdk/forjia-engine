//! The file that the servers of one world share.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::Args;
use forja_connect::{Identity, secret};
use forja_core::Game;
use forja_net::{ServerCard, Shared};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::{check_output_path, read_text, write_text};
use crate::online::no_network;

#[derive(Args)]
pub(crate) struct WorldOptions {
    /// Where each server can be reached, and the place that its zone is around, as in
    /// `203.0.113.7:4433=-100,0,50`. Each place of the world belongs to the nearest one; repeat it for each
    #[arg(long = "server", required = true, allow_hyphen_values = true)]
    servers: Vec<Site>,
    /// File to write, ending in .json; replaced when it exists. Whoever has it can pass for any of the servers
    #[arg(long)]
    out: PathBuf,
}

#[derive(Clone)]
struct Site {
    address: String,
    site: [f32; 3],
}

impl FromStr for Site {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let read = || {
            let (address, site) = text.split_once('=')?;
            let port = address.rsplit_once(':')?.1;
            port.parse::<u16>().ok().filter(|port| *port > 0)?;
            let numbers: Result<Vec<f32>, _> = site.split(',').map(str::parse).collect();
            let site: [f32; 3] = numbers.ok()?.try_into().ok()?;
            site.iter()
                .all(|it| it.is_finite())
                .then(|| Self { address: address.to_string(), site })
        };
        read().ok_or_else(|| "write it as `203.0.113.7:4433=-100,0,50`".to_string())
    }
}

/// What the file has.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorldFile {
    secret: [u8; 16],
    servers: Vec<ServerCard>,
    /// What each one proves that it is itself with.
    identities: Vec<String>,
}

/// Writes the file with which `serve --world` starts each of the servers.
pub(crate) fn world<G: Game>(options: &WorldOptions) -> Result<Envelope, Envelope> {
    if G::SIGHT.is_none() {
        return Err(Envelope::bad_input(
            "this game cannot be shared by several servers",
            Value::Null,
        )
        .with_next("Say in `Game::SIGHT` how far its players see."));
    }
    check_output_path(&options.out, "json")?;
    let sites: Vec<[f32; 3]> = options.servers.iter().map(|server| server.site).collect();
    if sites.iter().enumerate().any(|(it, site)| sites.iter().take(it).any(|other| other == site)) {
        return Err(Envelope::bad_input("two servers have the same place", Value::Null));
    }
    let mut file = WorldFile {
        secret: secret().map_err(|problem| no_network(&problem))?,
        servers: Vec::new(),
        identities: Vec::new(),
    };
    for Site { address, site } in &options.servers {
        let name = address.rsplit_once(':').map_or(address.as_str(), |(name, _)| name);
        let name = name.trim_matches(['[', ']']);
        let identity = Identity::new(&[name]).map_err(|problem| no_network(&problem))?;
        let fingerprint = Some(identity.fingerprint());
        file.servers.push(ServerCard { address: address.clone(), fingerprint, site: *site });
        file.identities.push(identity.to_text());
    }
    let text = serde_json::to_string_pretty(&file).unwrap_or_default();
    // Closed to the others before there is any secret in it.
    write_text(&options.out, "")?;
    only_for_its_owner(&options.out);
    write_text(&options.out, &text)?;
    let data = json!({"path": options.out, "servers": file.servers});
    Ok(Envelope::success(format!("{} servers, for 14 days", file.servers.len()), data)
        .with_next("Start each one with `serve SCENE --world FILE --server N`, from 0 on."))
}

/// Nobody else in this computer may read the secrets. Where that cannot be said, the file is as any other.
fn only_for_its_owner(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        drop(std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// What the server `own` needs of the file at `path`.
pub(crate) fn read_world<G: Game>(path: &str, own: usize) -> Result<(Shared, Identity), Envelope> {
    let wrong = |why: String| {
        Envelope::bad_input(format!("{path}: {why}"), Value::Null)
            .with_next("Write it with the command `world`.")
    };
    if G::SIGHT.is_none() {
        return Err(wrong("this game has no `Game::SIGHT`".to_string()));
    }
    let file: WorldFile =
        serde_json::from_str(&read_text(path)?).map_err(|error| wrong(error.to_string()))?;
    let identity = file.identities.get(own).filter(|_| own < file.servers.len());
    let identity = identity.ok_or_else(|| wrong(format!("there is no server {own}")))?;
    let identity = Identity::from_text(identity).map_err(|problem| wrong(problem.to_string()))?;
    Ok((Shared { servers: file.servers, own, secret: file.secret }, identity))
}
