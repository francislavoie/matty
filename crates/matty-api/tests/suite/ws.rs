//! The WebSocket client against a scripted mock server: authentication,
//! `hello`, events, request replies by `seq`, pings and closes.

// The handshake callback's signature is tungstenite's, with its large error type.
#![allow(clippy::result_large_err)]

use std::future::Future;

use futures_util::{SinkExt, StreamExt};
use matty_api::{
    ApiError, Client,
    ws::{ClientDialer, Dialer as _, DisconnectReason, WsConfig, WsConnection, WsMessage},
};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        protocol::{CloseFrame, frame::coding::CloseCode},
    },
};

const TOKEN: &str = "secret-session-token-123";

type Server = WebSocketStream<TcpStream>;

/// Starts a server that accepts one WebSocket on `/api/v4/websocket` and
/// runs `script` on it. Returns a client for it.
async fn mock<F, Fut>(script: F) -> (Client, tokio::task::JoinHandle<()>)
where
    F: FnOnce(Server) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let callback = |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                        response| {
            assert_eq!(request.uri().path(), "/api/v4/websocket");
            assert_eq!(
                request.headers()["Authorization"],
                format!("Bearer {TOKEN}").as_str(),
                "the upgrade is authenticated, which resuming needs"
            );
            Ok(response)
        };
        let socket = tokio_tungstenite::accept_hdr_async(stream, callback)
            .await
            .unwrap();
        script(socket).await;
    });
    let client = Client::new(format!("http://{addr}"))
        .unwrap()
        .with_token(TOKEN);
    (client, task)
}

async fn recv_json(socket: &mut Server) -> Value {
    loop {
        match socket.next().await.unwrap().unwrap() {
            Message::Text(text) => return serde_json::from_str(text.as_str()).unwrap(),
            Message::Pong(_) => {}
            other => panic!("expected text, got {other:?}"),
        }
    }
}

async fn send_json(socket: &mut Server, value: Value) {
    socket.send(Message::text(value.to_string())).await.unwrap();
}

/// Checks the challenge, accepts it and sends `hello`.
async fn handshake(socket: &mut Server) {
    let challenge = recv_json(socket).await;
    assert_eq!(
        challenge,
        json!({"seq": 1, "action": "authentication_challenge", "data": {"token": TOKEN}})
    );
    send_json(socket, json!({"status": "OK", "seq_reply": 1})).await;
    send_json(
        socket,
        json!({
            "event": "hello",
            "data": {"connection_id": "conn-1", "server_version": "10.5.14"},
            "broadcast": {"omit_users": null, "user_id": "u1", "channel_id": "", "team_id": ""},
            "seq": 0
        }),
    )
    .await;
}

#[tokio::test]
async fn connects_by_name_as_well_as_by_address() {
    let (client, _server) = mock(|mut socket| async move { handshake(&mut socket).await }).await;
    let named = client.base_url().as_str().replace("127.0.0.1", "localhost");
    let client = Client::new(named).unwrap().with_token(TOKEN);
    // `localhost` may be `::1` first, where nothing listens.
    WsConnection::connect(&client).await.unwrap();
}

async fn next_message(rx: &mut tokio::sync::mpsc::UnboundedReceiver<WsMessage>) -> WsMessage {
    tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
        .await
        .expect("a message within 5s")
        .expect("the channel is open")
}

#[tokio::test]
async fn authenticates_receives_hello_and_events() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        send_json(
            &mut socket,
            json!({
                "event": "posted",
                "data": {"channel_type": "O", "post": "{\"id\":\"p1\",\"message\":\"hi\"}"},
                "broadcast": {"omit_users": null, "user_id": "", "channel_id": "c1", "team_id": ""},
                "seq": 1
            }),
        )
        .await;
        // Hold the socket open until the client closes it.
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;

    let (connection, mut events) = WsConnection::connect(&client).await.unwrap();
    assert_eq!(connection.hello().connection_id, "conn-1");

    let WsMessage::Event(event) = next_message(&mut events).await else {
        panic!("expected an event");
    };
    assert_eq!(event.event, "posted");
    assert_eq!(event.seq, 1);
    assert_eq!(event.broadcast.channel_id, "c1");
    assert!(event.data["post"].is_string());

    connection.close();
    assert_eq!(
        next_message(&mut events).await,
        WsMessage::Disconnected {
            reason: DisconnectReason::ClientClosed
        }
    );
    server.await.unwrap();
}

#[tokio::test]
async fn replies_are_matched_to_requests_by_seq() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        let typing = recv_json(&mut socket).await;
        assert_eq!(typing["action"], "user_typing");
        assert_eq!(typing["data"], json!({"channel_id": "c1", "parent_id": "r1"}));
        let statuses = recv_json(&mut socket).await;
        assert_eq!(statuses["action"], "get_statuses_by_ids");
        assert_eq!(statuses["data"], json!({"user_ids": ["u1", "u2"]}));
        let (typing_seq, statuses_seq) = (typing["seq"].clone(), statuses["seq"].clone());
        assert_eq!(typing_seq, 2, "requests count up from 2 after the challenge");
        // A stray reply, then the two answers in reverse order.
        send_json(&mut socket, json!({"status": "OK", "seq_reply": 99})).await;
        send_json(
            &mut socket,
            json!({"status": "OK", "seq_reply": statuses_seq, "data": {"u1": "online", "u2": "away"}}),
        )
        .await;
        send_json(&mut socket, json!({"status": "OK", "seq_reply": typing_seq})).await;
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;

    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    let (typing, statuses) = tokio::join!(
        connection.user_typing("c1", "r1"),
        connection.get_statuses_by_ids(&["u1", "u2"]),
    );
    let (typing, statuses) = (typing.unwrap(), statuses.unwrap());
    assert!(typing.is_ok());
    assert_eq!(typing.seq_reply, 2);
    assert_eq!(statuses.seq_reply, 3);
    assert_eq!(statuses.data.unwrap()["u2"], "away");
    drop(connection);
    server.await.unwrap();
}

/// Activity goes out as the official web app sends it from the desktop
/// app's idle monitor: never `manual`, so a status the user picked stays.
#[tokio::test]
async fn activity_is_reported_as_automatic() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        for active in [true, false] {
            let request = recv_json(&mut socket).await;
            assert_eq!(request["action"], "user_update_active_status");
            assert_eq!(
                request["data"],
                json!({"user_is_active": active, "manual": false})
            );
            send_json(
                &mut socket,
                json!({"status": "OK", "seq_reply": request["seq"]}),
            )
            .await;
        }
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;

    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    assert!(connection.update_active_status(true).await.unwrap().is_ok());
    assert!(
        connection
            .update_active_status(false)
            .await
            .unwrap()
            .is_ok()
    );
    drop(connection);
    server.await.unwrap();
}

#[tokio::test]
async fn a_rejected_token_fails_connect() {
    let (client, server) = mock(|mut socket| async move {
        recv_json(&mut socket).await;
        send_json(
            &mut socket,
            json!({
                "status": "FAIL",
                "seq_reply": 1,
                "error": {"id": "api.web_socket_router.not_authenticated.app_error", "message": "Not authenticated"}
            }),
        )
        .await;
        let _ = socket.close(None).await;
    })
    .await;
    let error = WsConnection::connect(&client).await.unwrap_err();
    assert_eq!(
        error,
        ApiError::Server {
            status: 401,
            id: "api.web_socket_router.not_authenticated.app_error".into(),
            message: "Not authenticated".into(),
            request_id: None,
        }
    );
    server.await.unwrap();
}

/// A close before `hello`, as a restarting server sends, says nothing about
/// the token.
#[tokio::test]
async fn a_close_before_hello_is_a_network_error() {
    let (client, server) = mock(|mut socket| async move {
        recv_json(&mut socket).await;
        close_restarting(&mut socket).await;
    })
    .await;
    let error = WsConnection::connect(&client).await.unwrap_err();
    assert!(matches!(error, ApiError::Network(_)), "{error:?}");
    server.await.unwrap();
}

async fn close_restarting(socket: &mut Server) {
    let _ = socket
        .close(Some(CloseFrame {
            code: CloseCode::Restart,
            reason: "service restart".into(),
        }))
        .await;
}

/// Dials a server whose socket ends with `script` and whose `users/me`
/// then answers `status`.
async fn dial_then_me<F, Fut>(script: F, status: &'static str) -> ApiError
where
    F: FnOnce(Server) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        script(tokio_tungstenite::accept_async(stream).await.unwrap()).await;
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let read = stream.read(&mut request).await.unwrap();
        assert!(request[..read].starts_with(b"GET /api/v4/users/me "));
        let body = r#"{"id": "me", "username": "me"}"#;
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(answer.as_bytes()).await.unwrap();
    });
    let client = Client::new(format!("http://{addr}"))
        .unwrap()
        .with_token(TOKEN);
    let dialer = ClientDialer {
        client,
        config: WsConfig::default(),
    };
    let error = dialer.dial(None).await.map(|_| ()).unwrap_err();
    server.await.unwrap();
    error
}

async fn refuse_token(mut socket: Server) {
    recv_json(&mut socket).await;
    send_json(
        &mut socket,
        json!({"status": "FAIL", "seq_reply": 1, "error": {"id": "x", "message": "no"}}),
    )
    .await;
}

/// The socket alone never ends a session: `users/me` has to refuse it too.
#[tokio::test]
async fn a_refused_socket_is_checked_against_users_me() {
    let close = |mut socket: Server| async move {
        recv_json(&mut socket).await;
        close_restarting(&mut socket).await;
    };
    let ok = "200 OK";
    for error in [
        dial_then_me(refuse_token, ok).await,
        dial_then_me(close, ok).await,
        dial_then_me(refuse_token, "503 Service Unavailable").await,
    ] {
        assert!(matches!(error, ApiError::Network(_)), "{error:?}");
    }
    let refused = "401 Unauthorized";
    for error in [
        dial_then_me(refuse_token, refused).await,
        dial_then_me(close, refused).await,
    ] {
        assert!(
            matches!(error, ApiError::Server { status: 401, .. }),
            "{error:?}"
        );
    }
}

/// A proxy in front of the server reads its secret off the upgrade. Without
/// it, that is what the error says, and the session is not in doubt.
#[tokio::test]
async fn the_upgrade_carries_the_preauth_secret() {
    use tokio_tungstenite::tungstenite::{
        handshake::server::{ErrorResponse, Request, Response},
        http::{HeaderValue, StatusCode},
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let proxy = tokio::spawn(async move {
        for _ in 0..2 {
            let (stream, _) = listener.accept().await.unwrap();
            let check = |request: &Request, response: Response| {
                let secret = request.headers().get("x-mattermost-preauth-secret");
                if secret.is_some_and(|secret| secret == "open sesame") {
                    return Ok(response);
                }
                let mut refusal = ErrorResponse::new(None);
                *refusal.status_mut() = StatusCode::FORBIDDEN;
                let reason = HeaderValue::from_static("pre-auth");
                refusal.headers_mut().insert("X-Reject-Reason", reason);
                Err(refusal)
            };
            if let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, check).await {
                handshake(&mut socket).await;
            }
        }
    });
    let client = Client::new(format!("http://{addr}"))
        .unwrap()
        .with_token(TOKEN);
    let dial = |client: Client| ClientDialer {
        client,
        config: WsConfig::default(),
    };
    let refused = dial(client.clone()).dial(None).await.map(drop);
    assert_eq!(refused.unwrap_err(), ApiError::PreauthRequired);
    let client = client.with_preauth_secret("open sesame");
    dial(client).dial(None).await.unwrap();
    proxy.await.unwrap();
}

#[tokio::test]
async fn no_token_no_connection() {
    let client = Client::new("http://127.0.0.1:9").unwrap();
    // Refused for the missing token, not because nothing listens there.
    let refused = WsConnection::connect(&client).await.unwrap_err();
    assert!(matches!(refused, ApiError::InvalidUrl(_)), "{refused:?}");
}

#[tokio::test]
async fn server_pings_are_answered_and_closes_reported() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        socket
            .send(Message::Ping(b"are you there".to_vec().into()))
            .await
            .unwrap();
        // The pong and the client's request can arrive in either order.
        let (mut ponged, mut requested) = (false, false);
        while !(ponged && requested) {
            match socket.next().await.unwrap().unwrap() {
                Message::Pong(payload) => {
                    assert_eq!(&payload[..], b"are you there");
                    ponged = true;
                }
                Message::Text(_) => requested = true,
                other => panic!("unexpected {other:?}"),
            }
        }
        // Close without answering the request.
        socket
            .close(Some(CloseFrame {
                code: CloseCode::Away,
                reason: "server restarting".into(),
            }))
            .await
            .unwrap();
    })
    .await;

    let (connection, mut events) = WsConnection::connect(&client).await.unwrap();
    let pending = connection.user_typing("c1", "").await;
    assert_eq!(
        pending.unwrap_err(),
        ApiError::Network("the WebSocket is closed".into())
    );
    assert_eq!(
        next_message(&mut events).await,
        WsMessage::Disconnected {
            reason: DisconnectReason::Closed {
                code: 1001,
                reason: "server restarting".into()
            }
        }
    );
    server.await.unwrap();
}

#[tokio::test]
async fn debug_output_never_shows_the_token() {
    let (client, _server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;
    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    let debug = format!("{connection:?}");
    assert!(debug.contains("conn-1") && !debug.contains(TOKEN));
}

#[tokio::test]
async fn wss_uses_the_same_tls_checks_as_https() {
    let port = super::http_core::self_signed_server().await;
    let client = Client::new(format!("https://localhost:{port}"))
        .unwrap()
        .with_token(TOKEN);
    let error = WsConnection::connect(&client).await.unwrap_err();
    let ApiError::Tls(message) = &error else {
        panic!("expected a TLS error, got {error:?}");
    };
    assert!(message.contains("certificate"), "{message}");
}

#[tokio::test]
async fn large_status_refresh_stays_below_the_mattermost_read_limit() {
    let ids: Vec<_> = (0..501).map(|i| format!("{i:026}")).collect();
    let expected = ids.clone();
    let (client, server) = mock(move |mut socket| async move {
        handshake(&mut socket).await;
        for chunk in expected.chunks(100) {
            let frame = socket.next().await.unwrap().unwrap();
            if frame.len() > 8192 {
                socket
                    .close(Some(CloseFrame {
                        code: CloseCode::Size,
                        reason: "too large".into(),
                    }))
                    .await
                    .unwrap();
                panic!("{} bytes exceeds Mattermost's 8192-byte limit", frame.len());
            }
            let request: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            assert_eq!(request["action"], "get_statuses_by_ids");
            assert_eq!(request["data"]["user_ids"], json!(chunk));
            let data: serde_json::Map<_, _> = chunk
                .iter()
                .map(|id| (id.clone(), json!("online")))
                .collect();
            send_json(
                &mut socket,
                json!({"status": "OK", "seq_reply": request["seq"], "data": data}),
            )
            .await;
        }
    })
    .await;
    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    let refs: Vec<_> = ids.iter().map(String::as_str).collect();
    let result = connection.get_statuses_by_ids(&refs).await;
    server.await.unwrap();
    let data = result.unwrap().data.unwrap();
    assert_eq!(data.as_object().unwrap().len(), ids.len());
    for id in ids {
        assert_eq!(data[&id], "online");
    }
}

#[tokio::test]
async fn a_refused_status_batch_stops_the_refresh() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        for status in ["OK", "FAIL"] {
            let request = recv_json(&mut socket).await;
            send_json(
                &mut socket,
                json!({"status": status, "seq_reply": request["seq"]}),
            )
            .await;
        }
        assert!(socket.next().await.unwrap().unwrap().is_close());
    })
    .await;
    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    let reply = connection.get_statuses_by_ids(&["u"; 201]).await.unwrap();
    assert!(!reply.is_ok());
    assert_eq!(reply.seq_reply, 3);
    connection.close();
    server.await.unwrap();
}

/// Bytes go in a msgpack binary frame, checked byte for byte since the
/// server decodes them by these names and types.
#[tokio::test]
async fn bytes_go_as_msgpack_in_a_binary_frame() {
    let (client, server) = mock(|mut socket| async move {
        handshake(&mut socket).await;
        let Message::Binary(frame) = socket.next().await.unwrap().unwrap() else {
            panic!("expected a binary frame");
        };
        let mut expected = vec![0x83];
        expected.extend(b"\xd9\x03seq\xd3\0\0\0\0\0\0\0\x02");
        expected.extend(b"\xd9\x06action\xd9\x08calls_xy");
        expected.extend(b"\xd9\x04data\x81\xd9\x04data\xc6\0\0\0\x03\x01\x02\xff");
        assert_eq!(frame.as_ref(), expected);
    })
    .await;

    let (connection, _events) = WsConnection::connect(&client).await.unwrap();
    connection
        .queue_bytes("calls_xy", vec![1, 2, 0xff])
        .unwrap();
    let too_big = connection.queue_bytes("calls_xy", vec![0; 8192]);
    assert!(
        matches!(too_big, Err(ApiError::Decode(_))),
        "the server would close the connection over it"
    );
    server.await.unwrap();
}
