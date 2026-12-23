//! Keep the native window alive until the user closes it. On Windows the
//! webview alone can be released while the window is minimized.
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, Window, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[derive(Default)]
pub(crate) struct Desktop {
    confirming: AtomicBool,
    #[cfg(windows)]
    minimized: AtomicBool,
    #[cfg(windows)]
    updating: std::sync::Mutex<()>,
}

#[cfg(target_os = "linux")]
fn has_tray() -> bool {
    // A successful icon registration alone doesn't guarantee that the desktop
    // has a panel capable of showing it (for example, GNOME without extensions).
    zbus::blocking::Connection::session()
        .ok()
        .and_then(|conn| {
            zbus::blocking::Proxy::new(
                &conn,
                "org.kde.StatusNotifierWatcher",
                "/StatusNotifierWatcher",
                "org.kde.StatusNotifierWatcher",
            )
            .ok()?
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .ok()
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn has_tray() -> bool {
    cfg!(windows)
}

pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    if has_tray() {
        // The taskbar remains usable even if the tray is unavailable.
        let _ = crate::tray::install(app.handle());
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn on_window_event(_: &Window, _: &WindowEvent) {}

#[cfg(windows)]
pub(crate) fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" || !matches!(event, WindowEvent::Resized(_)) {
        return;
    }
    let Ok(minimized) = window.is_minimized() else {
        return;
    };
    let desktop = window.state::<Desktop>();
    if desktop.minimized.swap(minimized, Ordering::AcqRel) == minimized {
        return;
    }
    // WebView2 creation can deadlock in a synchronous window event callback.
    let window = window.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = window.state::<Desktop>();
        let _guard = desktop.updating.lock().unwrap();
        if let Err(error) = sync_webview(&window)
            && matches!(window.is_minimized(), Ok(false))
        {
            window
                .dialog()
                .message(format!(
                    "Could not restore the interface. Minimize and restore to retry. {error}"
                ))
                .show(|_| {});
        }
    });
}

#[derive(Debug, PartialEq)]
#[cfg(any(windows, test))]
enum Action {
    Release,
    Recreate,
    Keep,
}

#[cfg(any(windows, test))]
fn transition(minimized: bool, attached: bool) -> Action {
    match (minimized, attached) {
        (true, true) => Action::Release,
        (false, false) => Action::Recreate,
        _ => Action::Keep,
    }
}

#[cfg(windows)]
fn sync_webview(window: &Window) -> tauri::Result<()> {
    // Recheck the current state after taking the lock. A quick minimize/restore
    // can finish before the first worker starts.
    let view = window.get_webview(window.label());
    match transition(window.is_minimized()?, view.is_some()) {
        Action::Release => view.unwrap().close()?,
        Action::Recreate => {
            let config = &window.config().app.windows[0];
            let view = window.add_child(
                tauri::webview::WebviewBuilder::from_config(config).auto_resize(),
                tauri::PhysicalPosition::new(0, 0),
                window.inner_size()?,
            )?;
            if window.is_focused()? {
                view.set_focus()?;
            }
        }
        Action::Keep => {}
    }
    Ok(())
}

pub(crate) fn show(app: &AppHandle) {
    #[cfg(windows)]
    let window = app.get_window("main");
    #[cfg(not(windows))]
    let window = app.get_webview_window("main");
    if let Some(window) = window {
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub(crate) fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let status = app.state::<crate::AppState>().runtime.status().await;
        if matches!(status.phase.as_str(), "stopped" | "connected") {
            app.exit(0);
            return;
        }
        if app
            .state::<Desktop>()
            .confirming
            .swap(true, Ordering::AcqRel)
        {
            return;
        }
        let handle = app.clone();
        app.dialog()
            .message("Quitting ends supervision without sending a stop request. To stop the server first, cancel and choose Stop runtime.")
            .title("Quit Inference Host?")
            .buttons(MessageDialogButtons::OkCancelCustom("Quit host".into(), "Cancel".into()))
            .show(move |confirmed| {
                if confirmed {
                    handle.exit(0);
                } else {
                    handle.state::<Desktop>().confirming.store(false, Ordering::Release);
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::{Action, transition};

    #[test]
    fn only_the_webview_follows_the_latest_minimize_state() {
        assert_eq!(transition(true, true), Action::Release);
        assert_eq!(transition(true, false), Action::Keep);
        assert_eq!(transition(false, false), Action::Recreate);
        assert_eq!(transition(false, true), Action::Keep);
    }
}
