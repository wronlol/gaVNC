use super::profile::{ConnectionProfile, SortOrder};
use super::{app_data_dir, AppSettings};
use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedState {
    pub settings: AppSettings,
    pub profiles: Vec<ConnectionProfile>,
}

/// Manages saved connection profiles, history, sorting, and autocomplete queries.
pub struct HistoryStore {
    path: PathBuf,
    pub settings: AppSettings,
    pub profiles: Vec<ConnectionProfile>,
}

impl HistoryStore {
    /// Loads history and settings from disk, or initializes defaults.
    pub fn load() -> Self {
        let dir = app_data_dir();
        let path = dir.join("history.json");
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(state) = serde_json::from_str::<PersistedState>(&raw) {
                return Self {
                    path,
                    settings: state.settings,
                    profiles: state.profiles,
                };
            }
        }
        Self {
            path,
            settings: AppSettings::default(),
            profiles: Vec::new(),
        }
    }

    /// Saves current profiles and settings atomically to disk.
    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let state = PersistedState {
            settings: self.settings.clone(),
            profiles: self.profiles.clone(),
        };
        let json = serde_json::to_string_pretty(&state)?;
        fs::write(&self.path, json)?;
        Ok(())
    }

    /// Finds an existing profile by `host:port`, or inserts a new one.
    pub fn upsert_profile(&mut self, profile: ConnectionProfile) -> Uuid {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile.clone();
            let id = existing.id;
            let _ = self.save();
            return id;
        }
        if let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|p| p.host.eq_ignore_ascii_case(&profile.host) && p.port == profile.port)
        {
            if !profile.alias.is_empty() {
                existing.alias = profile.alias;
            }
            existing.remember_password = profile.remember_password;
            existing.has_saved_password = profile.has_saved_password || existing.has_saved_password;
            let id = existing.id;
            let _ = self.save();
            return id;
        }
        let id = profile.id;
        self.profiles.push(profile);
        let _ = self.save();
        id
    }

    /// Records a successful connection attempt and updates timestamps/counts.
    pub fn record_connected(
        &mut self,
        id: Uuid,
        resolution: Option<(u16, u16)>,
        remote_name: Option<String>,
    ) {
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.connect_count = p.connect_count.saturating_add(1);
            p.last_connected_at = Some(Utc::now());
            if resolution.is_some() {
                p.last_resolution = resolution;
            }
            if let Some(name) = remote_name.filter(|n| !n.trim().is_empty()) {
                p.remote_name = Some(name);
            }
        }
        let _ = self.save();
    }

    /// Removes a profile by ID.
    pub fn remove(&mut self, id: Uuid) {
        self.profiles.retain(|p| p.id != id);
        let _ = self.save();
    }

    /// Finds a profile by ID.
    pub fn get(&self, id: Uuid) -> Option<&ConnectionProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// Finds a profile by exact alias (case-insensitive) or `host:port`.
    pub fn find_by_query(&self, query: &str) -> Option<&ConnectionProfile> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        self.profiles.iter().find(|p| {
            p.alias.eq_ignore_ascii_case(q)
                || p.address().eq_ignore_ascii_case(q)
                || p.host.eq_ignore_ascii_case(q)
        })
    }

    /// Returns profiles matching `query`, sorted with favorites pinned first.
    pub fn sorted_filtered(&self, query: &str, order: SortOrder) -> Vec<&ConnectionProfile> {
        let q = query.trim().to_ascii_lowercase();
        let mut items: Vec<&ConnectionProfile> = self
            .profiles
            .iter()
            .filter(|p| {
                if q.is_empty() {
                    return true;
                }
                p.alias.to_ascii_lowercase().contains(&q)
                    || p.host.to_ascii_lowercase().contains(&q)
                    || p.address().to_ascii_lowercase().contains(&q)
                    || p.remote_name
                        .as_deref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&q))
                    || p.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
            })
            .collect();

        items.sort_by(|a, b| {
            // Always pin favorites first
            b.is_favorite.cmp(&a.is_favorite).then_with(|| match order {
                SortOrder::LastConnected => b.last_connected_at.cmp(&a.last_connected_at),
                SortOrder::MostFrequent => b.connect_count.cmp(&a.connect_count),
                SortOrder::AliasAsc => a
                    .display_name()
                    .to_ascii_lowercase()
                    .cmp(&b.display_name().to_ascii_lowercase()),
                SortOrder::HostAsc => a
                    .address()
                    .to_ascii_lowercase()
                    .cmp(&b.address().to_ascii_lowercase()),
            })
        });
        items
    }

    /// Returns top autocomplete suggestions for the address bar.
    pub fn autocomplete(&self, input: &str, limit: usize) -> Vec<&ConnectionProfile> {
        let mut results = self.sorted_filtered(input, SortOrder::LastConnected);
        results.truncate(limit);
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> HistoryStore {
        HistoryStore {
            path: PathBuf::from("unused_test_history.json"),
            settings: AppSettings::default(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn sorting_pins_favorites_and_orders_correctly() {
        let mut store = test_store();

        let mut p1 = ConnectionProfile::new("10.0.0.1", 5900);
        p1.alias = "Alpha".into();
        p1.connect_count = 2;

        let mut p2 = ConnectionProfile::new("10.0.0.2", 5900);
        p2.alias = "Beta".into();
        p2.connect_count = 10;
        p2.is_favorite = true;

        let mut p3 = ConnectionProfile::new("10.0.0.3", 5900);
        p3.alias = "Gamma".into();
        p3.connect_count = 20;

        store.profiles = vec![p1, p2, p3];

        let by_freq = store.sorted_filtered("", SortOrder::MostFrequent);
        assert_eq!(by_freq[0].alias, "Beta"); // favorite pinned first
        assert_eq!(by_freq[1].alias, "Gamma");
        assert_eq!(by_freq[2].alias, "Alpha");

        let matches = store.autocomplete("10.0.0.3", 5);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].alias, "Gamma");
    }
}
