//! What goes over the network: an extension's questions to the servers it may talk to, and an extension from GitHub.

use crate::Error;
use crate::wire::Fetch;
use glint_core::host::async_runtime::block_on;
use reqwest::header::{HeaderName, HeaderValue, LOCATION};
use reqwest::{Client, Method, Url, redirect};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often an answer may send on to another address.
const MOST_HOPS: usize = 5;
/// How long nothing may come.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often the person's Stop is looked at.
const LOOKS: Duration = Duration::from_millis(100);

/// What a server answered.
#[derive(Debug)]
pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

/// The address in `url`, if it is one of a server among `hosts`, over an encrypted connection.
///
/// # Errors
///
/// When it is another one.
pub(crate) fn allowed(url: &str, hosts: &BTreeSet<String>) -> Result<Url, String> {
    let address = Url::parse(url).map_err(|_| ["not an address: ", url].concat())?;
    let host = address.host_str().unwrap_or("");
    let plain = address.username().is_empty() && address.password().is_none() && address.port().is_none();
    if address.scheme() == "https" && plain && hosts.contains(host) {
        Ok(address)
    } else {
        Err(["not allowed to connect: ", url].concat())
    }
}

/// Asks, and follows an answer that sends on, as long as it stays with `hosts`.
///
/// # Errors
///
/// When the address isn't allowed, nothing answers, the answer is larger than `most`, or `stop` is set.
pub(crate) fn ask(
    what: &Fetch,
    body: Vec<u8>,
    hosts: &BTreeSet<String>,
    most: usize,
    stop: &AtomicBool,
) -> Result<Response, Error> {
    let address = allowed(&what.url, hosts).map_err(Error::Network)?;
    glint_core::tools::install_tls_provider();
    let client = Client::builder()
        .user_agent(concat!("GFiles/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(PATIENCE)
        .read_timeout(PATIENCE)
        // Each address is looked at first.
        .redirect(redirect::Policy::none())
        .build()
        .map_err(|error| failed(&error))?;
    block_on(async {
        let asked = answer(&client, what, address, body, hosts, most);
        let mut asked = std::pin::pin!(asked);
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(Error::Cancelled);
            }
            if let Ok(answer) = tokio::time::timeout(LOOKS, asked.as_mut()).await {
                return answer;
            }
        }
    })
}

///
/// # Errors
///
/// When an address isn't allowed, nothing answers, or the answer is larger than `most`.
async fn answer(
    client: &Client,
    what: &Fetch,
    mut address: Url,
    body: Vec<u8>,
    hosts: &BTreeSet<String>,
    most: usize,
) -> Result<Response, Error> {
    let network = |why: &str| Error::Network(why.to_owned());
    let method = Method::from_bytes(what.method.as_bytes()).map_err(|_| network("not a method"))?;
    for _ in 0..=MOST_HOPS {
        let mut request = client.request(method.clone(), address.clone());
        for (name, value) in &what.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| network("not a header"))?;
            let value = HeaderValue::from_str(value).map_err(|_| network("not a header"))?;
            // The name of the server is the address's.
            if name != reqwest::header::HOST {
                request = request.header(name, value);
            }
        }
        if !body.is_empty() {
            request = request.body(body.clone());
        }
        let mut response = request.send().await.map_err(|error| failed(&error))?;
        let on = response.headers().get(LOCATION).and_then(|on| on.to_str().ok());
        if response.status().is_redirection()
            && method == Method::GET
            && let Some(on) = on
        {
            let next = address.join(on).map_err(|_| network("not an address"))?;
            address = allowed(next.as_str(), hosts).map_err(Error::Network)?;
            continue;
        }
        let mut read = Vec::new();
        while let Some(part) = response.chunk().await.map_err(|error| failed(&error))? {
            if read.len() + part.len() > most {
                return Err(Error::TooLarge);
            }
            read.extend_from_slice(&part);
        }
        let text = |value: &HeaderValue| value.to_str().map(str::to_owned).ok();
        let headers = response.headers().iter();
        return Ok(Response {
            status: response.status().as_u16(),
            headers: headers
                .filter_map(|(name, value)| Some((name.as_str().to_owned(), text(value)?)))
                .collect(),
            body: read,
        });
    }
    Err(network("it sends on and on"))
}

/// `error` with what is behind it, as reqwest says only which address.
fn failed(error: &reqwest::Error) -> Error {
    let mut text = error.to_string();
    let mut behind = std::error::Error::source(error);
    while let Some(cause) = behind {
        text = [text.as_str(), ": ", &cause.to_string()].concat();
        behind = cause.source();
    }
    Error::Network(text)
}
