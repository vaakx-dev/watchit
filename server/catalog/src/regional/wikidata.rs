use std::collections::HashMap;
use std::time::Duration;

use reqwest::header::{ACCEPT, USER_AGENT};
use serde::Deserialize;
use watchit_core::Region;

use crate::ids::is_imdb_id;
use crate::regional::resolve::RegionalFact;

const ENDPOINT: &str = "https://query.wikidata.org/sparql";
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
struct Response {
    results: Results,
}

#[derive(Deserialize)]
struct Results {
    bindings: Vec<HashMap<String, Binding>>,
}

#[derive(Deserialize)]
struct Binding {
    value: String,
    #[serde(rename = "xml:lang")]
    lang: Option<String>,
}

fn query(imdb_ids: &[String]) -> String {
    let values = imdb_ids
        .iter()
        .filter(|id| is_imdb_id(id))
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "SELECT ?imdb ?title ?lang ?country ?official WHERE {{
    VALUES ?imdb {{ {values} }}
    ?item wdt:P345 ?imdb .
    {{
      ?item p:P1476 ?st .
      ?st ps:P1476 ?title .
      BIND(LANG(?title) AS ?lang)
      BIND(\"1\" AS ?official)
      OPTIONAL {{
        {{ ?st pq:P3005 ?place . }} UNION {{ ?st pq:P291 ?place . }}
        ?place wdt:P297 ?country .
      }}
    }} UNION {{
      ?item rdfs:label ?title .
      BIND(LANG(?title) AS ?lang)
      BIND(\"0\" AS ?official)
      FILTER(?lang IN (\"en-au\", \"en-gb\", \"en-us\", \"en-ca\", \"en-nz\", \"en-ie\", \"pt-br\", \"es-mx\", \"fr-ca\", \"de\", \"fr\", \"es\", \"it\", \"pt\", \"nl\", \"sv\", \"pl\", \"ja\", \"ko\"))
    }}
  }}"
    )
}

pub(crate) async fn fetch_batch(client: &reqwest::Client, imdb_ids: &[String]) -> Result<HashMap<String, Vec<RegionalFact>>, String> {
    let valid: Vec<String> = imdb_ids.iter().filter(|id| is_imdb_id(id)).cloned().collect();
    if valid.is_empty() {
        return Ok(HashMap::new());
    }
    let response = client
        .post(ENDPOINT)
        .form(&[("query", query(&valid))])
        .header(USER_AGENT, "Watchit/1.0 (personal app; no API key)")
        .header(ACCEPT, "application/sparql-results+json")
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Wikidata answered {}.", response.status().as_u16()));
    }
    let body: Response = response.json().await.map_err(|error| error.to_string())?;
    let mut grouped: HashMap<String, Vec<RegionalFact>> = valid.into_iter().map(|id| (id, Vec::new())).collect();
    for mut binding in body.results.bindings {
        let Some(imdb) = binding.remove("imdb").map(|item| item.value) else {
            continue;
        };
        let Some(title_binding) = binding.remove("title") else {
            continue;
        };
        let lang = binding
            .remove("lang")
            .map(|item| item.value)
            .or(title_binding.lang)
            .unwrap_or_default();
        let country = binding
            .remove("country")
            .and_then(|item| Region::parse(&item.value));
        let official = binding.remove("official").is_some_and(|item| item.value == "1");
        if let Some(entries) = grouped.get_mut(&imdb) {
            let fact = RegionalFact {
                title: title_binding.value,
                lang,
                country,
                official,
            };
            if !entries.contains(&fact) {
                entries.push(fact);
            }
        }
    }
    Ok(grouped)
}
