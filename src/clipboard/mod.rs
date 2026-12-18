use arboard::Clipboard;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Computes a fast 64-bit hash for clipboard loop-prevention.
pub fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Bridges the local Windows clipboard with active VNC sessions without echo loops.
pub struct ClipboardBridge {
    clipboard: Option<Clipboard>,
    last_hash: u64,
}

impl ClipboardBridge {
    /// Initializes the OS clipboard handle.
    pub fn new() -> Self {
        let clipboard = Clipboard::new().ok();
        let mut bridge = Self {
            clipboard,
            last_hash: 0,
        };
        // Seed initial hash so we don't immediately blast pre-existing clipboard on startup.
        if let Some(cb) = &mut bridge.clipboard {
            if let Ok(text) = cb.get_text() {
                bridge.last_hash = hash_text(&text);
            }
        }
        bridge
    }

    /// Reads the current local clipboard text (used for Paste-as-Keystrokes).
    pub fn read_text(&mut self) -> Option<String> {
        self.clipboard.as_mut()?.get_text().ok()
    }

    /// Polls for local clipboard changes; returns `Some(text)` only when changed locally.
    pub fn poll_local_change(&mut self) -> Option<String> {
        let text = self.clipboard.as_mut()?.get_text().ok()?;
        let h = hash_text(&text);
        if h != self.last_hash {
            self.last_hash = h;
            Some(text)
        } else {
            None
        }
    }

    /// Applies incoming remote clipboard text to the local Windows clipboard.
    pub fn apply_remote_text(&mut self, text: &str) {
        let h = hash_text(text);
        if h == self.last_hash {
            return;
        }
        if let Some(cb) = &mut self.clipboard {
            if cb.set_text(text.to_owned()).is_ok() {
                self.last_hash = h;
            }
        }
    }
}

impl Default for ClipboardBridge {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_distinguishes_distinct_strings() {
        assert_ne!(hash_text("hello"), hash_text("world"));
        assert_eq!(hash_text("same"), hash_text("same"));
    }
}
