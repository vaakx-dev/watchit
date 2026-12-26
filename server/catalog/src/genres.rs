use serde::Serialize;
use ts_rs::TS;

use crate::ids::genre_id;

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "catalog/")]
pub struct GenreOption {
    pub id: String,
    pub label: String,
    pub minor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Genre {
    pub id: String,
    pub label: String,
}

const MINOR: [&str; 7] = ["reality-tv", "talk-show", "game-show", "news", "soap", "tv-movie", "short"];

pub(crate) const ALIAS_IDS: [&str; 8] = [
    "sci-fi",
    "sci-fi-fantasy",
    "action-adventure",
    "war-politics",
    "reality",
    "talk",
    "kids",
    "adult",
];

pub(crate) const CANONICAL_LABELS: [(&str, &str); 8] = [
    ("science-fiction", "Sci-Fi"),
    ("fantasy", "Fantasy"),
    ("action", "Action"),
    ("adventure", "Adventure"),
    ("war", "War"),
    ("reality-tv", "Reality-TV"),
    ("talk-show", "Talk-Show"),
    ("family", "Family"),
];

pub(crate) fn canonical_ids(id: &str) -> Vec<&str> {
    match id {
        "sci-fi" => vec!["science-fiction"],
        "sci-fi-fantasy" => vec!["science-fiction", "fantasy"],
        "action-adventure" => vec!["action", "adventure"],
        "war-politics" => vec!["war"],
        "reality" => vec!["reality-tv"],
        "talk" => vec!["talk-show"],
        "kids" => vec!["family"],
        "adult" => vec![],
        other => vec![other],
    }
}

pub(crate) fn canonical_filter_id(id: &str) -> &str {
    match canonical_ids(id).as_slice() {
        [single] => single,
        _ => id,
    }
}

pub(crate) fn canonical_filter_ids(id: &str) -> Vec<&str> {
    let ids = canonical_ids(id);
    if ids.is_empty() { vec![id] } else { ids }
}

fn canonical_label(id: &str) -> Option<&'static str> {
    CANONICAL_LABELS.iter().find_map(|(canonical, label)| (*canonical == id).then_some(*label))
}

pub(crate) fn is_minor(id: &str) -> bool {
    MINOR.contains(&id)
}

pub(crate) fn normalize<'a>(labels: impl IntoIterator<Item = &'a str>) -> Vec<Genre> {
    let mut genres: Vec<Genre> = Vec::new();
    for label in labels {
        let source = genre_id(label);
        if source.is_empty() {
            continue;
        }
        for id in canonical_ids(&source) {
            if genres.iter().all(|genre| genre.id != id) {
                let label = canonical_label(id).map_or_else(|| label.to_owned(), str::to_owned);
                genres.push(Genre { id: id.to_owned(), label });
            }
        }
    }
    genres
}
