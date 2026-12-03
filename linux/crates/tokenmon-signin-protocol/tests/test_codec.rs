//! Line codec: round trips, framing limits and secret handling.

use std::io::Cursor;

use tokenmon_signin_protocol::{
    Button, CodecError, CookieItem, HelperMsg, HostMsg, Line, LoadStage, MAX_LINE_BYTES, View,
    decode, encode, read_line,
};

fn cookie(value: &str) -> CookieItem {
    CookieItem {
        name: "sid".into(),
        value: value.into(),
        domain: ".example.com".into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        expires_unix: None,
    }
}

/// Every helper message survives encode then decode and is a single line.
#[test]
fn helper_messages_round_trip_on_one_line() {
    let msgs = vec![
        HelperMsg::Ready,
        HelperMsg::NavRequest {
            id: 7,
            url: "https://a.test/x".into(),
            main_frame: false,
        },
        HelperMsg::Navigated {
            view: View::Popup,
            url: "https://a.test/".into(),
            stage: LoadStage::Finished,
        },
        HelperMsg::Snapshot {
            can_go_back: true,
            can_go_forward: false,
            loading: true,
            url: None,
        },
        HelperMsg::PopupOpened,
        HelperMsg::PopupClosed,
        HelperMsg::Click {
            button: Button::Finish,
        },
        HelperMsg::Cookies {
            items: vec![cookie("v")],
        },
        HelperMsg::Closed,
    ];
    for m in msgs {
        let line = encode(&m);
        assert!(!line.contains('\n'));
        assert_eq!(decode::<HelperMsg>(&line).expect("decodes"), m);
    }
}

/// The wire names are stable snake_case tags other processes can rely on.
#[test]
fn wire_format_uses_snake_case_type_tags() {
    assert_eq!(encode(&HostMsg::ReadCookies), r#"{"type":"read_cookies"}"#);
    assert_eq!(
        encode(&HostMsg::NavDecision { id: 3, allow: true }),
        r#"{"type":"nav_decision","id":3,"allow":true}"#
    );
    assert_eq!(
        encode(&HelperMsg::Click {
            button: Button::ClosePopup
        }),
        r#"{"type":"click","button":"close_popup"}"#
    );
}

/// A cookie without an expiry decodes as a session cookie.
#[test]
fn cookie_expiry_is_optional() {
    let m: HelperMsg = decode(
        r#"{"type":"cookies","items":[{"name":"a","value":"b","domain":"d","path":"/","secure":true,"http_only":true}]}"#,
    )
    .expect("decodes");
    let HelperMsg::Cookies { items } = m else {
        panic!("cookies")
    };
    assert_eq!(items[0].expires_unix, None);
    assert!(items[0].http_only);
}

/// Debug output of a cookie never shows its value.
#[test]
fn cookie_debug_redacts_the_value() {
    let c = cookie("super-secret-token");
    assert!(!format!("{c:?}").contains("super-secret-token"));
    let m = HelperMsg::Cookies { items: vec![c] };
    assert!(!format!("{m:?}").contains("super-secret-token"));
}

/// A decode failure reports a position only, never a quoted cookie value.
#[test]
fn decode_errors_never_quote_the_input() {
    let err = decode::<HelperMsg>(
        r#"{"type":"cookies","items":[{"name":"a","value":"hunter2","domain":1}]}"#,
    )
    .expect_err("bad domain type");
    assert!(matches!(err, CodecError::Malformed { .. }));
    assert!(!err.to_string().contains("hunter2"));
    assert!(!format!("{err:?}").contains("hunter2"));
}

/// Unknown message types are rejected rather than guessed.
#[test]
fn unknown_type_is_rejected() {
    assert!(decode::<HelperMsg>(r#"{"type":"launch_missiles"}"#).is_err());
}

/// Lines are split at newlines, CRLF is tolerated and EOF is reported.
#[test]
fn read_line_splits_and_reports_eof() {
    let mut r = Cursor::new(b"one\r\ntwo\nlast".to_vec());
    assert_eq!(
        read_line(&mut r).expect("io").expect("ok"),
        Line::Text("one".into())
    );
    assert_eq!(
        read_line(&mut r).expect("io").expect("ok"),
        Line::Text("two".into())
    );
    assert_eq!(
        read_line(&mut r).expect("io").expect("ok"),
        Line::Text("last".into())
    );
    assert_eq!(read_line(&mut r).expect("io").expect("ok"), Line::Eof);
}

/// An oversized line is rejected and the next line is still readable.
#[test]
fn oversized_line_is_rejected_and_stream_resyncs() {
    let mut data = vec![b'x'; MAX_LINE_BYTES + 10];
    data.push(b'\n');
    data.extend_from_slice(b"ok\n");
    let mut r = Cursor::new(data);
    assert_eq!(read_line(&mut r).expect("io"), Err(CodecError::TooLong));
    assert_eq!(
        read_line(&mut r).expect("io").expect("ok"),
        Line::Text("ok".into())
    );
}

/// Invalid UTF-8 is an error, not a panic or a lossy guess.
#[test]
fn invalid_utf8_is_rejected() {
    let mut r = Cursor::new(vec![0xff, 0xfe, b'\n']);
    assert_eq!(read_line(&mut r).expect("io"), Err(CodecError::NotUtf8));
}
