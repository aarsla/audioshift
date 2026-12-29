fn main() {
    #[cfg(target_os = "macos")]
    {
        add_xcode_clang_runtime_search_path();

        cc::Build::new()
            .file("src/screen_helper.m")
            .compile("screen_helper");
        cc::Build::new()
            .file("src/permissions_helper.m")
            .compile("permissions_helper");
        cc::Build::new()
            .file("src/clipboard_helper.m")
            .compile("clipboard_helper");
        cc::Build::new()
            .file("src/login_item_helper.m")
            .compile("login_item_helper");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=ServiceManagement");
    }

    // Generate capabilities file based on active features.
    // Updater and autostart permissions are only available in direct builds.
    #[allow(unused_mut)]
    let mut permissions = vec![
        "core:default",
        "core:event:default",
        "core:window:default",
        "core:window:allow-create",
        "core:window:allow-close",
        "core:window:allow-show",
        "core:window:allow-hide",
        "core:window:allow-set-focus",
        "core:window:allow-set-position",
        "core:window:allow-cursor-position",
        "core:window:allow-available-monitors",
        "opener:default",
        "global-shortcut:allow-register",
        "global-shortcut:allow-unregister",
        "store:default",
        "process:allow-restart",
        "core:window:allow-set-size",
        "core:window:allow-outer-position",
        "core:window:allow-outer-size",
        "core:window:allow-scale-factor",
    ];

    #[cfg(not(target_os = "macos"))]
    {
        permissions.push("autostart:allow-enable");
        permissions.push("autostart:allow-disable");
        permissions.push("autostart:allow-is-enabled");
    }

    #[cfg(feature = "updater")]
    {
        permissions.push("updater:default");
    }

    let perms_json: Vec<String> = permissions.iter().map(|p| format!("    \"{}\"", p)).collect();
    let cap = format!(
        r#"{{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Capability for the main window",
  "windows": ["main", "overlay", "settings", "onboarding", "history"],
  "permissions": [
{}
  ]
}}"#,
        perms_json.join(",\n")
    );

    // Only write if content changed — avoids triggering Tauri's file watcher loop in dev mode
    let path = "capabilities/default.json";
    let needs_write = std::fs::read_to_string(path)
        .map(|existing| existing != cap)
        .unwrap_or(true);
    if needs_write {
        std::fs::write(path, cap).expect("failed to write capabilities");
    }

    tauri_build::build();
}

#[cfg(target_os = "macos")]
fn add_xcode_clang_runtime_search_path() {
    let Ok(output) = std::process::Command::new("xcrun")
        .args(["--find", "clang"])
        .output()
    else {
        return;
    };
    if !output.status.success() {
        return;
    }

    let clang = String::from_utf8_lossy(&output.stdout);
    let Some(toolchain_dir) = std::path::Path::new(clang.trim()).ancestors().nth(3) else {
        return;
    };
    let clang_lib_dir = toolchain_dir.join("usr/lib/clang");
    let Ok(entries) = std::fs::read_dir(clang_lib_dir) else {
        return;
    };

    let mut runtime_dirs: Vec<_> = entries
        .filter_map(|entry| {
            let dir = entry.ok()?.path().join("lib/darwin");
            if dir.join("libclang_rt.osx.a").exists() {
                Some(dir)
            } else {
                None
            }
        })
        .collect();
    runtime_dirs.sort();

    if let Some(dir) = runtime_dirs.last() {
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
}
