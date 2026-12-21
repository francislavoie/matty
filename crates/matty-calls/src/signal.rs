//! What Calls 1.x puts in its signalling messages, both ways.

#[cfg(test)]
use std::io::Read as _;
use std::io::Write as _;

#[cfg(test)]
use flate2::read::ZlibDecoder;
use flate2::{Compression, write::ZlibEncoder};
use serde_json::{Value, json};

/// A session description or ICE candidate from the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    /// The server wants to change the connection, as when someone else's
    /// audio is added.
    Offer(String),
    /// Its answer to our offer.
    Answer(String),
    /// Where the media server can be reached.
    Candidate(Candidate),
}

/// An ICE candidate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// The `candidate:` line.
    pub(crate) candidate: String,
    /// The media section it is for.
    pub(crate) mid: String,
    /// That section's index.
    pub(crate) index: i32,
}

/// The largest session description taken from a server.
const MAX_SDP: usize = 512 * 1024;

/// Reads a `signal` event's JSON; `None` for anything else, an empty
/// candidate (the end of the list) included.
pub(crate) fn read(json: &str) -> Option<Signal> {
    if json.len() > MAX_SDP {
        return None;
    }
    let value: Value = serde_json::from_str(json).ok()?;
    let sdp = || value["sdp"].as_str().map(str::to_owned);
    match value["type"].as_str()? {
        "offer" => sdp().map(Signal::Offer),
        "answer" => sdp().map(Signal::Answer),
        "candidate" => {
            let candidate = &value["candidate"];
            let line = candidate["candidate"].as_str()?;
            // The media server also lists its own loopback address, which
            // only ever reaches something else on this computer.
            if line.is_empty() || is_loopback(line) {
                return None;
            }
            Some(Signal::Candidate(Candidate {
                candidate: line.to_owned(),
                mid: candidate["sdpMid"].as_str().unwrap_or("0").to_owned(),
                index: candidate["sdpMLineIndex"]
                    .as_i64()
                    .and_then(|index| i32::try_from(index).ok())
                    .unwrap_or_default(),
            }))
        }
        _ => None,
    }
}

/// Whether an ICE candidate line names a loopback address: its fifth field.
fn is_loopback(line: &str) -> bool {
    line.split_whitespace()
        .nth(4)
        .and_then(|address| address.parse::<std::net::IpAddr>().ok())
        .is_some_and(|address| address.is_loopback())
}

/// A session description for the `sdp` request: its JSON, compressed, since
/// one from a computer with many network interfaces passes the server's
/// message limit.
pub(crate) fn pack(kind: &str, sdp: &str) -> std::io::Result<Vec<u8>> {
    let json = json!({ "type": kind, "sdp": sdp }).to_string();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(json.as_bytes())?;
    encoder.finish()
}

/// Reads [`pack`]'s output, for tests.
#[cfg(test)]
pub(crate) fn unpack(bytes: &[u8]) -> Option<(String, String)> {
    let mut json = Vec::new();
    ZlibDecoder::new(bytes)
        .take(MAX_SDP as u64)
        .read_to_end(&mut json)
        .ok()?;
    let value: Value = serde_json::from_slice(&json).ok()?;
    Some((
        value["type"].as_str()?.to_owned(),
        value["sdp"].as_str()?.to_owned(),
    ))
}

/// The `ice` request's data: JSON in a string.
pub(crate) fn ice(candidate: &Candidate) -> Value {
    json!({ "data": json!({
        "candidate": candidate.candidate,
        "sdpMid": candidate.mid,
        "sdpMLineIndex": candidate.index,
    }).to_string() })
}

/// Marks a server offer `a=ice-lite`, so libwebrtc keeps the ICE role it
/// has.
///
/// Matty offers first, which makes it the controlling side. When the server
/// offers a change, libwebrtc m150 takes the controlled role with its
/// answer, although RFC 8445 §6.1.1 keeps the role for the connection's
/// life. Both sides are then controlled; Calls before 1.11.6 ignores the
/// checks that follow, and the call drops about five seconds later. Facing
/// an ICE-lite offer, libwebrtc's rule is to be controlling, which is what
/// it was. Nothing changes on the wire. Upstream WebRTC has fixed the flip;
/// drop this once LiveKit's build has the fix.
pub(crate) fn keep_ice_role(offer: &str) -> String {
    if offer.lines().any(|line| line.trim_end() == "a=ice-lite") {
        return offer.to_owned();
    }
    // A session-level attribute: before the first media section.
    match offer.find("\nm=") {
        Some(at) => format!("{}a=ice-lite\r\n{}", &offer[..=at], &offer[at + 1..]),
        None => format!("{offer}a=ice-lite\r\n"),
    }
}

/// The DataChannel Calls uses for pings, and for signalling where the server
/// has that on.
#[cfg_attr(not(feature = "webrtc"), allow(dead_code))]
pub(crate) const DATA_CHANNEL: &str = "calls-dc";

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn descriptions_round_trip_and_shrink() {
        let sdp =
            "v=0\r\n".to_owned() + &"a=candidate:1 1 udp 1 192.0.2.1 9 typ host\r\n".repeat(90);
        let packed = pack("answer", &sdp).unwrap();
        assert!(packed.len() < 1000, "{} bytes", packed.len());
        assert_eq!(unpack(&packed), Some(("answer".into(), sdp)));
    }

    #[test]
    fn server_signals_decode() {
        assert_eq!(
            read(r#"{"type":"offer","sdp":"v=0"}"#),
            Some(Signal::Offer("v=0".into()))
        );
        let candidate = |line: &str| {
            json!({"type": "candidate", "candidate": {
                "candidate": line, "sdpMid": "1", "sdpMLineIndex": 1, "usernameFragment": null
            }})
            .to_string()
        };
        let line = "candidate:1 1 udp 2130706431 192.0.2.1 8443 typ host";
        assert_eq!(
            read(&candidate(line)),
            Some(Signal::Candidate(Candidate {
                candidate: line.into(),
                mid: "1".into(),
                index: 1
            }))
        );
        assert_eq!(read(&candidate("")), None, "the end of the list");
        for loopback in ["127.0.0.1", "::1"] {
            let line = format!("candidate:1 1 udp 1 {loopback} 8443 typ host");
            assert_eq!(read(&candidate(&line)), None);
        }
        assert_eq!(read("not json"), None);
        assert_eq!(read(r#"{"type":"pranswer","sdp":"v=0"}"#), None);
    }

    #[test]
    fn a_server_offer_is_marked_lite_once_before_its_media() {
        let offer =
            "v=0\r\no=- 1 2 IN IP4 0.0.0.0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\n";
        let marked = keep_ice_role(offer);
        assert_eq!(
            marked,
            "v=0\r\no=- 1 2 IN IP4 0.0.0.0\r\na=ice-lite\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\n"
        );
        assert_eq!(keep_ice_role(&marked), marked);
    }
}
