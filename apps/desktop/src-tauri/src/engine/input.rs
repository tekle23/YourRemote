//! Permission-gated Windows input injection for an explicitly accepted session.

use serde::Deserialize;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

#[derive(Clone, Copy, Debug)]
pub struct InputBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum RemoteInput {
    #[serde(rename = "mouse.move")]
    MouseMove { x: f64, y: f64 },
    #[serde(rename = "mouse.button")]
    MouseButton { button: MouseButton, pressed: bool },
    #[serde(rename = "mouse.wheel")]
    MouseWheel { delta: i32 },
    #[serde(rename = "key")]
    Key { virtual_key: u16, pressed: bool },
    #[serde(rename = "text")]
    Text { text: String },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

pub fn inject(input: RemoteInput, bounds: InputBounds) -> Result<(), String> {
    if bounds.width == 0 || bounds.height == 0 {
        return Err("input target has empty dimensions".to_string());
    }

    let event = match input {
        RemoteInput::MouseMove { x, y } => {
            if !x.is_finite()
                || !y.is_finite()
                || !(0.0..=1.0).contains(&x)
                || !(0.0..=1.0).contains(&y)
            {
                return Err("mouse coordinates must be normalized between 0 and 1".to_string());
            }
            let virtual_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
            let virtual_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
            let virtual_width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
            let virtual_height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
            if virtual_width <= 1 || virtual_height <= 1 {
                return Err("Windows returned invalid virtual desktop dimensions".to_string());
            }
            let px = bounds.x as f64 + x * bounds.width.saturating_sub(1) as f64;
            let py = bounds.y as f64 + y * bounds.height.saturating_sub(1) as f64;
            let dx = (((px - virtual_x as f64) * 65535.0) / (virtual_width - 1) as f64)
                .round()
                .clamp(0.0, 65535.0) as i32;
            let dy = (((py - virtual_y as f64) * 65535.0) / (virtual_height - 1) as f64)
                .round()
                .clamp(0.0, 65535.0) as i32;
            mouse_input(
                dx,
                dy,
                0,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            )
        }
        RemoteInput::MouseButton { button, pressed } => {
            let flags = match (button, pressed) {
                (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
                (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
                (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
            };
            mouse_input(0, 0, 0, flags)
        }
        RemoteInput::MouseWheel { delta } => mouse_input(0, 0, delta as u32, MOUSEEVENTF_WHEEL),
        RemoteInput::Key {
            virtual_key,
            pressed,
        } => {
            if virtual_key == 0 || virtual_key > 0xff {
                return Err("virtual key is out of range".to_string());
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: virtual_key,
                        wScan: 0,
                        dwFlags: if pressed { 0 } else { KEYEVENTF_KEYUP },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        }
        RemoteInput::Text { text } => return inject_text(&text),
    };

    let sent = unsafe { SendInput(1, &event, std::mem::size_of::<INPUT>() as i32) };
    if sent == 1 {
        Ok(())
    } else {
        Err("Windows rejected the remote input event".to_string())
    }
}

fn inject_text(text: &str) -> Result<(), String> {
    let code_units: Vec<u16> = text.encode_utf16().collect();
    if code_units.is_empty() || code_units.len() > 16 || text.chars().any(char::is_control) {
        return Err("text input must contain 1 to 16 printable UTF-16 units".to_string());
    }

    let mut events = Vec::with_capacity(code_units.len() * 2);
    for unit in code_units {
        events.push(keyboard_unicode_input(unit, KEYEVENTF_UNICODE));
        events.push(keyboard_unicode_input(
            unit,
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        ));
    }
    let expected = events.len() as u32;
    let sent = unsafe {
        SendInput(
            expected,
            events.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent == expected {
        Ok(())
    } else {
        Err("Windows rejected the Unicode text input".to_string())
    }
}

fn keyboard_unicode_input(unit: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
