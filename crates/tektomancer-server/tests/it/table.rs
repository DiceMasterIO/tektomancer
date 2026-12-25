//! Every route's replies, pinned. `requests.txt` lists the requests; the
//! files in `tests/golden` hold the status, the error code or content type
//! and a digest of each reply.

use crate::golden;
use crate::http::{get, plain as unsettled, request, runtime, send, settle, settled};
use crate::http::{Reply, Server};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tektomancer_npc::sample::market_town;
use tektomancer_server::ServerConfig;
use tektomancer_tactical::{layouts, TacticalLayout};

const TABLE: &str = include_str!("requests.txt");

/// A body too long for the table, where it is written `@name`, followed by
/// the places in it to change and their new values.
fn body(text: &str) -> Value {
    let mut words = text.split(' ');
    let name = words.next().unwrap();
    let grass = |side| json!(TacticalLayout::new("grass", side, side, "grass"));
    let (seed, settlement, buildings) = market_town();
    let mut town = json!({ "world_seed": seed.to_string(), "settlement": settlement });
    town["buildings"] = json!(buildings);
    let mut body = match name.split_once('*') {
        Some(("inn", n)) => {
            let inn = json!({ "id": "1", "settlement_id": "7", "function": "inn",
                "capacity": 1, "workplace_slots": 1, "wealth": 1 });
            town["buildings"] = json!(vec![inn; n.parse().unwrap()]);
            town
        }
        Some((_, side)) => grass(side.parse().unwrap()),
        None if name == "market-town" => town,
        None if name == "cell" => {
            let cell = get(unsettled(), "/v1/tactical/cell/518/822").json();
            json!({ "gx": 518, "gy": 822, "layout": cell["layout"] })
        }
        None => json!(layouts::by_name(name).unwrap()),
    };
    while let Some(place) = words.next() {
        let value = serde_json::from_str(words.next().unwrap()).unwrap();
        let (parent, key) = place.rsplit_once('/').unwrap();
        body.pointer_mut(parent).unwrap()[key] = value;
    }
    body
}

/// `body` without the release that made it, so a new one changes no digest.
fn released(body: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(body) else {
        return body.to_vec();
    };
    let release = env!("CARGO_PKG_VERSION");
    let named = [
        "_version\":\"",
        "tektomancer-refine ",
        "tektomancer-blocks ",
    ]
    .into_iter();
    let cut = |text: String, by| text.replace(&format!("{by}{release}"), by);
    named.fold(text.to_owned(), cut).into_bytes()
}

/// The digest covers what a client relies on: whether it may keep the body,
/// whether an `ETag` says so, the sheet mapping, and the body. The tag itself
/// names the release.
fn pinned(line: &str, reply: &Reply) -> (String, Vec<u8>) {
    let kind = match reply.header("content-type") {
        "application/json" if reply.status >= 400 => reply.refusal().1,
        kind => kind.to_owned(),
    };
    let tagged = reply.header("etag").len() == 34;
    let [keep, mapping] = ["cache-control", "x-tektomancer-sheet-mapping"].map(|h| reply.header(h));
    let head = format!("{keep} {tagged} {mapping}\n");
    let digested = [head.into_bytes(), released(&reply.body)].concat();
    (format!("{} {kind} {line}", reply.status), digested)
}

/// Sends the requests under a heading of the table, eight at a time.
fn replay(heading: &str, server: &Server) {
    let mut sections = TABLE.split("# ");
    let section = sections.find(|s| s.starts_with(heading)).unwrap();
    let lines: Vec<&str> = section.lines().skip(1).filter(|l| !l.is_empty()).collect();
    let ask = |line: &&str| {
        let named = line.split_once(" @");
        let full = named.map(|(route, text)| format!("{route} {}", body(text)));
        let request = request(full.as_deref().unwrap_or(line));
        runtime().spawn(send(Arc::clone(server), request))
    };
    let mut cases = Vec::new();
    for some in lines.chunks(8) {
        let asked: Vec<_> = some.iter().map(ask).collect();
        let replies = asked.into_iter().map(|a| runtime().block_on(a).unwrap());
        cases.extend(some.iter().zip(replies).map(|(line, r)| pinned(line, &r)));
    }
    golden::check(heading, cases);
}

/// One test per heading, so that each can run alone.
macro_rules! replays {
    ($($heading:ident $server:expr;)*) => {$(
        #[test]
        fn $heading() {
            replay(stringify!($heading), $server);
        }
    )*};
}

replays! {
    world settled();
    overview settled();
    oblique unsettled();
    relief settled();
    society settled();
    sites settled();
    people settled();
    cells settled();
    windows unsettled();
    dungeons unsettled();
    layouts unsettled();
    edits unsettled();
    plain unsettled();
    mapped &settle(mapped_sheets);
}

/// Every reply that holds a person, under `--sheet-mapping`.
fn mapped_sheets(config: &mut ServerConfig) {
    let krate = Path::new(env!("CARGO_MANIFEST_DIR"));
    config.sheet_mapping = Some(krate.join("mappings/5e-srd-monster.json"));
}
