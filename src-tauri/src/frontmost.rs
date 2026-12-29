/// Returns (app_name, window_title) of the frontmost application.
pub fn get_frontmost_app() -> (Option<String>, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSString;

        unsafe {
            let workspace: *mut objc2::runtime::AnyObject =
                objc2::msg_send![objc2::class!(NSWorkspace), sharedWorkspace];
            if workspace.is_null() {
                return (None, None);
            }
            let front_app: *mut objc2::runtime::AnyObject =
                objc2::msg_send![workspace, frontmostApplication];
            if front_app.is_null() {
                return (None, None);
            }
            let name_ns: *mut NSString = objc2::msg_send![front_app, localizedName];
            if name_ns.is_null() {
                return (None, None);
            }
            let name = (*name_ns).to_string();
            let app_name = if name.is_empty() { None } else { Some(name) };
            (app_name, None)
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        (None, None)
    }
}

/// Identifies where typed text would go, to notice when the user switches away.
/// Windows: the active window. macOS: the active app, since telling windows of
/// one app apart needs more than public NSWorkspace APIs offer.
pub fn focus_target() -> Option<isize> {
    #[cfg(target_os = "macos")]
    unsafe {
        let workspace: *mut objc2::runtime::AnyObject =
            objc2::msg_send![objc2::class!(NSWorkspace), sharedWorkspace];
        if workspace.is_null() {
            return None;
        }
        let app: *mut objc2::runtime::AnyObject = objc2::msg_send![workspace, frontmostApplication];
        if app.is_null() {
            return None;
        }
        let pid: i32 = objc2::msg_send![app, processIdentifier];
        Some(pid as isize)
    }

    #[cfg(windows)]
    {
        let window = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        (!window.is_invalid()).then_some(window.0 as isize)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}
