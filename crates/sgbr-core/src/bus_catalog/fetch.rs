//! Fetch the full catalog from LTA `DataMall` (paginated `OData`), then assemble it.
//! Pagination is sequential (page count is unknown up front); this runs on a
//! background thread in the app, so wall-time isn't on any UI path.

use serde::Deserialize;
use time::OffsetDateTime;

use crate::bus_catalog::model::{BusCatalog, BusStop};
use crate::bus_catalog::parse::assemble_catalog;
use crate::error::CoreError;
use crate::lta::account_key::AccountKey;
use crate::lta::client::LtaClient;

/// `DataMall` returns at most this many records per call.
const PAGE_SIZE: usize = 500;

#[derive(Deserialize)]
struct StopsPage {
    value: Vec<RawStop>,
}

#[derive(Deserialize)]
struct RawStop {
    #[serde(rename = "BusStopCode")]
    code: String,
    #[serde(rename = "Description")]
    name: String,
    #[serde(rename = "RoadName")]
    road: String,
}

/// Parse one `BusStops` `OData` page into [`BusStop`]s.
fn parse_stops_page(json: &str) -> Result<Vec<BusStop>, CoreError> {
    let page: StopsPage =
        serde_json::from_str(json).map_err(|e| CoreError::Parse(e.to_string()))?;
    Ok(page
        .value
        .into_iter()
        .map(|r| BusStop {
            code: r.code,
            name: r.name,
            road: r.road,
        })
        .collect())
}

#[derive(Deserialize)]
struct RoutesPage {
    value: Vec<RawRoute>,
}

#[derive(Deserialize)]
struct RawRoute {
    #[serde(rename = "ServiceNo")]
    service: String,
    #[serde(rename = "BusStopCode")]
    stop: String,
}

/// Parse one `BusRoutes` `OData` page into `(stop_code, service_no)` pairs.
fn parse_routes_page(json: &str) -> Result<Vec<(String, String)>, CoreError> {
    let page: RoutesPage =
        serde_json::from_str(json).map_err(|e| CoreError::Parse(e.to_string()))?;
    Ok(page
        .value
        .into_iter()
        .map(|r| (r.stop, r.service))
        .collect())
}

fn fetch_all<T>(
    client: &LtaClient,
    key: &AccountKey,
    dataset: &str,
    parse: impl Fn(&str) -> Result<Vec<T>, CoreError>,
) -> Result<Vec<T>, CoreError> {
    let mut all: Vec<T> = Vec::new();
    loop {
        let page = parse(&client.get(key, &format!("{dataset}?$skip={}", all.len()))?)?;
        let count = page.len();
        all.extend(page);
        if count < PAGE_SIZE {
            return Ok(all);
        }
    }
}

/// Fetch and assemble the whole catalog; `now` stamps `fetched_at_unix`.
///
/// # Errors
/// Any page failure (partial data is discarded; the caller keeps its existing
/// cache).
pub fn fetch_catalog(
    client: &LtaClient,
    key: &AccountKey,
    now: OffsetDateTime,
) -> Result<BusCatalog, CoreError> {
    let stops = fetch_all(client, key, "BusStops", parse_stops_page)?;
    let pairs = fetch_all(client, key, "BusRoutes", parse_routes_page)?;
    Ok(assemble_catalog(stops, pairs, now))
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::{PAGE_SIZE, fetch_catalog, parse_routes_page, parse_stops_page};
    use crate::lta::client::tests::{key, serve};

    #[test]
    fn fetch_follows_pages_until_a_short_one() {
        let stop = r#"{"BusStopCode":"01012","RoadName":"R","Description":"D"}"#;
        let full = format!(r#"{{"value":[{}]}}"#, vec![stop; PAGE_SIZE].join(","));
        let last = format!(r#"{{"value":[{stop}]}}"#);
        let routes = r#"{"value":[{"ServiceNo":"15","BusStopCode":"01012"}]}"#.to_owned();
        let (client, server) = serve(vec![(200, full), (200, last), (200, routes)]);

        let catalog =
            fetch_catalog(&client, &key(), OffsetDateTime::UNIX_EPOCH).expect("fetch catalog");

        assert_eq!(catalog.stops.len(), PAGE_SIZE + 1);
        assert_eq!(catalog.services("01012"), ["15".to_owned()]);
        let heads = server.join().expect("server");
        assert!(heads[0].starts_with("GET /BusStops?$skip=0 "));
        assert!(heads[1].starts_with("GET /BusStops?$skip=500 "));
        assert!(heads[2].starts_with("GET /BusRoutes?$skip=0 "));
    }

    #[test]
    fn parses_stops_page() {
        let json = r#"{"value":[
            {"BusStopCode":"01012","RoadName":"Victoria St","Description":"Hotel Grand Pacific","Latitude":1.0,"Longitude":2.0}
        ]}"#;
        let stops = parse_stops_page(json).expect("parse stops");
        assert_eq!(stops.len(), 1);
        assert_eq!(
            stops.first().map(|s| s.name.as_str()),
            Some("Hotel Grand Pacific")
        );
        assert_eq!(stops.first().map(|s| s.road.as_str()), Some("Victoria St"));
    }

    #[test]
    fn parses_routes_page() {
        let json = r#"{"value":[
            {"ServiceNo":"15","BusStopCode":"83139","Direction":1,"StopSequence":5},
            {"ServiceNo":"52","BusStopCode":"83139","Direction":1,"StopSequence":9}
        ]}"#;
        let pairs = parse_routes_page(json).expect("parse routes");
        assert_eq!(
            pairs,
            vec![
                ("83139".to_owned(), "15".to_owned()),
                ("83139".to_owned(), "52".to_owned())
            ]
        );
    }
}
