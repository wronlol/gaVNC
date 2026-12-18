use eframe::egui::Key;

// Standard X11 KeySyms used by the RFB protocol
pub const XK_BACKSPACE: u32 = 0xff08;
pub const XK_TAB: u32 = 0xff09;
pub const XK_RETURN: u32 = 0xff0d;
pub const XK_ESCAPE: u32 = 0xff1b;
pub const XK_DELETE: u32 = 0xffff;
pub const XK_HOME: u32 = 0xff50;
pub const XK_LEFT: u32 = 0xff51;
pub const XK_UP: u32 = 0xff52;
pub const XK_RIGHT: u32 = 0xff53;
pub const XK_DOWN: u32 = 0xff54;
pub const XK_PAGE_UP: u32 = 0xff55;
pub const XK_PAGE_DOWN: u32 = 0xff56;
pub const XK_END: u32 = 0xff57;
pub const XK_INSERT: u32 = 0xff63;
pub const XK_PRINT: u32 = 0xff61;

pub const XK_F1: u32 = 0xffbe;
pub const XK_F2: u32 = 0xffbf;
pub const XK_F3: u32 = 0xffc0;
pub const XK_F4: u32 = 0xffc1;
pub const XK_F5: u32 = 0xffc2;
pub const XK_F6: u32 = 0xffc3;
pub const XK_F7: u32 = 0xffc4;
pub const XK_F8: u32 = 0xffc5;
pub const XK_F9: u32 = 0xffc6;
pub const XK_F10: u32 = 0xffc7;
pub const XK_F11: u32 = 0xffc8;
pub const XK_F12: u32 = 0xffc9;

pub const XK_SHIFT_L: u32 = 0xffe1;
pub const XK_CONTROL_L: u32 = 0xffe3;
pub const XK_ALT_L: u32 = 0xffe9;
pub const XK_SUPER_L: u32 = 0xffeb;

/// Maps an `egui::Key` to its corresponding X11 KeySym.
pub fn egui_key_to_keysym(key: Key, shift: bool) -> Option<u32> {
    let sym = match key {
        Key::ArrowDown => XK_DOWN,
        Key::ArrowLeft => XK_LEFT,
        Key::ArrowRight => XK_RIGHT,
        Key::ArrowUp => XK_UP,
        Key::Escape => XK_ESCAPE,
        Key::Tab => XK_TAB,
        Key::Backspace => XK_BACKSPACE,
        Key::Enter => XK_RETURN,
        Key::Space => 0x0020,
        Key::Insert => XK_INSERT,
        Key::Delete => XK_DELETE,
        Key::Home => XK_HOME,
        Key::End => XK_END,
        Key::PageUp => XK_PAGE_UP,
        Key::PageDown => XK_PAGE_DOWN,
        Key::F1 => XK_F1,
        Key::F2 => XK_F2,
        Key::F3 => XK_F3,
        Key::F4 => XK_F4,
        Key::F5 => XK_F5,
        Key::F6 => XK_F6,
        Key::F7 => XK_F7,
        Key::F8 => XK_F8,
        Key::F9 => XK_F9,
        Key::F10 => XK_F10,
        Key::F11 => XK_F11,
        Key::F12 => XK_F12,
        Key::A => if shift { b'A' as u32 } else { b'a' as u32 },
        Key::B => if shift { b'B' as u32 } else { b'b' as u32 },
        Key::C => if shift { b'C' as u32 } else { b'c' as u32 },
        Key::D => if shift { b'D' as u32 } else { b'd' as u32 },
        Key::E => if shift { b'E' as u32 } else { b'e' as u32 },
        Key::F => if shift { b'F' as u32 } else { b'f' as u32 },
        Key::G => if shift { b'G' as u32 } else { b'g' as u32 },
        Key::H => if shift { b'H' as u32 } else { b'h' as u32 },
        Key::I => if shift { b'I' as u32 } else { b'i' as u32 },
        Key::J => if shift { b'J' as u32 } else { b'j' as u32 },
        Key::K => if shift { b'K' as u32 } else { b'k' as u32 },
        Key::L => if shift { b'L' as u32 } else { b'l' as u32 },
        Key::M => if shift { b'M' as u32 } else { b'm' as u32 },
        Key::N => if shift { b'N' as u32 } else { b'n' as u32 },
        Key::O => if shift { b'O' as u32 } else { b'o' as u32 },
        Key::P => if shift { b'P' as u32 } else { b'p' as u32 },
        Key::Q => if shift { b'Q' as u32 } else { b'q' as u32 },
        Key::R => if shift { b'R' as u32 } else { b'r' as u32 },
        Key::S => if shift { b'S' as u32 } else { b's' as u32 },
        Key::T => if shift { b'T' as u32 } else { b't' as u32 },
        Key::U => if shift { b'U' as u32 } else { b'u' as u32 },
        Key::V => if shift { b'V' as u32 } else { b'v' as u32 },
        Key::W => if shift { b'W' as u32 } else { b'w' as u32 },
        Key::X => if shift { b'X' as u32 } else { b'x' as u32 },
        Key::Y => if shift { b'Y' as u32 } else { b'y' as u32 },
        Key::Z => if shift { b'Z' as u32 } else { b'z' as u32 },
        Key::Num0 => if shift { b')' as u32 } else { b'0' as u32 },
        Key::Num1 => if shift { b'!' as u32 } else { b'1' as u32 },
        Key::Num2 => if shift { b'@' as u32 } else { b'2' as u32 },
        Key::Num3 => if shift { b'#' as u32 } else { b'3' as u32 },
        Key::Num4 => if shift { b'$' as u32 } else { b'4' as u32 },
        Key::Num5 => if shift { b'%' as u32 } else { b'5' as u32 },
        Key::Num6 => if shift { b'^' as u32 } else { b'6' as u32 },
        Key::Num7 => if shift { b'&' as u32 } else { b'7' as u32 },
        Key::Num8 => if shift { b'*' as u32 } else { b'8' as u32 },
        Key::Num9 => if shift { b'(' as u32 } else { b'9' as u32 },
        Key::Comma => if shift { b'<' as u32 } else { b',' as u32 },
        Key::Period => if shift { b'>' as u32 } else { b'.' as u32 },
        Key::Slash => if shift { b'?' as u32 } else { b'/' as u32 },
        Key::Semicolon => if shift { b':' as u32 } else { b';' as u32 },
        Key::Quote => if shift { b'"' as u32 } else { b'\'' as u32 },
        Key::OpenBracket => if shift { b'{' as u32 } else { b'[' as u32 },
        Key::CloseBracket => if shift { b'}' as u32 } else { b']' as u32 },
        Key::Backslash => if shift { b'|' as u32 } else { b'\\' as u32 },
        Key::Minus => if shift { b'_' as u32 } else { b'-' as u32 },
        Key::Equals => if shift { b'+' as u32 } else { b'=' as u32 },
        Key::Backtick => if shift { b'~' as u32 } else { b'`' as u32 },
        _ => return None,
    };
    Some(sym)
}

/// Maps a Unicode character to an X11 KeySym (for text input & Paste-as-Keystrokes).
pub fn char_to_keysym(ch: char) -> Option<u32> {
    match ch {
        '\n' | '\r' => Some(XK_RETURN),
        '\t' => Some(XK_TAB),
        ' '..='~' => Some(ch as u32),
        c if (c as u32) >= 0x0100 => Some(0x0100_0000 | (c as u32)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_ascii_and_special_keys() {
        assert_eq!(egui_key_to_keysym(Key::A, false), Some(b'a' as u32));
        assert_eq!(egui_key_to_keysym(Key::A, true), Some(b'A' as u32));
        assert_eq!(egui_key_to_keysym(Key::Enter, false), Some(XK_RETURN));
        assert_eq!(char_to_keysym('\n'), Some(XK_RETURN));
        assert_eq!(char_to_keysym('!'), Some(b'!' as u32));
    }
}
