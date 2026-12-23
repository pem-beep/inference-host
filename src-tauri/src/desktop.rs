//! The window is disposable. The event loop owns the runtime and tray.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Manager, RunEvent, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[derive(Default)]
pub(crate) struct Desktop {
    opening: Mutex<()>,
    confirming: AtomicBool,
    tray_active: AtomicBool,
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
    if has_tray() && crate::tray::install(app.handle()).is_ok() {
        app.state::<Desktop>()
            .tray_active
            .store(true, Ordering::Release);
    }
    Ok(())
}

fn stay_in_tray(tray_active: bool, exit_code: Option<i32>) -> bool {
    // Closing the last window has no exit code. Quit and restart have one.
    tray_active && exit_code.is_none()
}

pub(crate) fn on_event(app: &AppHandle, event: RunEvent) {
    if let RunEvent::ExitRequested { api, code, .. } = event {
        if stay_in_tray(
            app.state::<Desktop>().tray_active.load(Ordering::Acquire),
            code,
        ) {
            api.prevent_exit();
        }
    }
}

pub(crate) fn show(app: &AppHandle) {
    let app = app.clone();
    // WebView2 creation can deadlock in a synchronous Windows event handler.
    tauri::async_runtime::spawn_blocking(move || {
        let desktop = app.state::<Desktop>();
        let Ok(_opening) = desktop.opening.try_lock() else {
            return;
        };
        if let Err(error) = restore(&app) {
            app.dialog()
                .message(format!("Could not open Inference Host. {error}"))
                .show(|_| {});
        }
    });
}

fn restore(app: &AppHandle) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    let window = match app.get_webview_window(&config.label) {
        Some(window) => window,
        None => WebviewWindowBuilder::from_config(app, config)?.build()?,
    };
    if window.is_minimized()? {
        window.unminimize()?;
    }
    window.show()?;
    window.set_focus()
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
    use super::stay_in_tray;

    #[test]
    fn only_last_window_close_with_a_tray_keeps_the_host_alive() {
        assert!(stay_in_tray(true, None));
        assert!(!stay_in_tray(false, None));
        assert!(!stay_in_tray(true, Some(0)));
        assert!(!stay_in_tray(true, Some(1)));
    }
}
