#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// WebKitGTK settings that keep the window from staying blank or flickering on
/// some Wayland compositors (Hyprland, Sway) and GPU drivers (NVIDIA).
/// A value the user already set always wins.
fn linux_display_defaults() {
    #[cfg(target_os = "linux")]
    {
        let set = |k: &str, v: &str| {
            if std::env::var_os(k).is_none() {
                std::env::set_var(k, v);
            }
        };
        // The DMA-BUF renderer is the usual cause of blank or white windows.
        set("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        // Prefer Wayland, fall back to X11 (XWayland, GNOME on Xorg, i3, XFCE…).
        set("GDK_BACKEND", "wayland,x11");
        if std::path::Path::new("/proc/driver/nvidia").exists() {
            set("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
            set("__NV_DISABLE_EXPLICIT_SYNC", "1");
        }
    }
}

fn main() {
    // `mnemosyne push …`, or `mnemo push …` through the mnemo link: no window.
    let args: Vec<String> = std::env::args().collect();
    let prog = args.first().and_then(|a| std::path::Path::new(a).file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if mnemosyne_lib::host_call(&args) {
        std::process::exit(mnemosyne_lib::host_cli());
    }
    if args.get(1).map(String::as_str) == Some("push") {
        // A Windows GUI program has no console of its own: borrow the one it was typed in.
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
        }
        std::process::exit(mnemosyne_lib::push_cli(&args[2..]));
    }
    if prog == "mnemo" {
        eprintln!("Usage: mnemo push …   (mnemo push --help)");
        std::process::exit(2);
    }
    linux_display_defaults();
    mnemosyne_lib::run()
}
