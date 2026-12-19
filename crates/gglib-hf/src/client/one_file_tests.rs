//! One file by its path: a head read with a `Range`, through the port and on
//! the wire.

use std::io::Write;
use std::net::TcpListener;
use std::thread::JoinHandle;

use gglib_core::ports::huggingface::HfClientPort;

use crate::client::DefaultHfClient;
use crate::client::tests::test_config;
use crate::config::HfClientConfig;
use crate::http::testing::{Asked, FakeBackend};

use super::*;

/// Not a token of any account.
const FAKE_TOKEN: &str = "hf_fake_token_for_a_head";

/// A request as a Hub on the loopback read it: its head.
struct Served {
    head: String,
}

/// A Hub that answers its one request with `status` and `body`, and hands
/// back that request.
fn hub(status: &'static str, body: Vec<u8>) -> (String, JoinHandle<Served>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let base_url = format!("http://{}/api/models", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        // The whole request is read before the answer is written: a peer
        // that answers and closes on unread bytes resets the connection.
        let (request, mut stream) =
            gglib_test_http::blocking::accept(&listener).expect("a request");
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/octet-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(answer.as_bytes()).expect("the answer");
        // The client may stop reading once it holds what it asked for.
        let _ = stream.write_all(&body);
        Served { head: request.head }
    });
    (base_url, served)
}

/// A client of the Hub at `base_url`, holding a token.
fn client(base_url: String) -> DefaultHfClient {
    DefaultHfClient::new(&HfClientConfig {
        base_url,
        max_retries: 0,
        ..HfClientConfig::new().with_optional_token(Some(FAKE_TOKEN.to_owned()))
    })
}

/// The commit each file is read at.
const AT: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// The value of the request's `name` header, when it has one.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// A head is asked for with a `Range` of exactly its length, at the file's
/// resolve address at the revision asked, as the client's account.
#[tokio::test]
async fn a_head_is_asked_for_with_a_range_of_its_length() {
    let (base_url, served) = hub("206 Partial Content", vec![7; 16]);

    let head = HfClientPort::read_head(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        16,
    )
    .await
    .expect("a head");

    assert_eq!(head, vec![7; 16]);
    let asked = served.join().unwrap().head;
    let at = format!("GET /leejet/FLUX.1-schnell-gguf/resolve/{AT}/flux1-schnell-q8_0.gguf ");
    assert!(asked.starts_with(&at), "{asked}");
    assert_eq!(header(&asked, "range"), Some("bytes=0-15"));
    assert_eq!(
        header(&asked, "authorization"),
        Some(format!("Bearer {FAKE_TOKEN}").as_str())
    );
}

/// A server that ignores the `Range` and sends the whole file is read no
/// further than the head asked for.
#[tokio::test]
async fn a_server_that_sends_the_whole_file_is_cut_at_the_head() {
    let whole: Vec<u8> = (0..=255).collect();
    let (base_url, served) = hub("200 OK", whole.clone());

    let head = HfClientPort::read_head(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        10,
    )
    .await
    .expect("a head");

    assert_eq!(head, whole[..10]);
    served.join().unwrap();
}

/// A head read further asks for the bytes after it alone.
#[tokio::test]
async fn a_range_is_asked_for_from_its_start() {
    let (base_url, served) = hub("206 Partial Content", vec![9; 8]);

    let more = HfClientPort::read_range(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        16,
        8,
    )
    .await
    .expect("the range");

    assert_eq!(more, vec![9; 8]);
    let asked = served.join().unwrap().head;
    assert_eq!(header(&asked, "range"), Some("bytes=16-23"));
}

/// A range that starts where the file ends, read on from a head that held
/// all of it, is answered 416: that is the end of the file, read as nothing.
#[tokio::test]
async fn a_range_past_the_end_of_the_file_is_empty() {
    let (base_url, served) = hub("416 Range Not Satisfiable", Vec::new());

    let more = HfClientPort::read_range(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        1 << 20,
        7 << 20,
    )
    .await
    .expect("the end of the file");

    assert!(more.is_empty(), "{more:?}");
    served.join().unwrap();
}

/// A 416 to a range from the file's start is not the end of a file read on
/// from a head: it stays an error.
#[tokio::test]
async fn a_range_from_the_start_answered_416_is_an_error() {
    let (base_url, served) = hub("416 Range Not Satisfiable", Vec::new());

    let refused = HfClientPort::read_range(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        0,
        8,
    )
    .await;

    assert!(refused.is_err(), "{refused:?}");
    served.join().unwrap();
}

/// A server that ignores the `Range` and sends the whole file has the bytes
/// before the range skipped.
#[tokio::test]
async fn a_server_that_sends_the_whole_file_is_read_from_the_range() {
    let whole: Vec<u8> = (0..=255).collect();
    let (base_url, served) = hub("200 OK", whole.clone());

    let more = HfClientPort::read_range(
        &client(base_url),
        "leejet/FLUX.1-schnell-gguf",
        "flux1-schnell-q8_0.gguf",
        AT,
        100,
        10,
    )
    .await
    .expect("the range");

    assert_eq!(more, whole[100..110]);
    served.join().unwrap();
}

/// A head is read from the resolve address for the length asked, and a file
/// shorter than that answers all of itself.
#[tokio::test]
async fn a_short_file_answers_all_of_itself() {
    let backend = FakeBackend::new().with_body(&format!("resolve/{AT}"), b"GGUF");
    let client = HfClient::with_backend(test_config(), backend);
    let repo = HfRepoRef::new("leejet", "FLUX.1-schnell-gguf");

    let head = client
        .read_head(&repo, "flux1-schnell-q8_0.gguf", AT, 1 << 20)
        .await
        .unwrap();

    assert_eq!(head, b"GGUF");
    assert_eq!(
        client.backend.asked(),
        [Asked::Head(
            format!(
                "https://huggingface.co/leejet/FLUX.1-schnell-gguf/resolve/{AT}/flux1-schnell-q8_0.gguf"
            ),
            1 << 20
        )]
    );
}

/// A client pointed at another Hub reads a file's head from the address it
/// gives a download of that file: both at that Hub's own root.
#[tokio::test]
async fn a_head_and_a_download_are_asked_at_the_configured_hub() {
    let backend = FakeBackend::new().with_body("resolve/main", b"GGUF");
    let config = crate::models::HfConfig {
        base_url: url::Url::parse("http://127.0.0.1:9/api/models").unwrap(),
        ..test_config()
    };
    let client = HfClient::with_backend(config, backend);

    HfClientPort::read_head(&client, "leejet/FLUX.1-schnell-gguf", "m.gguf", "main", 4)
        .await
        .unwrap();
    let download = HfClientPort::file_url(&client, "leejet/FLUX.1-schnell-gguf", "m.gguf", "main");

    let at = "http://127.0.0.1:9/leejet/FLUX.1-schnell-gguf/resolve/main/m.gguf";
    assert_eq!(download, at);
    assert_eq!(client.backend.asked(), [Asked::Head(at.to_owned(), 4)]);
}

/// A repository's `generation_config.json` is asked for at the revision
/// named, and one it does not publish there is none.
#[tokio::test]
async fn a_generation_config_is_asked_for_at_its_revision() {
    let backend = FakeBackend::new().with_status("generation_config.json", 404);
    let client = HfClient::with_backend(test_config(), backend);

    let config = HfClientPort::fetch_generation_config(&client, "o/r", AT)
        .await
        .unwrap();

    assert_eq!(config, None);
    assert_eq!(
        client.backend.got(),
        [format!(
            "https://huggingface.co/o/r/resolve/{AT}/generation_config.json"
        )]
    );
}
