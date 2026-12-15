//! The Calls v1 signalling envelope over the Mattermost WebSocket.
//!
//! Client requests are ordinary WebSocket requests `{seq, action, data}` with
//! `action = "custom_com.mattermost.calls_<type>"`. Everything goes as a JSON
//! text frame except SDP: the server reads at most 8 KB per message, so the
//! session description (JSON) is zlib-compressed and sent as raw bytes in
//! `data.data` of a msgpack-encoded *binary* frame. Server events come back as
//! JSON text frames named `custom_com.mattermost.calls_<event>`.

use std::io::Write as _;

use flate2::{Compression, write::ZlibEncoder};
use serde::Serialize;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::Res;

pub const PREFIX: &str = "custom_com.mattermost.calls_";

/// The server's limit for one client message (Mattermost reads at most 8 KB).
pub const MAX_CLIENT_MESSAGE: usize = 8 * 1024;

/// A request in a JSON text frame.
pub fn text_request(seq: i64, kind: &str, data: Value) -> Message {
    let body = json!({ "seq": seq, "action": format!("{PREFIX}{kind}"), "data": data });
    Message::Text(body.to_string().into())
}

#[derive(Serialize)]
struct BinaryRequest {
    seq: i64,
    action: String,
    data: SdpData,
}

#[derive(Serialize)]
struct SdpData {
    #[serde(with = "serde_bytes")]
    data: Vec<u8>,
}

/// An `sdp` request: the session description's JSON, zlib-compressed, as
/// msgpack `bin` in a binary frame. Returns the frame and its size.
pub fn sdp_request(seq: i64, description_json: &str) -> Res<(Message, usize)> {
    let request = BinaryRequest {
        seq,
        action: format!("{PREFIX}sdp"),
        data: SdpData {
            data: zlib(description_json.as_bytes())?,
        },
    };
    // Named fields: the server decodes into a struct with msgpack tags
    // `seq`, `action` and `data`.
    let frame = rmp_serde::to_vec_named(&request)?;
    let size = frame.len();
    if size > MAX_CLIENT_MESSAGE {
        return Err(format!("sdp frame is {size} bytes, over the server's 8 KB limit").into());
    }
    Ok((Message::Binary(frame.into()), size))
}

pub fn zlib(bytes: &[u8]) -> Res<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    Ok(encoder.finish()?)
}

#[cfg(test)]
/// Inflates at most `cap` bytes, as the server caps SDP it inflates.
pub fn unzlib(bytes: &[u8], cap: u64) -> Res<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(bytes)
        .take(cap)
        .read_to_end(&mut out)?;
    Ok(out)
}

/// DataChannel (`calls-dc`) messages: a msgpack uint8 type, then an optional
/// msgpack payload. Only what the spike sends or logs.
pub mod dc {
    pub const PING: u8 = 1;

    /// The type goes as a msgpack `uint 8` (0xcc, then the byte), which is
    /// how the server encodes it too, not as a positive fixint.
    pub fn encode(kind: u8) -> Vec<u8> {
        vec![0xcc, kind]
    }

    pub fn describe(bytes: &[u8]) -> String {
        let (kind, payload) = match bytes {
            [0xcc, kind, payload @ ..] => (*kind, payload),
            [kind, payload @ ..] if *kind < 0x80 => (*kind, payload),
            [] => return "empty".into(),
            _ => return format!("undecoded {bytes:02x?}"),
        };
        let name = match kind {
            1 => "Ping",
            2 => "Pong",
            3 => "SDP",
            4 => "LossRate",
            5 => "RoundTripTime",
            6 => "Jitter",
            7 => "Lock",
            8 => "Unlock",
            9 => "MediaMap",
            _ => "unknown",
        };
        if payload.is_empty() {
            return format!("{name} ({kind})");
        }
        if let Ok(v) = rmp_serde::from_slice::<f64>(payload) {
            return format!("{name} ({kind}) {v}");
        }
        if let Ok(v) = rmp_serde::from_slice::<bool>(payload) {
            return format!("{name} ({kind}) {v}");
        }
        format!("{name} ({kind}) {} payload bytes", payload.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdp_request_is_msgpack_with_binary_data() {
        let description = r#"{"type":"offer","sdp":"v=0\r\n"}"#;
        let (frame, size) = sdp_request(7, description).expect("frame");
        let Message::Binary(bytes) = frame else {
            panic!("not binary");
        };
        assert_eq!(bytes.len(), size);
        // A fixmap of three entries, keys as strings.
        assert_eq!(bytes[0], 0x83);
        #[derive(serde::Deserialize)]
        struct Back {
            seq: i64,
            action: String,
            data: BackData,
        }
        #[derive(serde::Deserialize)]
        struct BackData {
            #[serde(with = "serde_bytes")]
            data: Vec<u8>,
        }
        let back: Back = rmp_serde::from_slice(&bytes).expect("decodes");
        assert_eq!(back.seq, 7);
        assert_eq!(back.action, "custom_com.mattermost.calls_sdp");
        let inflated = unzlib(&back.data.data, 1 << 20).expect("inflates");
        assert_eq!(inflated, description.as_bytes());
    }

    #[test]
    fn dc_messages_describe() {
        assert_eq!(dc::describe(&dc::encode(dc::PING)), "Ping (1)");
        assert_eq!(dc::describe(&[0xcc, 2]), "Pong (2)");
        let mut loss = vec![0xcc, 4u8];
        loss.extend(rmp_serde::to_vec(&0.25f64).expect("encodes"));
        assert_eq!(dc::describe(&loss), "LossRate (4) 0.25");
    }
}
