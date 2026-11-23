//! NDJSON framing checks (§3.3): compact UTF-8, one 0x0A object per line,
//! 16 MB cap, heartbeat ping shape.

use a2g_protocol::*;
use abusd::transport::MAX_LINE_LEN;
use tokio_util::codec::{Decoder, LinesCodec};

#[test]
fn max_line_cap_is_16mb() {
    assert_eq!(MAX_LINE_LEN, 16 * 1024 * 1024);
}

#[test]
fn compact_json_has_no_embedded_newline() {
    let req = RpcRequest::new("x", "a2g.session.ping", serde_json::json!({}));
    let line = serde_json::to_string(&req).unwrap();
    assert!(!line.contains('\n'));
    assert!(serde_json::from_str::<RpcRequest>(&line).is_ok());
}

#[test]
fn lines_codec_rejects_oversize_frame() {
    let mut codec = LinesCodec::new_with_max_length(16);
    let mut buf = bytes::BytesMut::from("{\"a\":1}0123456789ABCDEF\n".as_bytes());
    let err = codec
        .decode(&mut buf)
        .expect_err("must reject >16 byte line");
    assert!(!format!("{err}").is_empty());
    // Short lines still decode (fresh codec / fresh buffer).
    let mut codec2 = LinesCodec::new_with_max_length(16);
    let mut ok = bytes::BytesMut::from("{\"ok\":1}\n".as_bytes());
    let line = codec2.decode(&mut ok).unwrap().unwrap();
    assert_eq!(line, "{\"ok\":1}");
}

#[test]
fn ping_notification_shape() {
    let ping = RpcNotification::new("a2g.session.ping", serde_json::json!({}));
    let line = serde_json::to_string(&ping).unwrap();
    assert!(line.ends_with('}'));
    assert!(!line.contains('\n'));
}
