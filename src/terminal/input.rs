//! Translation of keyboard, mouse and paste events into terminal input bytes.

use alacritty_terminal::term::TermMode;
use eframe::egui::{Key, Modifiers};

/// What sits at the other end, which decides how non-VT keys such as Shift+Enter are expressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    /// Claude Code: reads VT input and takes ESC CR as "insert newline".
    Claude,
    /// Console programs (PSReadLine, cmd): ConPTY rebuilds real key events from win32 sequences.
    Console,
}

fn modifier_code(m: Modifiers) -> u8 {
    1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl)
}

/// Bytes for a key press, or `None` when the key only produces text (delivered separately).
pub fn encode_key(key: Key, m: Modifiers, mode: TermMode, peer: Peer) -> Option<Vec<u8>> {
    let code = modifier_code(m);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let cursor = |c: char| {
        Some(if code > 1 {
            format!("\x1b[1;{code}{c}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{c}").into_bytes()
        } else {
            format!("\x1b[{c}").into_bytes()
        })
    };
    let tilde = |n: u8| {
        Some(if code > 1 {
            format!("\x1b[{n};{code}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        })
    };
    let ss3 = |c: char| {
        Some(if code > 1 {
            format!("\x1b[1;{code}{c}").into_bytes()
        } else {
            format!("\x1bO{c}").into_bytes()
        })
    };
    let alt = |byte: u8| Some(if m.alt { vec![0x1b, byte] } else { vec![byte] });
    match key {
        Key::ArrowUp => cursor('A'),
        Key::ArrowDown => cursor('B'),
        Key::ArrowRight => cursor('C'),
        Key::ArrowLeft => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => ss3('P'),
        Key::F2 => ss3('Q'),
        Key::F3 => ss3('R'),
        Key::F4 => ss3('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        Key::Escape => Some(vec![0x1b]),
        Key::Tab if m.shift => Some(b"\x1b[Z".to_vec()),
        Key::Tab if !m.ctrl => Some(vec![b'\t']),
        Key::Backspace if m.ctrl => alt(0x08),
        Key::Backspace => alt(0x7f),
        Key::Enter if m.shift || m.ctrl => match peer {
            Peer::Claude => Some(b"\x1b\r".to_vec()),
            Peer::Console => Some(win32_enter(m)),
        },
        Key::Enter => alt(b'\r'),
        Key::Space if m.ctrl => alt(0),
        _ if m.ctrl => control_byte(key).and_then(alt),
        _ if m.alt => alt_byte(key, m.shift).map(|b| vec![0x1b, b]),
        _ => None,
    }
}

/// `CSI Vk ; Sc ; Uc ; Kd ; Cs ; Rc _` press and release, ConPTY's win32-input-mode encoding.
fn win32_enter(m: Modifiers) -> Vec<u8> {
    let state = 0x10 * u8::from(m.shift) + 0x08 * u8::from(m.ctrl) + 0x02 * u8::from(m.alt);
    let uc = if m.ctrl { 10 } else { 13 };
    format!("\x1b[13;28;{uc};1;{state};1_\x1b[13;28;{uc};0;{state};1_").into_bytes()
}

fn letter(key: Key) -> Option<u8> {
    let name = key.name().as_bytes();
    (name.len() == 1 && name[0].is_ascii_uppercase()).then(|| name[0])
}

fn control_byte(key: Key) -> Option<u8> {
    if let Some(l) = letter(key) {
        return Some(l & 0x1f);
    }
    Some(match key {
        Key::OpenBracket => 0x1b,
        Key::Backslash => 0x1c,
        Key::CloseBracket => 0x1d,
        Key::Num6 => 0x1e,
        Key::Minus | Key::Slash => 0x1f,
        _ => return None,
    })
}

fn alt_byte(key: Key, shift: bool) -> Option<u8> {
    if let Some(l) = letter(key) {
        return Some(if shift { l } else { l.to_ascii_lowercase() });
    }
    let s = key.symbol_or_name().as_bytes();
    (s.len() == 1 && s[0].is_ascii_graphic()).then(|| s[0])
}

/// Normalizes pasted text. Escape characters are removed so clipboard content can neither end
/// bracketed paste early nor smuggle control sequences.
pub fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    let clean: String = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|&c| matches!(c, '\r' | '\t') || !c.is_control())
        .collect();
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

/// Whether pasting would immediately run several lines in a shell without paste support.
pub fn paste_needs_confirmation(text: &str, mode: TermMode) -> bool {
    // `encode_paste` turns every line terminator into Enter, so a bare CR counts as well.
    !mode.contains(TermMode::BRACKETED_PASTE)
        && text.trim_end_matches(['\r', '\n']).contains(['\r', '\n'])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEvent {
    Press(u8),
    Release(u8),
    Drag(u8),
    Move,
    WheelUp,
    WheelDown,
}

/// Mouse report for the cell at zero-based `(col, row)`, if the program asked for this event.
pub fn encode_mouse(
    event: MouseEvent,
    col: usize,
    row: usize,
    m: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let wanted = match event {
        MouseEvent::Drag(_) => mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION),
        MouseEvent::Move => mode.contains(TermMode::MOUSE_MOTION),
        _ => mode.intersects(TermMode::MOUSE_MODE),
    };
    if !wanted {
        return None;
    }
    let base = match event {
        MouseEvent::Press(b) | MouseEvent::Release(b) => b,
        MouseEvent::Drag(b) => b + 32,
        MouseEvent::Move => 35,
        MouseEvent::WheelUp => 64,
        MouseEvent::WheelDown => 65,
    };
    let mods = 8 * u8::from(m.alt) + 16 * u8::from(m.ctrl);
    let release = matches!(event, MouseEvent::Release(_));
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{};{};{}{end}", base + mods, col + 1, row + 1).into_bytes());
    }
    let button = if release { 3 } else { base } + mods;
    let pos = |v: usize| u8::try_from(v + 33).ok();
    Some(vec![0x1b, b'[', b'M', button + 32, pos(col)?, pos(row)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;
    fn key(k: Key, m: Modifiers) -> Option<Vec<u8>> {
        encode_key(k, m, TermMode::NONE, Peer::Console)
    }

    #[test]
    fn essential_control_keys_reach_the_shell() {
        for (k, b) in [(Key::C, 3), (Key::D, 4), (Key::L, 12), (Key::R, 18), (Key::J, 10)] {
            assert_eq!(key(k, Modifiers::CTRL), Some(vec![b]));
        }
        assert_eq!(key(Key::Escape, NONE), Some(vec![0x1b]));
        assert_eq!(key(Key::Tab, NONE), Some(vec![b'\t']));
        assert_eq!(key(Key::Tab, Modifiers::SHIFT), Some(b"\x1b[Z".to_vec()));
        assert_eq!(key(Key::Backspace, NONE), Some(vec![0x7f]));
    }

    #[test]
    fn plain_characters_come_from_text_events() {
        assert_eq!(key(Key::A, NONE), None);
        assert_eq!(key(Key::A, Modifiers::SHIFT), None);
        assert_eq!(key(Key::B, Modifiers::ALT), Some(b"\x1bb".to_vec()));
    }

    #[test]
    fn cursor_keys_follow_application_mode() {
        assert_eq!(key(Key::ArrowUp, NONE), Some(b"\x1b[A".to_vec()));
        let app = encode_key(Key::ArrowUp, NONE, TermMode::APP_CURSOR, Peer::Console);
        assert_eq!(app, Some(b"\x1bOA".to_vec()));
        assert_eq!(key(Key::ArrowLeft, Modifiers::CTRL), Some(b"\x1b[1;5D".to_vec()));
    }

    #[test]
    fn shift_enter_is_multiline_everywhere() {
        let claude = encode_key(Key::Enter, Modifiers::SHIFT, TermMode::NONE, Peer::Claude);
        assert_eq!(claude, Some(b"\x1b\r".to_vec()));
        let shell = key(Key::Enter, Modifiers::SHIFT).unwrap();
        assert!(shell.starts_with(b"\x1b[13;28;13;1;16;1_"));
        assert_eq!(key(Key::Enter, NONE), Some(vec![b'\r']));
    }

    #[test]
    fn paste_cannot_escape_brackets() {
        let evil = "a\x1b[201~rm\nb";
        let out = encode_paste(evil, TermMode::BRACKETED_PASTE);
        assert_eq!(out, b"\x1b[200~a[201~rm\rb\x1b[201~");
        assert_eq!(encode_paste("a\r\nb", TermMode::NONE), b"a\rb");
        assert!(paste_needs_confirmation("a\nb", TermMode::NONE));
        assert!(paste_needs_confirmation("a\rb", TermMode::NONE));
        assert!(!paste_needs_confirmation("a\n", TermMode::NONE));
        assert!(!paste_needs_confirmation("a\nb", TermMode::BRACKETED_PASTE));
    }

    #[test]
    fn mouse_reports_only_when_requested() {
        let press = MouseEvent::Press(0);
        assert_eq!(encode_mouse(press, 0, 0, NONE, TermMode::NONE), None);
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(encode_mouse(press, 4, 2, NONE, sgr), Some(b"\x1b[<0;5;3M".to_vec()));
        assert_eq!(encode_mouse(MouseEvent::Drag(0), 0, 0, NONE, sgr), None);
        // Legacy encoding cannot express far columns and must not send garbage.
        assert_eq!(encode_mouse(press, 400, 0, NONE, TermMode::MOUSE_REPORT_CLICK), None);
    }
}
