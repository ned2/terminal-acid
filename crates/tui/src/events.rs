//! Turns what the terminal says about keys and the mouse into our own types.

use crossterm::event::{self, KeyEventKind, KeyModifiers, MouseEventKind};

use terminal_acid_core::input::{self, KeyCode, Mouse, MouseButton};

/// `None` for a key that is let go, which some terminals report too.
pub fn key(event: event::KeyEvent) -> Option<input::KeyEvent> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let code = match event.code {
        event::KeyCode::Char(c) => KeyCode::Char(c),
        event::KeyCode::F(n) => KeyCode::F(n),
        event::KeyCode::Enter => KeyCode::Enter,
        event::KeyCode::Esc => KeyCode::Esc,
        event::KeyCode::Backspace => KeyCode::Backspace,
        event::KeyCode::Delete => KeyCode::Delete,
        event::KeyCode::Tab => KeyCode::Tab,
        event::KeyCode::BackTab => KeyCode::BackTab,
        event::KeyCode::Up => KeyCode::Up,
        event::KeyCode::Down => KeyCode::Down,
        event::KeyCode::Left => KeyCode::Left,
        event::KeyCode::Right => KeyCode::Right,
        _ => KeyCode::Other,
    };
    let modifiers = input::KeyModifiers {
        shift: event.modifiers.contains(KeyModifiers::SHIFT),
        control: event.modifiers.contains(KeyModifiers::CONTROL),
        alt: event.modifiers.contains(KeyModifiers::ALT),
    };
    Some(input::KeyEvent::new(code, modifiers))
}

/// `None` for what has no use, such as the mouse just passing over.
pub fn mouse(kind: MouseEventKind) -> Option<Mouse> {
    let button = |b| match b {
        event::MouseButton::Left => Some(MouseButton::Left),
        event::MouseButton::Right => Some(MouseButton::Right),
        event::MouseButton::Middle => None,
    };
    match kind {
        MouseEventKind::Down(b) => button(b).map(Mouse::Down),
        MouseEventKind::Drag(event::MouseButton::Left) => Some(Mouse::Drag),
        MouseEventKind::Up(_) => Some(Mouse::Up),
        MouseEventKind::ScrollUp => Some(Mouse::ScrollUp),
        MouseEventKind::ScrollDown => Some(Mouse::ScrollDown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_keep_what_is_held_down_and_count_once() {
        let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let mut event = event::KeyEvent::new(event::KeyCode::Left, held);
        let found = key(event).unwrap();
        assert_eq!(found.code, KeyCode::Left);
        let held = found.modifiers;
        assert!(held.control && held.alt && !held.shift);
        event.kind = KeyEventKind::Repeat;
        assert_eq!(key(event), Some(found));
        event.kind = KeyEventKind::Release;
        assert_eq!(key(event), None);
    }

    #[test]
    fn only_the_left_button_drags() {
        use event::MouseButton::{Left, Middle, Right};
        assert_eq!(mouse(MouseEventKind::Drag(Left)), Some(Mouse::Drag));
        assert_eq!(mouse(MouseEventKind::Up(Right)), Some(Mouse::Up));
        for none in [
            MouseEventKind::Drag(Right),
            MouseEventKind::Down(Middle),
            MouseEventKind::Moved,
        ] {
            assert_eq!(mouse(none), None);
        }
    }
}
