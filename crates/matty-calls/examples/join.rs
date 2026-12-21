//! Joins a call on the development server and says what happens, for trying
//! the engine without the app (docs/calls.md):
//!
//! ```text
//! cargo run -p matty-calls --features webrtc --example join -- \
//!     --login ada --channel <channel id> --seconds 30
//! ```
//!
//! It sends a test tone and plays nothing, so it opens no sound device. Mute
//! switches at a third and two thirds of the time. `--cut 10 --cut-for 3`
//! takes the server away 10 seconds in, for 3 seconds. `--devices` lists
//! this computer's devices instead.

#![allow(clippy::print_stdout, clippy::expect_used, clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use matty_api::{Client, Credentials};
use matty_calls::{Audio, Options, Update};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::watch,
    time::sleep,
};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .init();
    let mut arguments = std::env::args().skip(1);
    let mut given = HashMap::new();
    while let Some(name) = arguments.next() {
        if name == "--devices" {
            println!("{:#?}", matty_calls::devices());
            return;
        }
        given.insert(name, arguments.next().expect("a value"));
    }
    let text = |name: &str, default: &str| {
        given
            .get(name)
            .map_or_else(|| default.to_owned(), Clone::clone)
    };
    let number = |name: &str, default: u64| {
        given
            .get(name)
            .map_or(default, |value| value.parse().expect("a number"))
    };

    let server = text("--server", "127.0.0.1:18065");
    assert!(server.starts_with("127.0.0.1:"), "development server only");
    let (reachable, network) = watch::channel(true);
    let proxy = proxy(server, network).await;
    let client = Client::new(format!("http://{proxy}")).expect("a server");
    let client = client
        .login(&Credentials {
            login_id: text("--login", "ada"),
            password: text("--password", "Password1!"),
            ..Credentials::default()
        })
        .await
        .expect("signed in")
        .client;

    let began = Instant::now();
    let seconds = number("--seconds", 30);
    let (call, updates) = matty_calls::start(Options {
        client,
        channel_id: text("--channel", ""),
        call_id: None,
        thread_id: String::new(),
        muted: false,
        audio: Audio::Synthetic,
    });
    let printing = async {
        while let Ok(update) = updates.recv().await {
            let at = began.elapsed().as_secs_f32();
            match update {
                Update::Call(call) => {
                    let people: Vec<String> = call
                        .participants
                        .iter()
                        .map(|person| {
                            format!(
                                "{}{}{}{}",
                                &person.user_id[..4],
                                if person.here { "(me)" } else { "" },
                                if person.muted { " muted" } else { "" },
                                if person.talking { " TALKING" } else { "" },
                            )
                        })
                        .collect();
                    println!("{at:6.2} {:?} {:?} {people:?}", call.phase, call.microphone);
                }
                Update::TalkingMuted => println!("{at:6.2} talking while muted"),
                Update::Ended(end) => println!("{at:6.2} ended: {end:?}"),
            }
        }
    };
    let acting = async {
        let third = Duration::from_secs(seconds) / 3;
        sleep(third).await;
        call.set_muted(true);
        sleep(third).await;
        call.set_muted(false);
        sleep(third).await;
        call.leave();
    };
    let cutting = async {
        if let Some(at) = given.get("--cut") {
            sleep(Duration::from_secs(at.parse().expect("a number"))).await;
            println!("{:6.2} the server is away", began.elapsed().as_secs_f32());
            reachable.send_replace(false);
            sleep(Duration::from_secs(number("--cut-for", 3))).await;
            println!("{:6.2} the server is back", began.elapsed().as_secs_f32());
            reachable.send_replace(true);
        }
    };
    tokio::join!(printing, acting, cutting);
}

/// Stands between the call and the server, whose connections it cuts and
/// refuses while `network` is false. The audio does not go through it.
async fn proxy(server: String, network: watch::Receiver<bool>) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("an address");
    let server: Arc<str> = server.into();
    tokio::spawn(async move {
        while let Ok((mut inside, _)) = listener.accept().await {
            let (server, mut network) = (server.clone(), network.clone());
            tokio::spawn(async move {
                if !*network.borrow() {
                    return;
                }
                let Ok(mut outside) = TcpStream::connect(&*server).await else {
                    return;
                };
                tokio::select! {
                    _ = copy_bidirectional(&mut inside, &mut outside) => {}
                    _ = network.wait_for(|up| !up) => {}
                }
            });
        }
    });
    address
}
