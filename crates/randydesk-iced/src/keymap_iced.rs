//! Traducción de eventos de teclado nativos de Iced 0.14 al formato `(code, key)` de `randydesk-core`.

use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::Key;

/// Convierte una tecla física y lógica de Iced 0.14 en `(dom_code, dom_key)` compatibles con `randydesk_core::actions::send_key_event`.
pub fn iced_key_to_dom(physical: Physical, key: &Key, text: Option<&str>) -> (String, String) {
    let code_str = match physical {
        Physical::Code(code) => physical_code_to_dom(code),
        Physical::Unidentified(_) => String::new(),
    };

    let key_str = if let Some(t) = text.filter(|s| !s.is_empty() && !s.chars().all(|c| c.is_control())) {
        t.to_string()
    } else {
        match key {
            Key::Character(s) => s.to_string(),
            Key::Named(named) => named_key_to_dom(*named).to_string(),
            Key::Unidentified => String::new(),
        }
    };

    (code_str, key_str)
}

fn physical_code_to_dom(code: Code) -> String {
    // Los nombres `Debug` de `iced::keyboard::key::Code` siguen el estándar W3C KeyboardEvent.code
    // (`KeyA`, `Digit1`, `CapsLock`, `ShiftLeft`, `PrintScreen`, `ArrowUp`, `Numpad0`, etc.).
    match code {
        Code::SuperLeft => "MetaLeft".to_string(),
        Code::SuperRight => "MetaRight".to_string(),
        other => format!("{other:?}"),
    }
}

fn named_key_to_dom(named: Named) -> &'static str {
    match named {
        Named::Enter => "Enter",
        Named::Tab => "Tab",
        Named::Space => " ",
        Named::Backspace => "Backspace",
        Named::Escape => "Escape",
        Named::Delete => "Delete",
        Named::Insert => "Insert",
        Named::Home => "Home",
        Named::End => "End",
        Named::PageUp => "PageUp",
        Named::PageDown => "PageDown",
        Named::ArrowUp => "ArrowUp",
        Named::ArrowDown => "ArrowDown",
        Named::ArrowLeft => "ArrowLeft",
        Named::ArrowRight => "ArrowRight",
        Named::CapsLock => "CapsLock",
        Named::NumLock => "NumLock",
        Named::ScrollLock => "ScrollLock",
        Named::PrintScreen => "PrintScreen",
        Named::Pause => "Pause",
        Named::Shift => "Shift",
        Named::Control => "Control",
        Named::Alt => "Alt",
        Named::AltGraph => "AltGraph",
        Named::Super => "Meta",
        Named::ContextMenu => "ContextMenu",
        Named::F1 => "F1",
        Named::F2 => "F2",
        Named::F3 => "F3",
        Named::F4 => "F4",
        Named::F5 => "F5",
        Named::F6 => "F6",
        Named::F7 => "F7",
        Named::F8 => "F8",
        Named::F9 => "F9",
        Named::F10 => "F10",
        Named::F11 => "F11",
        Named::F12 => "F12",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::iced_key_to_dom;
    use iced::keyboard::key::{Code, Named, Physical};
    use iced::keyboard::Key;

    #[test]
    fn maps_lock_printscreen_and_unicode_characters() {
        let (c, k) = iced_key_to_dom(Physical::Code(Code::CapsLock), &Key::Named(Named::CapsLock), None);
        assert_eq!(c, "CapsLock");
        assert_eq!(k, "CapsLock");

        let (c, _) = iced_key_to_dom(Physical::Code(Code::PrintScreen), &Key::Named(Named::PrintScreen), None);
        assert_eq!(c, "PrintScreen");

        let (c, _) = iced_key_to_dom(Physical::Code(Code::SuperLeft), &Key::Named(Named::Super), None);
        assert_eq!(c, "MetaLeft");

        let (c, k) = iced_key_to_dom(Physical::Code(Code::Semicolon), &Key::Character("ñ".into()), Some("ñ"));
        assert_eq!(c, "Semicolon");
        assert_eq!(k, "ñ");
    }
}
