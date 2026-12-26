use rusqlite::Connection;
use watchit_core::AppResult;

const MIN_TRIGRAM_CHARS: usize = 3;

const CREATE_FTS_SQL: &str = "
CREATE VIRTUAL TABLE IF NOT EXISTS titles_fts USING fts5(
    search,
    content='titles',
    content_rowid='rowid',
    tokenize='trigram'
);
CREATE TRIGGER IF NOT EXISTS titles_fts_ai
AFTER INSERT ON titles WHEN NEW.kind <> 'episode' BEGIN
    INSERT INTO titles_fts(rowid, search) VALUES (NEW.rowid, NEW.search);
END;
CREATE TRIGGER IF NOT EXISTS titles_fts_ad
AFTER DELETE ON titles WHEN OLD.kind <> 'episode' BEGIN
    INSERT INTO titles_fts(titles_fts, rowid, search) VALUES ('delete', OLD.rowid, OLD.search);
END;
DROP TRIGGER IF EXISTS titles_fts_au_del;
DROP TRIGGER IF EXISTS titles_fts_au_ins;
CREATE TRIGGER IF NOT EXISTS titles_fts_au
AFTER UPDATE OF kind, search ON titles
WHEN OLD.kind <> NEW.kind OR OLD.search <> NEW.search BEGIN
    INSERT INTO titles_fts(titles_fts, rowid, search)
    SELECT 'delete', OLD.rowid, OLD.search WHERE OLD.kind <> 'episode';
    INSERT INTO titles_fts(rowid, search)
    SELECT NEW.rowid, NEW.search WHERE NEW.kind <> 'episode';
END;";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TextFilter {
    None,
    Like(String),
    Fts { match_query: String, like_pattern: String },
}

fn table_exists(conn: &Connection) -> AppResult<bool> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'titles_fts')",
        [],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn init_fts(conn: &Connection) -> AppResult<()> {
    let existed = table_exists(conn)?;
    conn.execute_batch(CREATE_FTS_SQL)?;
    if !existed {
        conn.execute(
            "INSERT INTO titles_fts(rowid, search) SELECT rowid, search FROM titles WHERE kind <> 'episode'",
            [],
        )?;
    }
    Ok(())
}

pub(crate) fn create(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("SAVEPOINT titles_fts_init;")?;
    match init_fts(conn) {
        Ok(()) => {
            conn.execute_batch("RELEASE titles_fts_init;")?;
            Ok(())
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK TO titles_fts_init; RELEASE titles_fts_init;");
            Err(error)
        }
    }
}

pub(crate) fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

pub(crate) fn fts_phrase(lower: &str) -> String {
    let mut phrase = String::with_capacity(lower.len() + 2);
    phrase.push('"');
    for ch in lower.chars() {
        if ch == '"' {
            phrase.push('"');
        }
        phrase.push(ch);
    }
    phrase.push('"');
    phrase
}

fn compose_pair(base: char, mark: char) -> Option<char> {
    match (base, mark) {
        ('a', '\u{0300}') => Some('à'),
        ('a', '\u{0301}') => Some('á'),
        ('a', '\u{0302}') => Some('â'),
        ('a', '\u{0303}') => Some('ã'),
        ('a', '\u{0304}') => Some('ā'),
        ('a', '\u{0306}') => Some('ă'),
        ('a', '\u{0308}') => Some('ä'),
        ('a', '\u{030a}') => Some('å'),
        ('a', '\u{0328}') => Some('ą'),
        ('c', '\u{0301}') => Some('ć'),
        ('c', '\u{0302}') => Some('ĉ'),
        ('c', '\u{0307}') => Some('ċ'),
        ('c', '\u{030c}') => Some('č'),
        ('c', '\u{0327}') => Some('ç'),
        ('d', '\u{030c}') => Some('ď'),
        ('e', '\u{0300}') => Some('è'),
        ('e', '\u{0301}') => Some('é'),
        ('e', '\u{0302}') => Some('ê'),
        ('e', '\u{0304}') => Some('ē'),
        ('e', '\u{0306}') => Some('ĕ'),
        ('e', '\u{0307}') => Some('ė'),
        ('e', '\u{0308}') => Some('ë'),
        ('e', '\u{030c}') => Some('ě'),
        ('e', '\u{0328}') => Some('ę'),
        ('g', '\u{0302}') => Some('ĝ'),
        ('g', '\u{0306}') => Some('ğ'),
        ('g', '\u{0307}') => Some('ġ'),
        ('g', '\u{0327}') => Some('ģ'),
        ('h', '\u{0302}') => Some('ĥ'),
        ('i', '\u{0300}') => Some('ì'),
        ('i', '\u{0301}') => Some('í'),
        ('i', '\u{0302}') => Some('î'),
        ('i', '\u{0303}') => Some('ĩ'),
        ('i', '\u{0304}') => Some('ī'),
        ('i', '\u{0306}') => Some('ĭ'),
        ('i', '\u{0308}') => Some('ï'),
        ('i', '\u{0328}') => Some('į'),
        ('j', '\u{0302}') => Some('ĵ'),
        ('k', '\u{0327}') => Some('ķ'),
        ('l', '\u{0301}') => Some('ĺ'),
        ('l', '\u{030c}') => Some('ľ'),
        ('l', '\u{0327}') => Some('ļ'),
        ('n', '\u{0301}') => Some('ń'),
        ('n', '\u{0303}') => Some('ñ'),
        ('n', '\u{030c}') => Some('ň'),
        ('n', '\u{0327}') => Some('ņ'),
        ('o', '\u{0300}') => Some('ò'),
        ('o', '\u{0301}') => Some('ó'),
        ('o', '\u{0302}') => Some('ô'),
        ('o', '\u{0303}') => Some('õ'),
        ('o', '\u{0304}') => Some('ō'),
        ('o', '\u{0306}') => Some('ŏ'),
        ('o', '\u{0308}') => Some('ö'),
        ('o', '\u{030b}') => Some('ő'),
        ('r', '\u{0301}') => Some('ŕ'),
        ('r', '\u{030c}') => Some('ř'),
        ('r', '\u{0327}') => Some('ŗ'),
        ('s', '\u{0301}') => Some('ś'),
        ('s', '\u{0302}') => Some('ŝ'),
        ('s', '\u{030c}') => Some('š'),
        ('s', '\u{0327}') => Some('ş'),
        ('t', '\u{030c}') => Some('ť'),
        ('t', '\u{0327}') => Some('ţ'),
        ('u', '\u{0300}') => Some('ù'),
        ('u', '\u{0301}') => Some('ú'),
        ('u', '\u{0302}') => Some('û'),
        ('u', '\u{0303}') => Some('ũ'),
        ('u', '\u{0304}') => Some('ū'),
        ('u', '\u{0306}') => Some('ŭ'),
        ('u', '\u{0308}') => Some('ü'),
        ('u', '\u{030a}') => Some('ů'),
        ('u', '\u{030b}') => Some('ű'),
        ('u', '\u{0328}') => Some('ų'),
        ('w', '\u{0302}') => Some('ŵ'),
        ('y', '\u{0301}') => Some('ý'),
        ('y', '\u{0302}') => Some('ŷ'),
        ('y', '\u{0308}') => Some('ÿ'),
        ('z', '\u{0301}') => Some('ź'),
        ('z', '\u{0307}') => Some('ż'),
        ('z', '\u{030c}') => Some('ž'),
        ('е', '\u{0308}') => Some('ё'),
        ('и', '\u{0306}') => Some('й'),
        _ => None,
    }
}

fn compose_nfc(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(mut current) = chars.next() {
        while let Some(&next) = chars.peek() {
            if let Some(composed) = compose_pair(current, next) {
                current = composed;
                chars.next();
            } else {
                break;
            }
        }
        output.push(current);
    }
    output
}

pub(crate) fn normalize_search(text: &str) -> String {
    let lowered = text
        .trim()
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}', '\u{02bc}'], "'");
    compose_nfc(&lowered)
}

pub(crate) fn build_search_text(default_title: &str, alternates: &[String]) -> String {
    let primary = normalize_search(default_title);
    let mut lines = vec![primary];
    for alternate in alternates {
        let normalized = normalize_search(alternate);
        if !normalized.is_empty() && !lines.iter().any(|existing| existing == &normalized) {
            lines.push(normalized);
        }
    }
    lines.join("\n")
}

pub(crate) fn text_filter(query: &str) -> TextFilter {
    if query.is_empty() {
        return TextFilter::None;
    }
    let lower = normalize_search(query);
    if lower.is_empty() {
        return TextFilter::None;
    }
    let like_pattern = format!("%{}%", escape_like(&lower));
    if lower.chars().count() >= MIN_TRIGRAM_CHARS && !lower.contains('\0') {
        return TextFilter::Fts {
            match_query: fts_phrase(&lower),
            like_pattern,
        };
    }
    TextFilter::Like(like_pattern)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rusqlite::Connection;
    use watchit_artwork::Artwork;
    use watchit_core::Context;

    use crate::genres::normalize;
    use crate::model::{CatalogKind, CatalogPage, CatalogSort, MediaKind};
    use crate::store::browse::{BrowseQuery, Facets, browse};
    use crate::store::record::{Record, save};
    use crate::store::schema;

    use super::{create, text_filter};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TestEnv {
        dir: PathBuf,
        context: Context,
        artwork: Artwork,
    }

    impl TestEnv {
        fn open() -> Self {
            let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("watchit-catalog-search-{}-{id}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let context = Context::open(dir.clone()).unwrap();
            let artwork = Artwork::open(&context).unwrap();
            context.db.run_blocking(|conn| schema::create(conn)).unwrap();
            Self { dir, context, artwork }
        }

        fn run<T>(&self, action: impl FnOnce(&mut Connection) -> T) -> T {
            self.context.db.run_blocking(|conn| Ok(action(conn))).unwrap()
        }

        fn browse(&self, facets: &Facets, query: &BrowseQuery) -> CatalogPage {
            let artwork = self.artwork.clone();
            self.context
                .db
                .run_blocking(|conn| browse(conn, &artwork, facets, query, &[], 86_400_000, None))
                .unwrap()
        }

        fn browse_region(&self, facets: &Facets, query: &BrowseQuery, region: Option<watchit_core::Region>) -> CatalogPage {
            let artwork = self.artwork.clone();
            self.context
                .db
                .run_blocking(|conn| browse(conn, &artwork, facets, query, &[], 86_400_000, region))
                .unwrap()
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn make_record(id: &str, kind: MediaKind, title: &str, year: i64, genres: &[&str]) -> Record {
        let mut record = Record::new(id, kind);
        record.title = title.to_owned();
        record.year = Some(year);
        record.genres = normalize(genres.iter().copied());
        record
    }

    fn search_query(text: &str) -> BrowseQuery {
        BrowseQuery {
            page: 1,
            query: text.to_owned(),
            kind: CatalogKind::All,
            genre: String::new(),
            sort: CatalogSort::Relevance,
        }
    }

    fn ids(page: &CatalogPage) -> Vec<String> {
        page.items.iter().map(|item| item.id.clone()).collect()
    }

    fn explain(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<String> {
        let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        statement
            .query_map(params, |row| row.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[tokio::test]
    async fn upgrade_backfills_non_episodes_and_tracks_insert_update_delete() {
        let env = TestEnv::open();
        env.run(|conn| {
            save(
                conn,
                &[
                    make_record("tt0133093", MediaKind::Movie, "The Matrix", 1999, &["Sci-Fi", "Action"]),
                    make_record("tt0903747", MediaKind::Series, "Breaking Bad", 2008, &["Drama"]),
                    make_record("tt0903747:1:1", MediaKind::Episode, "The Matrix Episode", 2008, &[]),
                ],
                Some(1_000),
            )
            .unwrap();
            create(conn).unwrap();
            create(conn).unwrap();
        });

        let facets = Facets::default();
        let initial = env.browse(&facets, &search_query("matrix"));
        assert_eq!(ids(&initial), vec!["tt0133093"]);
        assert_eq!(initial.total, 1);

        let episode_fts_hits: i64 = env.run(|conn| {
            conn.query_row("SELECT COUNT(*) FROM titles_fts WHERE titles_fts MATCH '\"episode\"'", [], |row| row.get(0))
                .unwrap()
        });
        assert_eq!(episode_fts_hits, 0);

        env.run(|conn| {
            save(
                conn,
                &[make_record("tt0133093", MediaKind::Movie, "Matrix 1", 1999, &["Sci-Fi"])],
                Some(2_000),
            )
            .unwrap();
        });
        facets.clear();
        assert_eq!(ids(&env.browse(&facets, &search_query("matrix"))), vec!["tt0133093"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("matrix 1"))), vec!["tt0133093"]);

        env.run(|conn| {
            save(
                conn,
                &[make_record("tt0133093", MediaKind::Movie, "Matrix 2", 1999, &["Sci-Fi"])],
                Some(3_000),
            )
            .unwrap();
        });
        facets.clear();
        assert_eq!(ids(&env.browse(&facets, &search_query("matrix"))), vec!["tt0133093"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("matrix 2"))), vec!["tt0133093"]);
        assert!(ids(&env.browse(&facets, &search_query("matrix 1"))).is_empty());

        env.run(|conn| {
            save(
                conn,
                &[make_record("tt0133093", MediaKind::Movie, "Neo Awakens", 1999, &["Sci-Fi"])],
                Some(4_000),
            )
            .unwrap();
        });
        facets.clear();
        assert!(ids(&env.browse(&facets, &search_query("matrix"))).is_empty());
        assert_eq!(ids(&env.browse(&facets, &search_query("awakens"))), vec!["tt0133093"]);

        env.run(|conn| {
            conn.execute("UPDATE titles SET kind = 'episode', search = 'awakens 2' WHERE id = 'tt0133093'", [])
                .unwrap();
        });
        facets.clear();
        assert!(ids(&env.browse(&facets, &search_query("awakens"))).is_empty());
        let after_demote: i64 = env.run(|conn| {
            conn.query_row("SELECT COUNT(*) FROM titles_fts WHERE titles_fts MATCH '\"awakens\"'", [], |row| row.get(0))
                .unwrap()
        });
        assert_eq!(after_demote, 0);

        env.run(|conn| {
            conn.execute("UPDATE titles SET kind = 'series', search = 'awakens 3' WHERE id = 'tt0133093'", [])
                .unwrap();
        });
        facets.clear();
        assert_eq!(ids(&env.browse(&facets, &search_query("awakens"))), vec!["tt0133093"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("awakens 3"))), vec!["tt0133093"]);
        assert!(ids(&env.browse(&facets, &search_query("awakens 2"))).is_empty());

        env.run(|conn| {
            conn.execute("UPDATE titles SET kind = 'movie' WHERE id = 'tt0133093'", []).unwrap();
        });
        facets.clear();
        assert_eq!(ids(&env.browse(&facets, &search_query("awakens"))), vec!["tt0133093"]);

        env.run(|conn| {
            conn.execute("DELETE FROM titles WHERE id = 'tt0133093'", []).unwrap();
        });
        facets.clear();
        assert!(ids(&env.browse(&facets, &search_query("awakens"))).is_empty());
    }

    #[tokio::test]
    async fn search_preserves_substring_short_unicode_and_special_characters() {
        let env = TestEnv::open();
        env.run(|conn| {
            create(conn).unwrap();
            save(
                conn,
                &[
                    make_record("tt1", MediaKind::Movie, "The Matrix", 1999, &["Sci-Fi", "Action"]),
                    make_record("tt2", MediaKind::Movie, "The Matrix Reloaded", 2003, &["Action"]),
                    make_record("tt3", MediaKind::Movie, "Matrix", 1993, &["Drama"]),
                    make_record("tt4", MediaKind::Movie, "Up", 2009, &["Animation"]),
                    make_record("tt5", MediaKind::Movie, "X", 2022, &["Horror"]),
                    make_record("tt6", MediaKind::Movie, "Café Society", 2016, &["Comedy"]),
                    make_record("tt7", MediaKind::Series, "進撃の巨人", 2013, &["Animation"]),
                    make_record("tt8", MediaKind::Movie, "Токио", 2008, &["Drama"]),
                    make_record("tt9", MediaKind::Movie, "Rock \"N\" Roll: 100% AND OR NOT_1\\2", 2020, &["Music"]),
                ],
                Some(1_000),
            )
            .unwrap();
        });

        let facets = Facets::default();

        let exact_and_prefix = env.browse(&facets, &search_query("Matrix"));
        assert_eq!(ids(&exact_and_prefix), vec!["tt3", "tt2", "tt1"]);
        assert_eq!(exact_and_prefix.total, 3);
        let genre_ids: Vec<&str> = exact_and_prefix.genres.iter().map(|genre| genre.id.as_str()).collect();
        assert_eq!(genre_ids, vec!["action", "drama", "science-fiction"]);

        let substring = env.browse(&facets, &search_query("trix"));
        assert_eq!(substring.total, 3);
        assert_eq!(ids(&env.browse(&facets, &search_query("e mat"))), vec!["tt2", "tt1"]);

        assert_eq!(ids(&env.browse(&facets, &search_query("Up"))), vec!["tt4"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("x"))).contains(&"tt5".to_owned()), true);
        assert_eq!(ids(&env.browse(&facets, &search_query("進撃"))), vec!["tt7"]);

        assert_eq!(ids(&env.browse(&facets, &search_query("CAFÉ"))), vec!["tt6"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("進撃の"))), vec!["tt7"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("ТОКИО"))), vec!["tt8"]);

        assert_eq!(ids(&env.browse(&facets, &search_query("\"n\" roll: 100% and"))), vec!["tt9"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("not_1\\2"))), vec!["tt9"]);

        let missing = env.browse(&facets, &search_query("zyxwvut"));
        assert_eq!(missing.total, 0);
        assert!(missing.items.is_empty());
        assert!(missing.genres.is_empty());
        assert!(!missing.has_next);
    }

    #[tokio::test]
    async fn genre_filter_and_fts_queries_use_indexes_and_match_expected_pages() {
        let env = TestEnv::open();
        env.run(|conn| {
            create(conn).unwrap();
            let mut records = Vec::with_capacity(320);
            for index in 0..300 {
                let mut record = make_record(
                    &format!("tt{index:07}"),
                    MediaKind::Movie,
                    &format!("Action Hero {index}"),
                    1980 + (index % 45),
                    &["Action"],
                );
                record.popularity = Some(index as f64);
                records.push(record);
            }
            for index in 300..305 {
                records.push(make_record(
                    &format!("tt{index:07}"),
                    MediaKind::Movie,
                    &format!("Noir Shadow {index}"),
                    2020 + (index - 300),
                    &["Film-Noir"],
                ));
            }
            records.push(make_record("tt0999999", MediaKind::Movie, "The Matrix", 1999, &["Sci-Fi", "Action"]));
            save(conn, &records, Some(1_000)).unwrap();
            conn.execute_batch("ANALYZE;").unwrap();
        });

        let facets = Facets::default();
        let action_page = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: String::new(),
                kind: CatalogKind::All,
                genre: "action".into(),
                sort: CatalogSort::Newest,
            },
        );
        assert_eq!(action_page.total, 301);
        assert_eq!(action_page.items.len(), 24);
        assert!(action_page.has_next);

        let noir_page = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: String::new(),
                kind: CatalogKind::All,
                genre: "film-noir".into(),
                sort: CatalogSort::Newest,
            },
        );
        assert_eq!(noir_page.total, 5);
        assert_eq!(noir_page.items.len(), 5);
        assert!(!noir_page.has_next);

        let combined = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: "matrix".into(),
                kind: CatalogKind::All,
                genre: "sci-fi".into(),
                sort: CatalogSort::Relevance,
            },
        );
        assert_eq!(ids(&combined), vec!["tt0999999"]);
        assert_eq!(combined.total, 1);

        let super::TextFilter::Fts { match_query, like_pattern } = text_filter("matrix") else {
            panic!("expected FTS filter");
        };
        env.run(|conn| {
            let fts_plan = explain(
                conn,
                "SELECT title_genres.genre_id, MIN(title_genres.label)
                 FROM titles_fts CROSS JOIN titles ON titles.rowid = titles_fts.rowid
                 CROSS JOIN title_genres ON title_genres.title_id = titles.id
                 WHERE titles_fts MATCH ?1 AND titles.kind <> 'episode' AND titles.search LIKE ?2 ESCAPE '\\'
                 GROUP BY title_genres.genre_id",
                &[&match_query, &like_pattern],
            );
            assert!(
                fts_plan.iter().any(|line| line.contains("titles_fts")),
                "expected FTS5 index scan, got: {fts_plan:?}"
            );

            let genre_plan = explain(
                conn,
                "SELECT titles.id FROM titles
                 WHERE titles.kind <> 'episode'
                 AND EXISTS (SELECT 1 FROM title_genres WHERE title_genres.title_id = titles.id AND title_genres.genre_id = ?1)
                 ORDER BY year DESC, title COLLATE NOCASE, id LIMIT 25 OFFSET 0",
                &[&"action"],
            );
            assert!(
                genre_plan.iter().any(|line| line.contains("titles_browse_year")),
                "expected sort index scan, got: {genre_plan:?}"
            );
            assert!(
                !genre_plan.iter().any(|line| line.contains("USE TEMP B-TREE FOR ORDER BY")),
                "unexpected temp B-tree sort, got: {genre_plan:?}"
            );
        });
    }

    #[tokio::test]
    async fn http_catalog_search_and_genre_workflow() {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("watchit-catalog-http-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let context = Context::open(dir.clone()).unwrap();
        let artwork = Artwork::open(&context).unwrap();
        let catalog = crate::Catalog::open(&context, artwork).unwrap();
        let now = crate::clock::now_ms();
        context
            .db
            .run_blocking(|conn| {
                save(
                    conn,
                    &[
                        make_record("tt1", MediaKind::Movie, "Matrix 1", 1999, &["Sci-Fi", "Action"]),
                        make_record("tt2", MediaKind::Movie, "Up", 2009, &["Animation"]),
                        make_record("tt3", MediaKind::Movie, "Café Society", 2016, &["Comedy"]),
                        make_record("tt4", MediaKind::Series, "進撃の巨人", 2013, &["Animation"]),
                    ],
                    Some(now),
                )
            })
            .unwrap();

        let app = crate::router(catalog).layer(axum::Extension(watchit_core::Viewer {
            profile: 1,
            admin: true,
            region: None,
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}/api/catalog");

        let fetch = |params: &[(&str, &str)]| {
            let client = client.clone();
            let base = base.clone();
            let params: Vec<(String, String)> = params.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            async move {
                let response = client.get(&base).query(&params).send().await.unwrap();
                assert_eq!(response.status(), reqwest::StatusCode::OK);
                response.json::<serde_json::Value>().await.unwrap()
            }
        };

        let first = fetch(&[("query", "matrix"), ("sort", "relevance")]).await;
        assert_eq!(first["total"], 1);
        assert_eq!(first["items"][0]["id"], "tt1");

        context
            .db
            .run_blocking(|conn| save(conn, &[make_record("tt1", MediaKind::Movie, "Matrix 2", 1999, &["Sci-Fi", "Action"])], Some(now)))
            .unwrap();

        let updated = fetch(&[("query", "matrix"), ("sort", "relevance")]).await;
        assert_eq!(updated["total"], 1);
        assert_eq!(updated["items"][0]["id"], "tt1");
        assert_eq!(updated["items"][0]["title"], "Matrix 2");

        let short = fetch(&[("query", "up"), ("sort", "relevance")]).await;
        assert_eq!(short["total"], 1);
        assert_eq!(short["items"][0]["id"], "tt2");

        let unicode = fetch(&[("query", "café"), ("sort", "relevance")]).await;
        assert_eq!(unicode["total"], 1);
        assert_eq!(unicode["items"][0]["id"], "tt3");

        let cjk = fetch(&[("query", "進撃の"), ("sort", "relevance")]).await;
        assert_eq!(cjk["total"], 1);
        assert_eq!(cjk["items"][0]["id"], "tt4");

        let by_genre = fetch(&[("genre", "animation"), ("sort", "newest")]).await;
        assert_eq!(by_genre["total"], 2);

        let missing = fetch(&[("query", "zyxwvut"), ("sort", "relevance")]).await;
        assert_eq!(missing["total"], 0);
        assert_eq!(missing["items"].as_array().unwrap().len(), 0);

        server.abort();
        let _ = server.await;
        context.background.stop();
        context.background.finished().await;
        drop(context);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn regional_titles_resolve_per_region_and_match_search_by_either_title() {
        let env = TestEnv::open();
        let facets = Facets::default();
        let now = crate::clock::now_ms();
        env.run(|conn| {
            create(conn).unwrap();
            save(
                conn,
                &[make_record("tt0241527", MediaKind::Movie, "Harry Potter and the Sorcerer's Stone", 2001, &["Fantasy"])],
                Some(now),
            )
            .unwrap();
            crate::regional::save_for_title(
                conn,
                "tt0241527",
                &[
                    crate::regional::resolve::RegionalFact {
                        title: "Harry Potter and the Philosopher's Stone".into(),
                        lang: "en-gb".into(),
                        country: None,
                        official: true,
                    },
                    crate::regional::resolve::RegionalFact {
                        title: "Harry Potter and the Sorcerer's Stone".into(),
                        lang: "en".into(),
                        country: watchit_core::Region::parse("US"),
                        official: true,
                    },
                ],
                false,
            )
            .unwrap();
        });

        let au = watchit_core::Region::parse("AU");
        let us = watchit_core::Region::parse("US");

        for term in ["Philosopher's Stone", "Philosopher\u{2019}s Stone", "Sorcerer's Stone"] {
            let query = BrowseQuery {
                page: 1,
                query: term.into(),
                kind: CatalogKind::All,
                genre: String::new(),
                sort: CatalogSort::Relevance,
            };
            let au_page = env.browse_region(&facets, &query, au);
            assert_eq!(au_page.items.len(), 1);
            assert_eq!(au_page.items[0].id, "tt0241527");
            assert_eq!(au_page.items[0].title, "Harry Potter and the Philosopher's Stone");

            let us_page = env.browse_region(&facets, &query, us);
            assert_eq!(us_page.items.len(), 1);
            assert_eq!(us_page.items[0].id, "tt0241527");
            assert_eq!(us_page.items[0].title, "Harry Potter and the Sorcerer's Stone");

            let fallback_page = env.browse_region(&facets, &query, None);
            assert_eq!(fallback_page.items.len(), 1);
            assert_eq!(fallback_page.items[0].title, "Harry Potter and the Sorcerer's Stone");
        }

        let canonical = env.run(|conn| crate::store::record::title_and_year(conn, "tt0241527").unwrap());
        assert_eq!(canonical, Some(("Harry Potter and the Sorcerer's Stone".into(), Some(2001))));

        env.run(|conn| {
            crate::store::record::clear_details(conn).unwrap();
        });
        facets.clear();
        let after_clear = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: "Philosopher's Stone".into(),
                kind: CatalogKind::All,
                genre: String::new(),
                sort: CatalogSort::Relevance,
            },
        );
        assert!(after_clear.items.is_empty());
        let default_still_matches = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: "Sorcerer's Stone".into(),
                kind: CatalogKind::All,
                genre: String::new(),
                sort: CatalogSort::Relevance,
            },
        );
        assert_eq!(ids(&default_still_matches), vec!["tt0241527"]);
    }

    #[tokio::test]
    async fn multi_target_genre_aliases_match_component_canonical_genres() {
        let env = TestEnv::open();
        env.run(|conn| {
            create(conn).unwrap();
            save(
                conn,
                &[
                    make_record("tt1", MediaKind::Movie, "Dune", 2021, &["Science Fiction"]),
                    make_record("tt2", MediaKind::Movie, "Lord of the Rings", 2001, &["Fantasy"]),
                    make_record("tt3", MediaKind::Movie, "Die Hard", 1988, &["Action"]),
                    make_record("tt4", MediaKind::Movie, "Indiana Jones", 1981, &["Adventure"]),
                    make_record("tt5", MediaKind::Movie, "The Godfather", 1972, &["Drama"]),
                ],
                Some(1_000),
            )
            .unwrap();
        });

        let facets = Facets::default();
        let sci_fi_fantasy = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: String::new(),
                kind: CatalogKind::All,
                genre: "sci-fi-fantasy".into(),
                sort: CatalogSort::Title,
            },
        );
        assert_eq!(ids(&sci_fi_fantasy), vec!["tt1", "tt2"]);

        let action_adventure = env.browse(
            &facets,
            &BrowseQuery {
                page: 1,
                query: String::new(),
                kind: CatalogKind::All,
                genre: "action-adventure".into(),
                sort: CatalogSort::Title,
            },
        );
        assert_eq!(ids(&action_adventure), vec!["tt3", "tt4"]);
    }

    #[tokio::test]
    async fn nfd_search_queries_match_nfc_titles() {
        let env = TestEnv::open();
        env.run(|conn| {
            create(conn).unwrap();
            save(
                conn,
                &[
                    make_record("tt1", MediaKind::Movie, "Café Society", 2016, &["Drama"]),
                    make_record("tt2", MediaKind::Movie, "Poke\u{0301}mon", 1998, &["Animation"]),
                ],
                Some(1_000),
            )
            .unwrap();
        });

        let facets = Facets::default();
        assert_eq!(ids(&env.browse(&facets, &search_query("cafe\u{0301}"))), vec!["tt1"]);
        assert_eq!(ids(&env.browse(&facets, &search_query("Pokémon"))), vec!["tt2"]);
    }
}
