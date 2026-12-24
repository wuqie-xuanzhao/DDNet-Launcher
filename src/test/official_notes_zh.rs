use super::official_notes_summary;

#[test]
fn chinese_summary_exists_for_prominent_official_versions() {
    assert!(official_notes_summary("ddnet", "20.3").is_some());
    assert!(official_notes_summary("ddnet", "v20.2.1").is_some());
    assert!(official_notes_summary("teeworlds", "0.7.5").is_some());
    assert!(official_notes_summary("teeworlds", "0.7.3.1").is_some());
}

#[test]
fn chinese_summary_rejects_third_party_and_unknown_version() {
    assert!(official_notes_summary("qmclient", "4.0").is_none());
    assert!(official_notes_summary("ddnet", "0.0.0-unknown").is_none());
    assert!(official_notes_summary("teeworlds", "0.6.4").is_none());
}
