use std::collections::HashSet;

use rusqlite::Connection;
use watchit_catalog::CatalogKind;

use super::pairing::{choose, meeting};
use super::ratings::{Duelist, Outcome, Ratings};
use super::store;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

#[test]
fn bradley_terry_empty_and_single_duel_symmetry() {
    let empty = Ratings::fit([], None);
    let fresh = empty.duelist("tt0000001");
    assert_eq!(fresh.rating, 1500.0);
    assert_eq!(fresh.games, 0);

    let win = Outcome {
        first: "a".into(),
        second: "b".into(),
        score: 1.0,
    };
    let single = Ratings::fit([&win], None);
    let winner = single.duelist("a");
    let loser = single.duelist("b");
    assert!(winner.rating > 1500.0);
    assert!(loser.rating < 1500.0);
    assert!(((winner.rating - 1500.0) - (1500.0 - loser.rating)).abs() < 1e-6);
    assert_eq!(winner.games, 1);
    assert_eq!(loser.games, 1);

    let tie = Outcome {
        first: "a".into(),
        second: "b".into(),
        score: 0.5,
    };
    let tied = Ratings::fit([&tie], None);
    assert!((tied.duelist("a").rating - 1500.0).abs() < 1e-6);
    assert!((tied.duelist("b").rating - 1500.0).abs() < 1e-6);
}

#[test]
fn bradley_terry_seeded_property_symmetry_convergence_and_bounds() {
    let mut rng = Rng(0xD0E1_5EED_9876_5432);

    for _ in 0..40 {
        let players = 2 + rng.below(10);
        let ids: Vec<String> = (0..players).map(|index| format!("tt{index:07}")).collect();
        let match_count = 1 + rng.below(45);
        let mut outcomes = Vec::with_capacity(match_count);
        let mut expected_games = vec![0i64; players];

        for _ in 0..match_count {
            let first = rng.below(players);
            let mut second = rng.below(players - 1);
            if second >= first {
                second += 1;
            }
            let score = if rng.below(5) == 0 { 0.5 } else { 1.0 };
            expected_games[first] += 1;
            expected_games[second] += 1;
            outcomes.push(Outcome {
                first: ids[first].clone(),
                second: ids[second].clone(),
                score,
            });
        }

        let cold = Ratings::fit(&outcomes, None);

        let reversed: Vec<Outcome> = outcomes
            .iter()
            .map(|outcome| Outcome {
                first: outcome.second.clone(),
                second: outcome.first.clone(),
                score: 1.0 - outcome.score,
            })
            .collect();
        let flipped = Ratings::fit(&reversed, None);

        let prefix = outcomes.len() / 2;
        let partial = Ratings::fit(&outcomes[..prefix], None);
        let warm = Ratings::fit(&outcomes, Some(&partial));

        for (index, id) in ids.iter().enumerate() {
            let duelist = cold.duelist(id);
            assert!(duelist.rating.is_finite());
            assert!(duelist.rating > 0.0 && duelist.rating < 5000.0);
            assert_eq!(duelist.games, expected_games[index]);

            let sym = flipped.duelist(id);
            assert!((duelist.rating - sym.rating).abs() < 1e-5);
            assert_eq!(sym.games, expected_games[index]);

            let converged = warm.duelist(id);
            assert!((duelist.rating - converged.rating).abs() < 1e-5);
        }
    }
}

#[test]
fn bradley_terry_dominant_player_outranks_winless_player() {
    let outcomes = vec![
        Outcome { first: "champ".into(), second: "mid".into(), score: 1.0 },
        Outcome { first: "champ".into(), second: "low".into(), score: 1.0 },
        Outcome { first: "mid".into(), second: "low".into(), score: 1.0 },
        Outcome { first: "champ".into(), second: "mid".into(), score: 1.0 },
        Outcome { first: "mid".into(), second: "low".into(), score: 1.0 },
    ];
    let ratings = Ratings::fit(&outcomes, None);
    let champ = ratings.duelist("champ").rating;
    let mid = ratings.duelist("mid").rating;
    let low = ratings.duelist("low").rating;
    assert!(champ > mid);
    assert!(mid > low);
}

#[test]
fn pairing_meeting_is_symmetric_and_choose_never_self_pairs() {
    assert_eq!(meeting("tt2", "tt1"), meeting("tt1", "tt2"));

    let single = vec![Duelist { id: "tt1".into(), rating: 1500.0, games: 0 }];
    assert_eq!(choose(&single, &HashSet::new()), None);

    let pool = vec![
        Duelist { id: "tt1".into(), rating: 1500.0, games: 0 },
        Duelist { id: "tt2".into(), rating: 1510.0, games: 1 },
        Duelist { id: "tt3".into(), rating: 1600.0, games: 1 },
    ];
    let mut met = HashSet::new();
    met.insert(meeting("tt1", "tt2"));

    for _ in 0..30 {
        let (left, right) = choose(&pool, &met).unwrap();
        assert_ne!(left, right);
        let pair = meeting(&pool[left].id, &pool[right].id);
        assert_eq!(pair, meeting("tt1", "tt3"));
    }
}

#[test]
fn duel_contender_check_enforces_distinct_watched_same_kind_and_scoped_undo() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE profiles (id INTEGER PRIMARY KEY);
         CREATE TABLE titles (id TEXT PRIMARY KEY, kind TEXT NOT NULL, anime INTEGER NOT NULL DEFAULT 0);
         INSERT INTO profiles (id) VALUES (1);
         INSERT INTO titles (id, kind, anime) VALUES
           ('tt1', 'movie', 0),
           ('tt2', 'series', 0),
           ('tt2:1:1', 'episode', 0),
           ('tt3', 'movie', 0),
           ('tt4', 'movie', 0),
           ('tt5', 'series', 0);",
    )
    .unwrap();
    conn.execute_batch(crate::entries::TABLE).unwrap();
    conn.execute_batch(store::TABLE).unwrap();
    conn.execute_batch(
        "INSERT INTO library_entries (profile_id, id, status) VALUES
           (1, 'tt1', 'watched'),
           (1, 'tt2', 'watched'),
           (1, 'tt2:1:1', 'watched'),
           (1, 'tt3', 'watching'),
           (1, 'tt4', 'watched'),
           (1, 'tt5', 'watched');",
    )
    .unwrap();

    assert!(store::record(&conn, 1, CatalogKind::Movie, "tt1", "tt1", false).is_err());
    assert!(store::record(&conn, 1, CatalogKind::Movie, "tt1", "tt3", false).is_err());
    assert!(store::record(&conn, 1, CatalogKind::Movie, "tt1", "tt2:1:1", false).is_err());
    assert!(store::record(&conn, 1, CatalogKind::Movie, "tt1", "tt2", false).is_err());
    assert!(store::record(&conn, 1, CatalogKind::All, "tt1", "tt2", false).is_err());
    assert!(store::record(&conn, 1, CatalogKind::Series, "tt1", "tt4", false).is_err());
    assert!(store::skip(&conn, 1, CatalogKind::All, "tt1", "tt2").is_err());

    store::record(&conn, 1, CatalogKind::Movie, "tt1", "tt4", false).unwrap();
    assert_eq!(store::outcomes(&conn, 1, CatalogKind::Movie).unwrap().len(), 1);
    assert!(store::outcomes(&conn, 1, CatalogKind::Series).unwrap().is_empty());

    assert_eq!(store::undo(&conn, 1, CatalogKind::Series).unwrap(), None);
    assert_eq!(store::outcomes(&conn, 1, CatalogKind::Movie).unwrap().len(), 1);

    store::record(&conn, 1, CatalogKind::Series, "tt2", "tt5", false).unwrap();
    assert_eq!(store::outcomes(&conn, 1, CatalogKind::Series).unwrap().len(), 1);
    assert_eq!(store::undo(&conn, 1, CatalogKind::Movie).unwrap(), Some(("tt1".into(), "tt4".into())));
    assert!(store::outcomes(&conn, 1, CatalogKind::Movie).unwrap().is_empty());
    assert_eq!(store::outcomes(&conn, 1, CatalogKind::Series).unwrap().len(), 1);
    assert_eq!(store::undo(&conn, 1, CatalogKind::Series).unwrap(), Some(("tt2".into(), "tt5".into())));
    assert!(store::outcomes(&conn, 1, CatalogKind::Series).unwrap().is_empty());
}
