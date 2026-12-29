use anyhow::Result;

/// Copy text to clipboard only.
pub fn copy_to_clipboard(text: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn copy_string_to_pasteboard(s: *const std::os::raw::c_char) -> bool;
        }
        let c_str = std::ffi::CString::new(text)?;
        let ok = unsafe { copy_string_to_pasteboard(c_str.as_ptr()) };
        if !ok {
            return Err(anyhow::anyhow!("Failed to copy to clipboard"));
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        use arboard::Clipboard;
        let mut clipboard = Clipboard::new()
            .map_err(|e| anyhow::anyhow!("Failed to access clipboard: {}", e))?;
        clipboard
            .set_text(text)
            .map_err(|e| anyhow::anyhow!("Failed to copy to clipboard: {}", e))?;
    }

    Ok(())
}

/// Copy text to clipboard and simulate paste keystroke.
pub fn paste_text(text: &str) -> Result<()> {
    copy_to_clipboard(text)?;
    send_paste_keystroke()
}

/// Last text put on the clipboard by `paste_private`.
static PRIVATE_TEXT: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);

/// Paste text while keeping it out of clipboard history, cloud sync and clipboard managers.
pub fn paste_private(text: &str) -> Result<()> {
    // macOS drops the keystroke without an error when the permission is missing.
    anyhow::ensure!(
        crate::commands::check_paste_permission() == "granted",
        "AudioShift is not allowed to insert text"
    );
    wait_for_modifier_release();
    copy_private(text)?;
    *PRIVATE_TEXT.lock() = Some(text.to_string());
    send_paste_keystroke()
}

/// Empty the clipboard if it still holds text from `paste_private`.
pub fn clear_private() {
    let Some(text) = PRIVATE_TEXT.lock().take() else {
        return;
    };
    // Give the target app time to read the last paste.
    std::thread::sleep(std::time::Duration::from_millis(500));

    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn clear_pasteboard_if_equal(s: *const std::os::raw::c_char);
        }
        if let Ok(c_str) = std::ffi::CString::new(text) {
            unsafe { clear_pasteboard_if_equal(c_str.as_ptr()) };
        }
    }

    #[cfg(not(target_os = "macos"))]
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let same = clipboard
            .get_text()
            .is_ok_and(|t| t.replace("\r\n", "\n") == text.replace("\r\n", "\n"));
        if same {
            let _ = clipboard.clear();
        }
    }
}

fn copy_private(text: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn copy_string_to_pasteboard_private(s: *const std::os::raw::c_char) -> bool;
        }
        let c_str = std::ffi::CString::new(text)?;
        let ok = unsafe { copy_string_to_pasteboard_private(c_str.as_ptr()) };
        anyhow::ensure!(ok, "Failed to copy to clipboard");
        Ok(())
    }

    #[cfg(windows)]
    {
        use arboard::SetExtWindows;
        arboard::Clipboard::new()?
            .set()
            .exclude_from_monitoring()
            .exclude_from_cloud()
            .exclude_from_history()
            .text(text.replace('\n', "\r\n"))?;
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        copy_to_clipboard(text)
    }
}

/// A held Shift or Alt (for example from the recording shortcut) would turn paste
/// into a different command, so wait briefly for the keys to come up.
fn wait_for_modifier_release() {
    for _ in 0..40 {
        if !modifier_pressed() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn modifier_pressed() -> bool {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
        }
        // Command, Shift, Option and Control, left and right
        [0x37, 0x36, 0x38, 0x3C, 0x3A, 0x3D, 0x3B, 0x3E]
            .iter()
            .any(|&key| unsafe { CGEventSourceKeyState(0, key) })
    }

    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        // Shift, Ctrl, Alt, left and right Windows key
        [0x10, 0x11, 0x12, 0x5B, 0x5C]
            .iter()
            .any(|&key| unsafe { GetAsyncKeyState(key) } < 0)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

fn send_paste_keystroke() -> Result<()> {

    #[cfg(target_os = "macos")]
    {
        use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
        use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

        // Small delay to let pasteboard IPC propagate
        std::thread::sleep(std::time::Duration::from_millis(50));

        const V_KEY: u16 = 0x09;

        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .map_err(|_| anyhow::anyhow!("Failed to create CGEventSource"))?;

        let key_down = CGEvent::new_keyboard_event(source.clone(), V_KEY, true)
            .map_err(|_| anyhow::anyhow!("Failed to create key down event"))?;
        key_down.set_flags(CGEventFlags::CGEventFlagCommand);
        key_down.post(CGEventTapLocation::Session);

        let key_up = CGEvent::new_keyboard_event(source, V_KEY, false)
            .map_err(|_| anyhow::anyhow!("Failed to create key up event"))?;
        key_up.set_flags(CGEventFlags::CGEventFlagCommand);
        key_up.post(CGEventTapLocation::Session);
    }

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
            KEYEVENTF_KEYUP, VIRTUAL_KEY,
        };

        const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
        const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

        // Small delay to let clipboard propagate
        std::thread::sleep(std::time::Duration::from_millis(50));

        let mut inputs: [INPUT; 4] = unsafe { std::mem::zeroed() };

        // Ctrl down
        inputs[0].r#type = INPUT_KEYBOARD;
        inputs[0].Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_CONTROL,
                dwFlags: KEYBD_EVENT_FLAGS(0),
                ..Default::default()
            },
        };
        // V down
        inputs[1].r#type = INPUT_KEYBOARD;
        inputs[1].Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_V,
                dwFlags: KEYBD_EVENT_FLAGS(0),
                ..Default::default()
            },
        };
        // V up
        inputs[2].r#type = INPUT_KEYBOARD;
        inputs[2].Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_V,
                dwFlags: KEYEVENTF_KEYUP,
                ..Default::default()
            },
        };
        // Ctrl up
        inputs[3].r#type = INPUT_KEYBOARD;
        inputs[3].Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_CONTROL,
                dwFlags: KEYEVENTF_KEYUP,
                ..Default::default()
            },
        };

        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != 4 {
            return Err(anyhow::anyhow!("SendInput failed, only sent {} of 4 events", sent));
        }
    }

    Ok(())
}
