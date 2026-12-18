use super::{FileRecord, covers};

fn video(id: &str) -> FileRecord {
    FileRecord {
        index: 0,
        name: "feature.mkv".to_owned(),
        size_bytes: 100,
        title_id: Some(id.to_owned()),
    }
}

#[test]
fn coverage_requires_every_original_episode_across_seasons() {
    let pack = [video("tt1111111:1:1"), video("tt1111111:1:2"), video("tt1111111:2:1")];
    let first_season = &pack[..2];
    assert!(!covers(&pack, first_season.iter()));
    assert!(!covers(&pack, first_season.iter().chain([&video("tt2222222:2:1")])));
    assert!(covers(&pack, first_season.iter().chain([&pack[2]])));
    let unknown = FileRecord {
        title_id: None,
        ..video("tt1111111:3:1")
    };
    assert!(!covers(&[unknown], pack.iter()));
}
