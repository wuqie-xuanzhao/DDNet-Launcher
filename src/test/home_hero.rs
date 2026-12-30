use super::*;
use crate::models::playtime::{PlaytimeClientTotal, PlaytimeDay, PlaytimeHistory};
use crate::models::{
    ClientCompatibility, ClientConfidence, ClientHealth, ClientInstallSource, ClientInstallation,
    ClientProfileMode, ClientUpdatePolicy,
};

fn client(id: &str) -> ClientInstallation {
    ClientInstallation {
        id: id.to_string(),
        client_id: "qmclient".to_string(),
        display_name: "QmClient".to_string(),
        custom_name: None,
        install_dir: format!("C:/Games/{id}"),
        executable_path: format!("C:/Games/{id}/DDNet.exe"),
        storage_cfg_path: format!("C:/Games/{id}/storage.cfg"),
        data_dir: format!("C:/Games/{id}/data"),
        user_data_dir: None,
        version: None,
        is_default: false,
        health: ClientHealth::Ok,
        missing_items: Vec::new(),
        install_source: ClientInstallSource::Manual,
        confidence: ClientConfidence::Verified,
        manager_owned: false,
        profile_mode: ClientProfileMode::Shared,
        update_policy: ClientUpdatePolicy::External,
        auto_update_policy: Default::default(),
        launch_options: crate::models::LaunchOptions::default(),
        compatibility: ClientCompatibility {
            can_launch: true,
            ..ClientCompatibility::default()
        },
        upstream_url: None,
        pe_company_name: None,
        pe_product_name: None,
        pe_file_version: None,
        exe_sha256: None,
        last_scanned_at: None,
    }
}

fn entry(
    installation_id: Option<&str>,
    total_seconds: u64,
    last_played_at: Option<i64>,
) -> PlaytimeClientTotal {
    PlaytimeClientTotal {
        client_installation_id: installation_id.map(str::to_string),
        client_name: "QmClient".to_string(),
        client_id: "qmclient".to_string(),
        version: None,
        total_seconds,
        session_count: 1,
        last_played_at,
    }
}

fn history(clients: Vec<PlaytimeClientTotal>) -> PlaytimeHistory {
    PlaytimeHistory {
        today: "2026-12-25".to_string(),
        days: vec![PlaytimeDay {
            date: "2026-12-25".to_string(),
            total_seconds: clients.iter().map(|entry| entry.total_seconds).sum(),
            session_count: clients.len() as u32,
            clients,
        }],
        active: None,
    }
}

#[test]
fn client_playtime_filters_by_installation_id() {
    let history = history(vec![
        entry(Some("client-a"), 3600, Some(100)),
        entry(Some("client-b"), 7200, Some(200)),
    ]);
    assert_eq!(
        client_playtime(&history, &client("client-a")),
        (3600, Some(100))
    );
    assert_eq!(
        client_playtime(&history, &client("client-b")),
        (7200, Some(200))
    );
}

#[test]
fn client_playtime_falls_back_to_client_id_for_legacy_entries() {
    let history = history(vec![entry(None, 1800, Some(300))]);
    assert_eq!(
        client_playtime(&history, &client("client-a")),
        (1800, Some(300))
    );
}
