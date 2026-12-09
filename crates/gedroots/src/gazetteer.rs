//! Searching real places in OpenStreetMap, on demand: entering a new place and “Locate” on a
//! place's page. The service is Photon (komoot), made for search as you type, limited to inhabited
//! places (`osm_tag=place`). One request at a time, after a pause in typing; never in bulk.
//!
//! A one-off lookup (“Locate”, an agent's `locate_place`) falls back on Nominatim when Photon does
//! not answer. Nominatim forbids search as you type, so typing never reaches it; a lookup is one
//! request, and lookups are paced at one per [`PAUSE`], within its limit of one per second.

use gedcom::gazetteer::Candidate;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEFAULT_GEOCODER: &str = "https://photon.komoot.io/api/";
const DEFAULT_FALLBACK: &str = "https://nominatim.openstreetmap.org/search";
/// Sent to the geocoding and map tile services, which ask for a way to identify the app.
pub const USER_AGENT: &str = concat!("GEDRoots/", env!("CARGO_PKG_VERSION"), " (+", env!("CARGO_PKG_REPOSITORY"), ")");

/// Pause de saisie avant de chercher.
pub const TYPING_PAUSE: Duration = Duration::from_millis(450);
/// Delay between two requests of the same search.
pub const PAUSE: Duration = Duration::from_millis(1100);
/// Photon's answer is awaited this long: a lookup then still has time for the fallback.
const PHOTON_TIMEOUT: Duration = Duration::from_secs(8);
/// After Photon fails, lookups go straight to the fallback for this long.
const PHOTON_DOWN_FOR: Duration = Duration::from_secs(5 * 60);

/// Search disabled (`GEDROOTS_OFFLINE`).
pub fn offline() -> bool {
    std::env::var_os("GEDROOTS_OFFLINE").is_some()
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(15))
            .try_proxy_from_env(true)
            .build()
    })
}

fn photon_url() -> String {
    std::env::var("GEDROOTS_GEOCODER").unwrap_or_else(|_| DEFAULT_GEOCODER.into())
}

fn fallback_url() -> String {
    std::env::var("GEDROOTS_FALLBACK_GEOCODER").unwrap_or_else(|_| DEFAULT_FALLBACK.into())
}

/// When Photon last failed to answer.
static PHOTON_DOWN: Mutex<Option<Instant>> = Mutex::new(None);

fn photon_down() -> bool {
    PHOTON_DOWN.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < PHOTON_DOWN_FOR)
}

/// Inhabited places (municipalities, hamlets, towns…) matching the search, most likely first: the
/// search as you type, Photon only. Blocking: call it off the interface thread.
pub fn search(q: &str, limit: usize) -> Result<Vec<Candidate>, String> {
    photon(&photon_url(), q, limit, None).map_err(|f| f.message)
}

/// One lookup, with places around `near` (latitude, longitude) ranked higher: the region where a
/// family lived, for an agent locating one of its places. Photon first; Nominatim when Photon
/// does not answer. Blocking: call it off the interface thread.
pub fn lookup(q: &str, limit: usize, near: Option<(f64, f64)>) -> Result<Vec<Candidate>, String> {
    lookup_with(&photon_url(), &fallback_url(), q, limit, near)
}

fn lookup_with(
    photon_url: &str,
    fallback_url: &str,
    q: &str,
    limit: usize,
    near: Option<(f64, f64)>,
) -> Result<Vec<Candidate>, String> {
    let first = if photon_down() {
        None
    } else {
        match photon(photon_url, q, limit, near) {
            Ok(found) => return Ok(found),
            Err(f) => {
                if f.unavailable {
                    *PHOTON_DOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                }
                Some(f.message)
            }
        }
    };
    nominatim(fallback_url, q, limit, near).map_err(|f| match first {
        Some(p) => format!("Photon: {p}; Nominatim: {}", f.message),
        None => format!("Photon did not answer a moment ago; Nominatim: {}", f.message),
    })
}

/// A failed request; `unavailable` when the service did not answer or is overloaded, rather than
/// refusing this request: it is then left alone for a while.
struct Failure {
    message: String,
    unavailable: bool,
}

impl From<ureq::Error> for Failure {
    fn from(e: ureq::Error) -> Self {
        let unavailable = match &e {
            ureq::Error::Status(code, _) => *code == 429 || *code >= 500,
            ureq::Error::Transport(_) => true,
        };
        Failure { message: e.to_string(), unavailable }
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        // A body cut short or not JSON: a proxy's or an overloaded server's page.
        Failure { message: e.to_string(), unavailable: true }
    }
}

fn photon(url: &str, q: &str, limit: usize, near: Option<(f64, f64)>) -> Result<Vec<Candidate>, Failure> {
    let mut req = agent()
        .get(url)
        .timeout(PHOTON_TIMEOUT)
        .query("q", q)
        .query("limit", &limit.to_string())
        .query("lang", &crate::i18n::language())
        .query("osm_tag", "place");
    if let Some((lat, lon)) = near {
        // A region (zoom 8 ≈ 100 km), and a light bias: a famous homonym far away still shows.
        req = req
            .query("lat", &format!("{lat:.4}"))
            .query("lon", &format!("{lon:.4}"))
            .query("zoom", "8")
            .query("location_bias_scale", "0.3");
    }
    let v: serde_json::Value = req.call()?.into_json()?;
    Ok(parse(&v))
}

fn nominatim(url: &str, q: &str, limit: usize, near: Option<(f64, f64)>) -> Result<Vec<Candidate>, Failure> {
    let mut req = agent()
        .get(url)
        .query("q", q)
        .query("format", "jsonv2")
        .query("addressdetails", "1")
        .query("featureType", "settlement")
        .query("limit", &limit.to_string())
        .query("accept-language", &crate::i18n::language());
    if let Some((lat, lon)) = near {
        // The same region, preferred but not required (`bounded=0`).
        let b = format!("{:.4},{:.4},{:.4},{:.4}", lon - 1.0, lat + 1.0, lon + 1.0, lat - 1.0);
        req = req.query("viewbox", &b).query("bounded", "0");
    }
    let v: serde_json::Value = req.call()?.into_json()?;
    Ok(parse_nominatim(&v))
}

/// What both services say of a place, in Photon's words.
struct Hit<'a> {
    name: &'a str,
    lat: f64,
    lon: f64,
    /// `osm_value` (Photon) or `addresstype` (Nominatim): `village`, `hamlet`, `county`…
    kind: &'a str,
    /// The municipality a hamlet or a quarter is in.
    city: Option<&'a str>,
    /// `postcode`, `county`, `state`, `country`, in that order.
    address: [Option<&'a str>; 4],
    /// `N`, `W` or `R`, and the OpenStreetMap id.
    osm: Option<(&'a str, u64)>,
}

/// Nominatim's `jsonv2` response, with `addressdetails`.
fn parse_nominatim(v: &serde_json::Value) -> Vec<Candidate> {
    let Some(items) = v.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|it| {
            let a = it.get("address")?;
            let num = |k: &str| text(it, k).and_then(|x| x.parse::<f64>().ok());
            Some(to_candidate(Hit {
                name: text(it, "name")?,
                lat: num("lat")?,
                lon: num("lon")?,
                kind: text(it, "addresstype").unwrap_or(""),
                // Not Nominatim's `municipality`, which in France is the intercommunality and in
                // Germany the Verbandsgemeinde.
                city: ["village", "town", "city"].iter().find_map(|k| text(a, k)),
                address: ["postcode", "county", "state", "country"].map(|k| text(a, k)),
                osm: text(it, "osm_type").zip(it.get("osm_id").and_then(|x| x.as_u64())),
            }))
        })
        .collect()
}

/// Photon's GeoJSON response.
fn parse(v: &serde_json::Value) -> Vec<Candidate> {
    let Some(features) = v.get("features").and_then(|f| f.as_array()) else { return Vec::new() };
    features
        .iter()
        .filter_map(|f| {
            let coords = f.get("geometry")?.get("coordinates")?.as_array()?;
            let p = f.get("properties")?;
            Some(to_candidate(Hit {
                name: text(p, "name")?,
                lon: coords.first()?.as_f64()?,
                lat: coords.get(1)?.as_f64()?,
                kind: text(p, "osm_value").unwrap_or(""),
                city: text(p, "city"),
                address: ["postcode", "county", "state", "country"].map(|k| text(p, k)),
                osm: text(p, "osm_type").zip(p.get("osm_id").and_then(|x| x.as_u64())),
            }))
        })
        .collect()
}

/// A non-empty text field.
fn text<'a>(v: &'a serde_json::Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(|x| x.as_str()).filter(|x| !x.trim().is_empty())
}

fn to_candidate(h: Hit) -> Candidate {
    let name = h.name.trim().to_string();
    let (lat, lon) = (h.lat, h.lon);
    // The place itself, filed at its level: municipality, locality in its municipality, or a
    // broader jurisdiction (a département, a region).
    let kind = match h.kind {
        k @ ("city" | "town" | "village" | "municipality") => k,
        k @ ("hamlet" | "isolated_dwelling" | "locality" | "neighbourhood" | "quarter") => k,
        k @ ("county" | "state" | "region" | "country") => k,
        _ => "locality",
    };
    let mut address = vec![(kind.to_string(), name.clone())];
    let broad = matches!(kind, "county" | "state" | "region" | "country");
    if !broad
        && !matches!(kind, "city" | "town" | "village" | "municipality")
        && let Some(c) = h.city.filter(|c| *c != name)
    {
        address.push(("city".into(), c.to_string()));
    }
    for (k, v) in ["postcode", "county", "state", "country"].into_iter().zip(h.address) {
        // A département is not filed twice, nor given a postal code.
        if let Some(v) = v
            && !(broad && (k == kind || k == "postcode"))
        {
            address.push((k.to_string(), v.to_string()));
        }
    }
    // Photon says `N`, Nominatim `node`.
    let exid = h.osm.and_then(|(t, id)| {
        let t = match t {
            "N" | "node" => "node",
            "W" | "way" => "way",
            "R" | "relation" => "relation",
            _ => return None,
        };
        Some((id.to_string(), format!("https://www.openstreetmap.org/{t}/")))
    });
    Candidate { name, lat, lon, address, exid }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_photon() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"features":[
              {"geometry":{"coordinates":[4.1175,48.2978]},"properties":{"osm_type":"R","osm_id":415228,
                "osm_key":"place","osm_value":"village","name":"Saint-Parres-aux-Tertres","county":"Aube",
                "state":"Grand Est","country":"France","postcode":"10410"}},
              {"geometry":{"coordinates":[4.11,48.29]},"properties":{"osm_type":"N","osm_id":8615205840,
                "osm_value":"locality","name":"Cortins de Saint-Parres","city":"Saint-Parres-aux-Tertres",
                "county":"Aube","state":"Grand Est","country":"France","postcode":"10410"}}]}"#,
        )
        .unwrap();
        let found = parse(&v);
        let c = &found[0];
        assert_eq!(c.title(), "Saint-Parres-aux-Tertres");
        assert_eq!(c.context(), "Aube · Grand Est · France");
        assert_eq!(c.exid, Some(("415228".into(), "https://www.openstreetmap.org/relation/".into())));
        let form: Vec<String> =
            ["Lieudit", "Commune", "Code_Postal", "Département", "Région", "Pays"].map(String::from).to_vec();
        assert_eq!(
            found[1].parts(&form),
            vec!["Cortins de Saint-Parres", "Saint-Parres-aux-Tertres", "10410", "Aube", "Grand Est", "France"]
        );
        assert_eq!(found[1].context(), "Saint-Parres-aux-Tertres · Aube · Grand Est · France");
    }

    #[test]
    fn a_departement_is_filed_as_one() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"features":[{"geometry":{"coordinates":[3.5,43.6]},"properties":{"osm_type":"R",
              "osm_id":7461,"osm_value":"county","name":"Hérault","county":"Hérault","postcode":"34000",
              "state":"Occitanie","country":"France"}}]}"#,
        )
        .unwrap();
        let c = &parse(&v)[0];
        assert_eq!(c.own_level(), gedcom::gazetteer::Level::County);
        let form: Vec<String> =
            ["Lieudit", "Commune", "Code_Postal", "Département", "Région", "Pays"].map(String::from).to_vec();
        // Not a locality named “Hérault”, as before.
        assert_eq!(c.parts(&form), vec!["", "", "", "Hérault", "Occitanie", "France"]);
    }

    #[test]
    fn parses_nominatim() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"osm_type":"relation","osm_id":415228,"lat":"48.2979256","lon":"4.1195915",
              "category":"boundary","type":"administrative","addresstype":"village",
              "name":"Saint-Parres-aux-Tertres","address":{"village":"Saint-Parres-aux-Tertres",
              "municipality":"Troyes","county":"Aube","state":"Grand Est",
              "region":"France métropolitaine","postcode":"10410","country":"France"}},
             {"osm_type":"node","osm_id":8615205840,"lat":"48.29","lon":"4.11","addresstype":"hamlet",
              "name":"Cortins de Saint-Parres","address":{"hamlet":"Cortins de Saint-Parres",
              "village":"Saint-Parres-aux-Tertres","municipality":"Troyes","county":"Aube",
              "state":"Grand Est","postcode":"10410","country":"France"}}]"#,
        )
        .unwrap();
        let found = parse_nominatim(&v);
        // As from Photon.
        let photon: serde_json::Value = serde_json::from_str(
            r#"{"features":[
              {"geometry":{"coordinates":[4.1195915,48.2979256]},"properties":{"osm_type":"R","osm_id":415228,
                "osm_value":"village","name":"Saint-Parres-aux-Tertres","county":"Aube",
                "state":"Grand Est","country":"France","postcode":"10410"}},
              {"geometry":{"coordinates":[4.11,48.29]},"properties":{"osm_type":"N","osm_id":8615205840,
                "osm_value":"hamlet","name":"Cortins de Saint-Parres","city":"Saint-Parres-aux-Tertres",
                "county":"Aube","state":"Grand Est","country":"France","postcode":"10410"}}]}"#,
        )
        .unwrap();
        assert_eq!(found, parse(&photon));
        assert_eq!(found[0].exid, Some(("415228".into(), "https://www.openstreetmap.org/relation/".into())));
        // The intercommunality (Troyes) is not taken for the municipality.
        assert_eq!(found[1].context(), "Saint-Parres-aux-Tertres · Aube · Grand Est · France");
    }

    /// A server that answers each request with `body`, and the requests it got.
    fn serve(body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/search", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut line).unwrap();
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap() <= 2 {
                        break;
                    }
                }
                let _ = tx.send(line);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (url, rx)
    }

    #[test]
    fn a_lookup_falls_back_when_photon_does_not_answer() {
        // A port nobody listens on.
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/api/", l.local_addr().unwrap())
        };
        let (fallback, requests) = serve(
            r#"[{"osm_type":"node","osm_id":1,"lat":"48.6","lon":"12.6","addresstype":"hamlet",
                "name":"Oberkolbach","address":{"hamlet":"Oberkolbach","town":"Reisbach",
                "county":"Landkreis Dingolfing-Landau","state":"Bayern","country":"Deutschland"}}]"#,
        );
        let found = lookup_with(&closed, &fallback, "Oberkolbach, Reisbach", 4, Some((48.5878, 12.6625))).unwrap();
        assert_eq!(found[0].title(), "Oberkolbach");
        assert_eq!(found[0].context(), "Reisbach · Landkreis Dingolfing-Landau · Bayern · Deutschland");
        let asked = requests.recv().unwrap();
        assert!(asked.contains("format=jsonv2") && asked.contains("viewbox=11.6625"), "{asked}");
        // Photon is then left alone for a while: the next lookup goes straight to the fallback.
        assert!(photon_down());
        lookup_with(&closed, &fallback, "Reisbach", 4, None).unwrap();
        assert!(requests.recv().unwrap().contains("q=Reisbach"));
    }
}
