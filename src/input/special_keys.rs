use super::keymap::{
    XK_ALT_L, XK_CONTROL_L, XK_DELETE, XK_ESCAPE, XK_F4, XK_PRINT, XK_SHIFT_L, XK_SUPER_L, XK_TAB,
};
use crate::session::manager::VncSession;

/// Predefined special key combinations that are normally intercepted by Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialCombo {
    CtrlAltDel,
    AltTab,
    AltF4,
    CtrlShiftEsc,
    WinKey,
    PrintScreen,
}

impl SpecialCombo {
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAltDel => "Ctrl + Alt + Del",
            Self::AltTab => "Alt + Tab",
            Self::AltF4 => "Alt + F4",
            Self::CtrlShiftEsc => "Ctrl + Shift + Esc",
            Self::WinKey => "Windows / Super",
            Self::PrintScreen => "Print Screen",
        }
    }

    pub const ALL: [Self; 6] = [
        Self::CtrlAltDel,
        Self::AltTab,
        Self::AltF4,
        Self::CtrlShiftEsc,
        Self::WinKey,
        Self::PrintScreen,
    ];

    /// Sends the key down sequence followed by key up in reverse order.
    pub fn send(self, session: &VncSession) {
        let keys: &[u32] = match self {
            Self::CtrlAltDel => &[XK_CONTROL_L, XK_ALT_L, XK_DELETE],
            Self::AltTab => &[XK_ALT_L, XK_TAB],
            Self::AltF4 => &[XK_ALT_L, XK_F4],
            Self::CtrlShiftEsc => &[XK_CONTROL_L, XK_SHIFT_L, XK_ESCAPE],
            Self::WinKey => &[XK_SUPER_L],
            Self::PrintScreen => &[XK_PRINT],
        };
        for &k in keys {
            session.send_key(k, true);
        }
        for &k in keys.iter().rev() {
            session.send_key(k, false);
        }
    }
}

/// Tracks sticky modifier keys toggled from the toolbar.
#[derive(Debug, Default, Clone, Copy)]
pub struct StickyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl StickyModifiers {
    pub fn toggle_ctrl(&mut self, session: &VncSession) {
        self.ctrl = !self.ctrl;
        session.send_key(XK_CONTROL_L, self.ctrl);
    }

    pub fn toggle_alt(&mut self, session: &VncSession) {
        self.alt = !self.alt;
        session.send_key(XK_ALT_L, self.alt);
    }

    pub fn toggle_shift(&mut self, session: &VncSession) {
        self.shift = !self.shift;
        session.send_key(XK_SHIFT_L, self.shift);
    }

    pub fn toggle_super(&mut self, session: &VncSession) {
        self.super_key = !self.super_key;
        session.send_key(XK_SUPER_L, self.super_key);
    }

    pub fn release_all(&mut self, session: &VncSession) {
        if self.ctrl {
            self.ctrl = false;
            session.send_key(XK_CONTROL_L, false);
        }
        if self.alt {
            self.alt = false;
            session.send_key(XK_ALT_L, false);
        }
        if self.shift {
            self.shift = false;
            session.send_key(XK_SHIFT_L, false);
        }
        if self.super_key {
            self.super_key = false;
            session.send_key(XK_SUPER_L, false);
        }
    }
}
