use std::collections::HashSet;

use watchit_core::Region;

pub(crate) const SUPPORTED_REGIONS: &[&str] = &[
    "AU", "US", "GB", "CA", "NZ", "IE", "DE", "FR", "ES", "IT", "PT", "BR", "MX", "NL", "SE", "PL", "JP", "KR", "IN", "SG", "ZA",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RegionalFact {
    pub title: String,
    pub lang: String,
    pub country: Option<Region>,
    pub official: bool,
}

fn primary_language(region: &str) -> &'static str {
    match region {
        "AU" | "US" | "GB" | "CA" | "NZ" | "IE" | "IN" | "SG" | "ZA" => "en",
        "DE" => "de",
        "FR" => "fr",
        "ES" | "MX" => "es",
        "IT" => "it",
        "PT" | "BR" => "pt",
        "NL" => "nl",
        "SE" => "sv",
        "PL" => "pl",
        "JP" => "ja",
        "KR" => "ko",
        _ => "en",
    }
}

fn is_commonwealth_english(region: &str) -> bool {
    matches!(region, "AU" | "NZ" | "CA" | "IE" | "IN" | "SG" | "ZA")
}

fn is_disambiguation_label(candidate: &str, default_title: &str) -> bool {
    let trimmed = candidate.trim();
    let Some(open) = trimmed.rfind(" (") else {
        return false;
    };
    if !trimmed.ends_with(')') {
        return false;
    }
    let base = trimmed[..open].trim();
    let suffix = &trimmed[open + 2..trimmed.len() - 1];
    if !base.eq_ignore_ascii_case(default_title.trim()) {
        return false;
    }
    let lower = suffix.to_lowercase();
    (suffix.len() == 4 && suffix.bytes().all(|byte| byte.is_ascii_digit()))
        || lower.contains("film")
        || lower.contains("series")
        || lower.contains("movie")
        || lower.contains("miniseries")
        || lower.contains("television")
}

fn acceptable(candidate: &str, default_title: &str, official: bool) -> Option<String> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !official && is_disambiguation_label(trimmed, default_title) {
        return None;
    }
    Some(trimmed.to_owned())
}

fn pick_best(facts: &[RegionalFact], default_title: &str, predicate: impl Fn(&RegionalFact) -> bool) -> Option<String> {
    facts
        .iter()
        .filter(|fact| predicate(fact))
        .find_map(|fact| acceptable(&fact.title, default_title, fact.official))
}

pub(crate) fn resolve_for_region(default_title: &str, region: Region, facts: &[RegionalFact]) -> Option<String> {
    let code = region.as_str();
    let lang = primary_language(code);
    let regional_tag = format!("{lang}-{}", code.to_ascii_lowercase());

    let candidate = pick_best(facts, default_title, |fact| {
        fact.official && fact.country == Some(region) && fact.lang.eq_ignore_ascii_case(&regional_tag)
    })
    .or_else(|| {
        pick_best(facts, default_title, |fact| {
            fact.official && fact.country == Some(region) && fact.lang.eq_ignore_ascii_case(lang)
        })
    })
    .or_else(|| pick_best(facts, default_title, |fact| fact.official && fact.country == Some(region)))
    .or_else(|| {
        pick_best(facts, default_title, |fact| {
            fact.official && fact.country.is_none() && fact.lang.eq_ignore_ascii_case(&regional_tag)
        })
    })
    .or_else(|| {
        pick_best(facts, default_title, |fact| {
            !fact.official && fact.lang.eq_ignore_ascii_case(&regional_tag)
        })
    })
    .or_else(|| {
        if is_commonwealth_english(code) {
            pick_best(facts, default_title, |fact| {
                fact.official && fact.country.is_none() && fact.lang.eq_ignore_ascii_case("en-gb")
            })
            .or_else(|| {
                pick_best(facts, default_title, |fact| {
                    fact.official && fact.country.is_none() && fact.lang.eq_ignore_ascii_case("en")
                })
            })
        } else if lang != "en" {
            pick_best(facts, default_title, |fact| {
                fact.official && (fact.country.is_none() || fact.country == Some(region)) && fact.lang.eq_ignore_ascii_case(lang)
            })
            .or_else(|| {
                pick_best(facts, default_title, |fact| {
                    !fact.official && fact.lang.eq_ignore_ascii_case(lang)
                })
            })
        } else {
            None
        }
    })?;

    if candidate.eq_ignore_ascii_case(default_title.trim()) {
        return None;
    }
    Some(candidate)
}

pub(crate) fn resolve_all(default_title: &str, facts: &[RegionalFact]) -> Vec<(Region, String)> {
    let mut resolved = Vec::new();
    for code in SUPPORTED_REGIONS {
        let Some(region) = Region::parse(code) else {
            continue;
        };
        if let Some(title) = resolve_for_region(default_title, region, facts) {
            resolved.push((region, title));
        }
    }
    resolved
}

pub(crate) fn alternate_search_titles(default_title: &str, resolved: &[(Region, String)], facts: &[RegionalFact]) -> Vec<String> {
    let mut seen = HashSet::new();
    seen.insert(default_title.trim().to_lowercase());
    let mut alternates = Vec::new();
    for (_, title) in resolved {
        let key = title.trim().to_lowercase();
        if !key.is_empty() && seen.insert(key) {
            alternates.push(title.clone());
        }
    }
    for fact in facts.iter().filter(|fact| fact.official) {
        if let Some(title) = acceptable(&fact.title, default_title, true) {
            let key = title.to_lowercase();
            if seen.insert(key) {
                alternates.push(title);
            }
        }
    }
    alternates
}

#[cfg(test)]
mod tests {
    use watchit_core::Region;

    use super::{RegionalFact, alternate_search_titles, resolve_all, resolve_for_region};

    fn region(code: &str) -> Region {
        Region::parse(code).unwrap()
    }

    #[test]
    fn resolves_harry_potter_for_au_gb_ca_us_and_fallback() {
        let facts = vec![
            RegionalFact {
                title: "Harry Potter and the Philosopher's Stone".into(),
                lang: "en-gb".into(),
                country: None,
                official: true,
            },
            RegionalFact {
                title: "Harry Potter and the Sorcerer's Stone".into(),
                lang: "en".into(),
                country: Some(region("US")),
                official: true,
            },
            RegionalFact {
                title: "Harry Potter and the Sorcerer's Stone".into(),
                lang: "en-us".into(),
                country: None,
                official: false,
            },
            RegionalFact {
                title: "Harry Potter à l'école des sorciers".into(),
                lang: "fr".into(),
                country: None,
                official: false,
            },
        ];
        let default_title = "Harry Potter and the Sorcerer's Stone";

        assert_eq!(
            resolve_for_region(default_title, region("AU"), &facts).as_deref(),
            Some("Harry Potter and the Philosopher's Stone")
        );
        assert_eq!(
            resolve_for_region(default_title, region("GB"), &facts).as_deref(),
            Some("Harry Potter and the Philosopher's Stone")
        );
        assert_eq!(
            resolve_for_region(default_title, region("CA"), &facts).as_deref(),
            Some("Harry Potter and the Philosopher's Stone")
        );
        assert_eq!(resolve_for_region(default_title, region("US"), &facts), None);
        assert_eq!(
            resolve_for_region(default_title, region("FR"), &facts).as_deref(),
            Some("Harry Potter à l'école des sorciers")
        );

        let all = resolve_all(default_title, &facts);
        let alternates = alternate_search_titles(default_title, &all, &facts);
        assert!(alternates.iter().any(|title| title == "Harry Potter and the Philosopher's Stone"));
    }

    #[test]
    fn keeps_uk_only_labels_scoped_to_gb_not_au() {
        let facts = vec![
            RegionalFact {
                title: "The Avengers".into(),
                lang: "en".into(),
                country: None,
                official: true,
            },
            RegionalFact {
                title: "Marvel Avengers Assemble".into(),
                lang: "en-gb".into(),
                country: None,
                official: false,
            },
        ];
        assert_eq!(resolve_for_region("The Avengers", region("AU"), &facts), None);
        assert_eq!(resolve_for_region("The Avengers", region("US"), &facts), None);
        assert_eq!(
            resolve_for_region("The Avengers", region("GB"), &facts).as_deref(),
            Some("Marvel Avengers Assemble")
        );
    }

    #[test]
    fn ignores_disambiguation_suffix_and_case_only_differences() {
        let disambiguated = vec![RegionalFact {
            title: "Doctor Who (2005)".into(),
            lang: "en-gb".into(),
            country: None,
            official: false,
        }];
        let case_only = vec![RegionalFact {
            title: "Money heist".into(),
            lang: "en-gb".into(),
            country: None,
            official: false,
        }];
        assert_eq!(resolve_for_region("Doctor Who", region("GB"), &disambiguated), None);
        assert_eq!(resolve_for_region("Money Heist", region("GB"), &case_only), None);
    }
}
