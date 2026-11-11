//! The loopback API address (ADR 0016): with an address configured, every Discord request
//! goes to it and to nothing else.
//!
//! The fake is a minimal HTTP/1.1 listener on `127.0.0.1:0`. It records what arrives and
//! answers `200 {}`. The token is fake. Assertion messages never include a header value
//! (a failed check reports which property failed, not what was sent).
//!
//! Run these with `cargo test --workspace`: creating the TLS clients needs the crypto
//! provider that the `teamctx` binary's `reqwest` enables, which a single-crate build lacks.

#![expect(clippy::expect_used, reason = "test helpers fail loudly")]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use teamctx_core::id::Snowflake;
use teamctx_discord::address::ApiAddress;
use teamctx_discord::gateway::{Gateway, GatewayEvent, TwilightGateway};
use teamctx_discord::http::{Read, TwilightRest};
use teamctx_discord::interactions::InteractionApi;
use teamctx_discord::interactions::payload::InteractionToken;
use teamctx_discord::secret::BotToken;
use teamctx_discord::sync::DiscordRest;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use twilight_model::http::interaction::{InteractionResponse, InteractionResponseType};

const FAKE_TOKEN: &str = "FAKE-bot-token.api-address-test.not-a-real-credential";
const GUILD: u64 = 1_100_000_000_000_000_001;
const APPLICATION: u64 = 1_100_000_000_000_000_011;
const INTERACTION: u64 = 1_100_000_000_000_000_021;

/// What the fake saw for one request.
#[derive(Debug, Clone)]
struct Seen {
    request_line: String,
    /// Whether an `Authorization: Bot <something>` header arrived.
    bot_authorization: bool,
}

type Log = Arc<Mutex<Vec<Seen>>>;

fn token() -> BotToken {
    BotToken::new(FAKE_TOKEN.to_owned()).expect("token")
}

fn snowflake(value: u64) -> Snowflake {
    Snowflake::new(value).expect("snowflake")
}

/// Reads one request head (and discards its body, if any).
fn read_request(stream: &TcpStream) -> Option<Seen> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).ok()?;
    let mut bot_authorization = false;
    let mut content_length = 0_usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "authorization" {
                bot_authorization = value.starts_with("Bot ") && value.len() > 4;
            } else if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0_u8; content_length];
    std::io::Read::read_exact(&mut reader, &mut body).ok()?;
    Some(Seen {
        request_line: request_line.trim_end().to_owned(),
        bot_authorization,
    })
}

/// Starts the fake API. It runs until the test process ends.
fn fake_api() -> (ApiAddress, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let log: Log = Log::default();
    let seen = Arc::clone(&log);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            if let Some(request) = read_request(&stream) {
                seen.lock().expect("lock").push(request);
            }
            let body = "{}";
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    let address = ApiAddress::new("127.0.0.1", port, false).expect("loopback address");
    (address, log)
}

fn only(log: &Log) -> Seen {
    let seen = log.lock().expect("lock");
    assert_eq!(seen.len(), 1, "exactly one request reached the fake API");
    seen[0].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn doctor_reads_go_to_the_configured_address() {
    let (address, log) = fake_api();
    let rest = TwilightRest::new(
        &token(),
        Handle::current(),
        CancellationToken::new(),
        Some(&address),
    )
    .expect("client");
    rest.read(Read::CurrentUser)
        .await
        .expect("the fake API answered");
    let seen = only(&log);
    assert_eq!(seen.request_line, "GET /api/v10/users/@me HTTP/1.1");
    assert!(
        seen.bot_authorization,
        "the request carried a Bot authorization header"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_reads_go_to_the_configured_address() {
    let (address, log) = fake_api();
    let rest = TwilightRest::new(
        &token(),
        Handle::current(),
        CancellationToken::new(),
        Some(&address),
    )
    .expect("client");
    // The sync calls block, so they run on a plain thread as in the host (not on a
    // `spawn_blocking` thread, which is still inside the runtime).
    thread::spawn(move || rest.guild_channels(snowflake(GUILD)))
        .join()
        .expect("join")
        .expect("the fake API answered");
    let seen = only(&log);
    assert_eq!(
        seen.request_line,
        format!("GET /api/v10/guilds/{GUILD}/channels HTTP/1.1")
    );
    assert!(seen.bot_authorization, "the request carried a Bot header");
}

#[tokio::test(flavor = "multi_thread")]
async fn interaction_calls_go_to_the_configured_address() {
    let (address, log) = fake_api();
    let rest = TwilightRest::new(
        &token(),
        Handle::current(),
        CancellationToken::new(),
        Some(&address),
    )
    .expect("client");
    rest.install_commands(snowflake(APPLICATION), snowflake(GUILD), &[])
        .await
        .expect("registered");
    let reply_token = InteractionToken::new("fake-interaction-token").expect("token");
    let response = InteractionResponse {
        kind: InteractionResponseType::DeferredChannelMessageWithSource,
        data: None,
    };
    rest.respond(
        snowflake(APPLICATION),
        snowflake(INTERACTION),
        &reply_token,
        &response,
    )
    .await
    .expect("answered");
    let lines: Vec<String> = log
        .lock()
        .expect("lock")
        .iter()
        .map(|seen| seen.request_line.clone())
        .collect();
    assert_eq!(lines.len(), 2, "both calls reached the fake API");
    assert_eq!(
        lines[0],
        format!("PUT /api/v10/applications/{APPLICATION}/guilds/{GUILD}/commands HTTP/1.1")
    );
    assert!(
        lines[1].starts_with(&format!("POST /api/v10/interactions/{INTERACTION}/"))
            && lines[1].ends_with("/callback HTTP/1.1"),
        "the answer went to the interaction callback route"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gateway_connects_to_the_configured_address() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let address = ApiAddress::new("127.0.0.1", port, false).expect("loopback address");
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream);
            let mut request_line = String::new();
            let _ = reader.read_line(&mut request_line);
            let _ = sender.send(request_line.trim_end().to_owned());
            // Dropping the stream ends the handshake: the shard reports a failed receive.
        }
    });
    let mut gateway = TwilightGateway::new(&token(), Some(&address)).expect("shard");
    let event = tokio::time::timeout(Duration::from_secs(10), gateway.next_event())
        .await
        .expect("the shard tried to connect");
    assert_eq!(event, Some(GatewayEvent::ReceiveFailed));
    let request_line = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("the shard connected to the configured address");
    assert!(
        request_line.starts_with("GET /?v=10&encoding=json"),
        "the gateway handshake started at the root path"
    );
}
