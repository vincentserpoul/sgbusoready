//! Blocking client for LTA `DataMall`, authenticated with the user's own
//! [`AccountKey`]. The only network surface the app has.

use std::time::Duration;

use ureq::Agent;

use crate::error::CoreError;
use crate::lta::account_key::AccountKey;
use crate::lta::model::BusArrivalResponse;

/// Total budget for one request, so a stalled connection can't hang a thread.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// `DataMall` API root.
const BASE_URL: &str = "https://datamall2.mytransport.sg/ltaodataservice";

/// A `DataMall` client. Keeps one connection pool, so polling several stops
/// does not pay for a TLS handshake each time.
#[derive(Debug, Clone)]
pub struct LtaClient {
    agent: Agent,
    base_url: String,
}

impl Default for LtaClient {
    fn default() -> Self {
        Self::with_base_url(BASE_URL)
    }
}

impl LtaClient {
    /// A client for another API root (tests).
    #[must_use]
    pub fn with_base_url(base_url: &str) -> Self {
        let config = Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build();
        Self {
            agent: Agent::new_with_config(config),
            base_url: base_url.to_owned(),
        }
    }

    /// `GET {base}/{path}` and return the body.
    ///
    /// # Errors
    /// [`CoreError::Unauthorized`] when `DataMall` rejects the key,
    /// [`CoreError::Http`] on any other transport or status failure.
    pub(crate) fn get(&self, key: &AccountKey, path: &str) -> Result<String, CoreError> {
        let outcome = self
            .agent
            .get(format!("{}/{path}", self.base_url))
            .header("AccountKey", key.expose())
            .header("accept", "application/json")
            .call();
        match outcome {
            Ok(mut response) => response
                .body_mut()
                .read_to_string()
                .map_err(|e| CoreError::Http(e.to_string())),
            Err(ureq::Error::StatusCode(401 | 403)) => Err(CoreError::Unauthorized),
            Err(e) => Err(CoreError::Http(e.to_string())),
        }
    }

    /// Live arrivals for one bus stop.
    ///
    /// # Errors
    /// As for every request, plus [`CoreError::Parse`] when the body is not the
    /// expected JSON.
    pub fn arrivals(
        &self,
        key: &AccountKey,
        bus_stop_code: &str,
    ) -> Result<BusArrivalResponse, CoreError> {
        let body = self.get(key, &format!("v3/BusArrival?BusStopCode={bus_stop_code}"))?;
        serde_json::from_str(&body).map_err(|e| CoreError::Parse(e.to_string()))
    }

    /// Check that `DataMall` accepts `key`, with one small request.
    ///
    /// # Errors
    /// [`CoreError::Unauthorized`] when it doesn't; [`CoreError::Http`] when the
    /// answer is unknown (offline, `DataMall` down).
    pub fn verify_key(&self, key: &AccountKey) -> Result<(), CoreError> {
        self.get(key, "v3/BusArrival?BusStopCode=83139").map(|_| ())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::LtaClient;
    use crate::error::CoreError;
    use crate::lta::account_key::AccountKey;

    /// Answer one connection per `(status, body)`, in order. Joining the handle
    /// returns each request's head (request line and headers).
    pub fn serve(responses: Vec<(u16, String)>) -> (LtaClient, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let handle = std::thread::spawn(move || {
            responses
                .into_iter()
                .map(|(status, body)| {
                    let (mut stream, _) = listener.accept().expect("accept");
                    let head: Vec<String> = BufReader::new(&stream)
                        .lines()
                        .map_while(Result::ok)
                        .take_while(|line| !line.is_empty())
                        .collect();
                    write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("respond");
                    head.join("\n")
                })
                .collect()
        });
        (LtaClient::with_base_url(&base), handle)
    }

    pub fn key() -> AccountKey {
        AccountKey::parse("test-key").expect("usable key")
    }

    #[test]
    fn arrivals_sends_the_key_and_parses_the_response() {
        let body = r#"{"BusStopCode":"83139","Services":[]}"#.to_owned();
        let (client, server) = serve(vec![(200, body)]);
        let response = client.arrivals(&key(), "83139").expect("arrivals");
        assert_eq!(response.bus_stop_code, "83139");
        let heads = server.join().expect("server");
        let head = heads[0].to_lowercase();
        assert!(head.starts_with("get /v3/busarrival?busstopcode=83139 "));
        assert!(head.contains("accountkey: test-key"));
    }

    #[test]
    fn a_rejected_key_is_unauthorized() {
        let (client, _server) = serve(vec![(401, String::new())]);
        assert!(matches!(
            client.verify_key(&key()),
            Err(CoreError::Unauthorized)
        ));
    }

    #[test]
    fn a_server_error_says_nothing_about_the_key() {
        let (client, _server) = serve(vec![(500, String::new())]);
        assert!(matches!(client.verify_key(&key()), Err(CoreError::Http(_))));
    }
}
