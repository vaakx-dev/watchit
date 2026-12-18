use rusqlite::Connection;

use super::store::{TABLE, get, put};

#[test]
fn choices_are_independent_per_episode_and_profile() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE profiles (id INTEGER PRIMARY KEY); INSERT INTO profiles VALUES (1), (2);").unwrap();
    conn.execute_batch(TABLE).unwrap();
    let first = "tt1234567:1:1";
    let second = "tt1234567:1:2";
    let hash = "0123456789abcdef0123456789abcdef01234567";
    let torrent = format!("torrent:{hash}/3");
    let local = format!("local:{hash}/4");
    let pc = format!("pc:{hash}:3");
    put(&conn, 1, first, Some("vidsrc")).unwrap();
    assert_eq!(get(&conn, 1, second).unwrap(), None);
    put(&conn, 1, first, Some(&torrent)).unwrap();
    put(&conn, 1, second, Some(&local)).unwrap();
    put(&conn, 2, first, Some(&pc)).unwrap();
    assert_eq!(get(&conn, 1, first).unwrap(), Some(torrent));
    put(&conn, 1, first, None).unwrap();
    assert_eq!(get(&conn, 1, first).unwrap(), None);
    assert_eq!(get(&conn, 1, second).unwrap(), Some(local));
    assert_eq!(get(&conn, 2, first).unwrap(), Some(pc));
}
