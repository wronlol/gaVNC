use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How the remote framebuffer is scaled inside the local viewer canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScalingMode {
    #[default]
    FitToWindow,
    Native1to1,
    Stretch,
}

impl ScalingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FitToWindow => "Fit to Window",
            Self::Native1to1 => "1:1 Native",
            Self::Stretch => "Stretch",
        }
    }
}

/// Encoding/quality preference for the RFB connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum QualityPreset {
    #[default]
    Auto,
    Lossless,
    Balanced,
    LowBandwidth,
}

impl QualityPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Lossless => "Lossless (Raw/ZRLE)",
            Self::Balanced => "Balanced (Tight/ZRLE)",
            Self::LowBandwidth => "Low Bandwidth",
        }
    }
}

/// Sort order for the connection history grid/list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortOrder {
    #[default]
    LastConnected,
    MostFrequent,
    AliasAsc,
    HostAsc,
}

impl SortOrder {
    pub fn label(self) -> &'static str {
        match self {
            Self::LastConnected => "Last Connected",
            Self::MostFrequent => "Most Frequent",
            Self::AliasAsc => "Alias (A-Z)",
            Self::HostAsc => "Host (A-Z)",
        }
    }

    pub const ALL: [Self; 4] = [
        Self::LastConnected,
        Self::MostFrequent,
        Self::AliasAsc,
        Self::HostAsc,
    ];
}

/// A saved or historical VNC connection profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: Uuid,
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub tags: Vec<String>,
    pub remember_password: bool,
    pub has_saved_password: bool,
    pub view_only: bool,
    pub shared_session: bool,
    pub save_thumbnail: Option<bool>,
    pub scaling: ScalingMode,
    pub quality: QualityPreset,
    pub is_favorite: bool,
    pub connect_count: u64,
    pub last_connected_at: Option<DateTime<Utc>>,
    pub last_resolution: Option<(u16, u16)>,
    #[serde(default)]
    pub remote_name: Option<String>,
}

impl ConnectionProfile {
    /// Creates a new profile for a `host:port` target.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            id: Uuid::new_v4(),
            alias: String::new(),
            host: host.into(),
            port,
            tags: Vec::new(),
            remember_password: true,
            has_saved_password: false,
            view_only: false,
            shared_session: true,
            save_thumbnail: None,
            scaling: ScalingMode::FitToWindow,
            quality: QualityPreset::Auto,
            is_favorite: false,
            connect_count: 0,
            last_connected_at: None,
            last_resolution: None,
            remote_name: None,
        }
    }

    /// Returns the display title: alias if non-empty, otherwise `host:port`.
    pub fn display_name(&self) -> String {
        if self.alias.trim().is_empty() {
            self.address()
        } else {
            self.alias.clone()
        }
    }

    /// Returns `host:port` formatted for TCP connection.
    pub fn address(&self) -> String {
        format!("{}:{}", self.host.trim(), self.port)
    }

    /// Parses a user-entered address like `192.168.1.10`, `192.168.1.10:5901`, or `host::5901`.
    pub fn parse_address(input: &str) -> Option<(String, u16)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        // Support TigerVNC/RealVNC `host::port` syntax as well as `host:port`
        if let Some((h, p)) = trimmed.rsplit_once("::") {
            if let Ok(port) = p.parse::<u16>() {
                return Some((h.trim().to_string(), port));
            }
        }
        if let Some((h, p)) = trimmed.rsplit_once(':') {
            if !h.contains(':') || h.starts_with('[') {
                if let Ok(port) = p.parse::<u16>() {
                    return Some((h.trim_matches(&['[', ']'][..]).to_string(), port));
                }
            }
        }
        Some((trimmed.to_string(), 5900))
    }

    /// Parses a standard `.vnc` INI-style file (RealVNC / TightVNC).
    pub fn from_vnc_file(contents: &str) -> Option<Self> {
        let mut host = None;
        let mut port = 5900u16;
        let mut alias = String::new();
        let mut view_only = false;

        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('[') || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                match key.as_str() {
                    "host" => {
                        if let Some((h, p)) = Self::parse_address(val) {
                            host = Some(h);
                            if val.contains(':') {
                                port = p;
                            }
                        }
                    }
                    "port" => {
                        if let Ok(p) = val.parse::<u16>() {
                            port = p;
                        }
                    }
                    "friendlyname" | "name" => alias = val.to_string(),
                    "viewonly" => view_only = val == "1" || val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }

        host.map(|h| {
            let mut profile = Self::new(h, port);
            profile.alias = alias;
            profile.view_only = view_only;
            profile
        })
    }

    /// Exports this profile to a `.vnc` INI-style string.
    pub fn to_vnc_file(&self) -> String {
        format!(
            "[Connection]\nHost={}\nPort={}\nFriendlyName={}\nViewOnly={}\n",
            self.host,
            self.port,
            self.alias,
            if self.view_only { 1 } else { 0 }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_various_addresses() {
        assert_eq!(
            ConnectionProfile::parse_address("10.0.0.5"),
            Some(("10.0.0.5".into(), 5900))
        );
        assert_eq!(
            ConnectionProfile::parse_address("10.0.0.5:5902"),
            Some(("10.0.0.5".into(), 5902))
        );
        assert_eq!(
            ConnectionProfile::parse_address("myhost::5905"),
            Some(("myhost".into(), 5905))
        );
        assert_eq!(ConnectionProfile::parse_address("   "), None);
    }

    #[test]
    fn roundtrips_vnc_file() {
        let mut p = ConnectionProfile::new("192.168.1.42", 5901);
        p.alias = "Build Server".into();
        p.view_only = true;
        let vnc_text = p.to_vnc_file();
        let parsed = ConnectionProfile::from_vnc_file(&vnc_text).expect("valid .vnc");
        assert_eq!(parsed.host, "192.168.1.42");
        assert_eq!(parsed.port, 5901);
        assert_eq!(parsed.alias, "Build Server");
        assert!(parsed.view_only);
    }
}
