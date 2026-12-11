//! Traducción de eventos DOM (`KeyboardEvent.code`/`key` y `MouseEvent.button`) a `InputEvent` Win32.

use randydesk_proto::{InputEvent, MouseButton};

/// Mapea el botón estándar de `MouseEvent.button` (`0..=4`) al enumerado del protocolo.
pub fn map_js_mouse_button(button: u8) -> Option<MouseButton> {
    match button {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        3 => Some(MouseButton::Extra1),
        4 => Some(MouseButton::Extra2),
        _ => None,
    }
}

/// Mapea `KeyboardEvent.code` al trío `(Virtual-Key Win32, scan code Set 1, es_tecla_extendida)`.
pub fn map_dom_code_to_win32(code: &str) -> Option<(u16, u16, bool)> {
    let res = match code {
        // Modificadores
        "ShiftLeft" => (0xA0, 0x2A, false),
        "ShiftRight" => (0xA1, 0x36, false),
        "ControlLeft" => (0xA2, 0x1D, false),
        "ControlRight" => (0xA3, 0x1D, true),
        "AltLeft" => (0xA4, 0x38, false),
        "AltRight" => (0xA5, 0x38, true),
        "MetaLeft" | "OSLeft" => (0x5B, 0x5B, true),
        "MetaRight" | "OSRight" => (0x5C, 0x5C, true),
        "ContextMenu" => (0x5D, 0x5D, true),

        // Control y navegación
        "Escape" => (0x1B, 0x01, false),
        "Backspace" => (0x08, 0x0E, false),
        "Tab" => (0x09, 0x0F, false),
        "Enter" => (0x0D, 0x1C, false),
        "NumpadEnter" => (0x0D, 0x1C, true),
        "Space" => (0x20, 0x39, false),
        "CapsLock" => (0x14, 0x3A, false),
        "NumLock" => (0x90, 0x45, true),
        "ScrollLock" => (0x91, 0x46, false),
        "PrintScreen" => (0x2C, 0x37, true),
        "Pause" => (0x13, 0x45, false),
        "Insert" => (0x2D, 0x52, true),
        "Delete" => (0x2E, 0x53, true),
        "Home" => (0x24, 0x47, true),
        "End" => (0x23, 0x4F, true),
        "PageUp" => (0x21, 0x49, true),
        "PageDown" => (0x22, 0x51, true),
        "ArrowUp" => (0x26, 0x48, true),
        "ArrowDown" => (0x28, 0x50, true),
        "ArrowLeft" => (0x25, 0x4B, true),
        "ArrowRight" => (0x27, 0x4D, true),

        // Teclas de función
        "F1" => (0x70, 0x3B, false),
        "F2" => (0x71, 0x3C, false),
        "F3" => (0x72, 0x3D, false),
        "F4" => (0x73, 0x3E, false),
        "F5" => (0x74, 0x3F, false),
        "F6" => (0x75, 0x40, false),
        "F7" => (0x76, 0x41, false),
        "F8" => (0x77, 0x42, false),
        "F9" => (0x78, 0x43, false),
        "F10" => (0x79, 0x44, false),
        "F11" => (0x7A, 0x57, false),
        "F12" => (0x7B, 0x58, false),

        // Dígitos superiores
        "Digit1" => (0x31, 0x02, false),
        "Digit2" => (0x32, 0x03, false),
        "Digit3" => (0x33, 0x04, false),
        "Digit4" => (0x34, 0x05, false),
        "Digit5" => (0x35, 0x06, false),
        "Digit6" => (0x36, 0x07, false),
        "Digit7" => (0x37, 0x08, false),
        "Digit8" => (0x38, 0x09, false),
        "Digit9" => (0x39, 0x0A, false),
        "Digit0" => (0x30, 0x0B, false),

        // Letras A-Z
        "KeyQ" => (0x51, 0x10, false),
        "KeyW" => (0x57, 0x11, false),
        "KeyE" => (0x45, 0x12, false),
        "KeyR" => (0x52, 0x13, false),
        "KeyT" => (0x54, 0x14, false),
        "KeyY" => (0x59, 0x15, false),
        "KeyU" => (0x55, 0x16, false),
        "KeyI" => (0x49, 0x17, false),
        "KeyO" => (0x4F, 0x18, false),
        "KeyP" => (0x50, 0x19, false),
        "KeyA" => (0x41, 0x1E, false),
        "KeyS" => (0x53, 0x1F, false),
        "KeyD" => (0x44, 0x20, false),
        "KeyF" => (0x46, 0x21, false),
        "KeyG" => (0x47, 0x22, false),
        "KeyH" => (0x48, 0x23, false),
        "KeyJ" => (0x4A, 0x24, false),
        "KeyK" => (0x4B, 0x25, false),
        "KeyL" => (0x4C, 0x26, false),
        "KeyZ" => (0x5A, 0x2C, false),
        "KeyX" => (0x58, 0x2D, false),
        "KeyC" => (0x43, 0x2E, false),
        "KeyV" => (0x56, 0x2F, false),
        "KeyB" => (0x42, 0x30, false),
        "KeyN" => (0x4E, 0x31, false),
        "KeyM" => (0x4D, 0x32, false),

        // Puntuación OEM
        "Minus" => (0xBD, 0x0C, false),
        "Equal" => (0xBB, 0x0D, false),
        "BracketLeft" => (0xDB, 0x1A, false),
        "BracketRight" => (0xDD, 0x1B, false),
        "Backslash" => (0xDC, 0x2B, false),
        "Semicolon" => (0xBA, 0x27, false),
        "Quote" => (0xDE, 0x28, false),
        "Backquote" => (0xC0, 0x29, false),
        "Comma" => (0xBC, 0x33, false),
        "Period" => (0xBE, 0x34, false),
        "Slash" => (0xBF, 0x35, false),
        "IntlBackslash" => (0xE2, 0x56, false),

        // Teclado numérico
        "Numpad0" => (0x60, 0x52, false),
        "Numpad1" => (0x61, 0x4F, false),
        "Numpad2" => (0x62, 0x50, false),
        "Numpad3" => (0x63, 0x51, false),
        "Numpad4" => (0x64, 0x4B, false),
        "Numpad5" => (0x65, 0x4C, false),
        "Numpad6" => (0x66, 0x4D, false),
        "Numpad7" => (0x67, 0x47, false),
        "Numpad8" => (0x68, 0x48, false),
        "Numpad9" => (0x69, 0x49, false),
        "NumpadMultiply" => (0x6A, 0x37, false),
        "NumpadAdd" => (0x6B, 0x4E, false),
        "NumpadSubtract" => (0x6D, 0x4A, false),
        "NumpadDecimal" => (0x6E, 0x53, false),
        "NumpadDivide" => (0x6F, 0x35, true),

        _ => return None,
    };
    Some(res)
}

/// Convierte un evento DOM `(code, key, down)` en `InputEvent` preservando atajos y Unicode (`ñ`, tildes).
pub fn map_dom_key_event(code: &str, key: &str, down: bool) -> Option<InputEvent> {
    let mut chars = key.chars();
    let single_non_ascii = match (chars.next(), chars.next()) {
        (Some(ch), None) if !ch.is_ascii() => Some(ch),
        _ => None,
    };

    if let Some(ch) = single_non_ascii {
        return Some(InputEvent::UnicodeChar { ch, down });
    }

    if let Some((vk, scan, extended)) = map_dom_code_to_win32(code) {
        return Some(InputEvent::Key {
            vk,
            scan,
            extended,
            down,
        });
    }

    let mut fallback = key.chars();
    if let (Some(ch), None) = (fallback.next(), fallback.next()) {
        if !ch.is_control() {
            return Some(InputEvent::UnicodeChar { ch, down });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_mouse_buttons_from_dom_indices() {
        assert_eq!(map_js_mouse_button(0), Some(MouseButton::Left));
        assert_eq!(map_js_mouse_button(1), Some(MouseButton::Middle));
        assert_eq!(map_js_mouse_button(2), Some(MouseButton::Right));
        assert_eq!(map_js_mouse_button(3), Some(MouseButton::Extra1));
        assert_eq!(map_js_mouse_button(4), Some(MouseButton::Extra2));
        assert_eq!(map_js_mouse_button(9), None);
    }

    #[test]
    fn maps_standard_extended_and_unicode_keys() {
        assert_eq!(
            map_dom_key_event("KeyA", "a", true),
            Some(InputEvent::Key {
                vk: 0x41,
                scan: 0x1E,
                extended: false,
                down: true,
            })
        );
        assert_eq!(
            map_dom_key_event("ArrowUp", "ArrowUp", true),
            Some(InputEvent::Key {
                vk: 0x26,
                scan: 0x48,
                extended: true,
                down: true,
            })
        );
        assert_eq!(
            map_dom_key_event("ControlRight", "Control", false),
            Some(InputEvent::Key {
                vk: 0xA3,
                scan: 0x1D,
                extended: true,
                down: false,
            })
        );
        assert_eq!(
            map_dom_key_event("Semicolon", "ñ", true),
            Some(InputEvent::UnicodeChar {
                ch: 'ñ',
                down: true,
            })
        );
        assert_eq!(
            map_dom_key_event("UnknownCode", "€", true),
            Some(InputEvent::UnicodeChar {
                ch: '€',
                down: true,
            })
        );
        assert_eq!(map_dom_key_event("Unidentified", "Dead", true), None);
    }
}
