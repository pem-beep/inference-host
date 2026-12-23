//! The tray belongs to the host, so it remains usable without a webview.
use tauri::{
    AppHandle, Listener,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
};

const OPEN: &str = "tray-open";
const QUIT: &str = "tray-quit";

// Never put model filenames, presets or error details in shell notifications.
fn status_line(payload: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Status {
        phase: String,
        backend: Option<String>,
    }
    let status: Status = serde_json::from_str(payload).ok()?;
    let phase = match status.phase.as_str() {
        "starting" => "Starting",
        "ready" => "Ready",
        "stopping" => "Stopping",
        "failed" => "Failed",
        "stopped" => return Some("Stopped".into()),
        "connected" => return Some("Connected to external server".into()),
        _ => return None,
    };
    let backend = status
        .backend
        .filter(|id| id.len() <= 64 && crate::engines::registry().contains_key(id));
    Some(match backend {
        Some(id) => format!("{phase} · {id}"),
        None => phase.into(),
    })
}

pub(crate) fn install(app: &AppHandle) -> tauri::Result<()> {
    let icon = app
        .default_window_icon()
        .ok_or_else(|| std::io::Error::other("Missing tray icon"))?;
    let status = MenuItem::new(app, "Checking runtime…", false, None::<&str>)?;
    let open = MenuItem::with_id(app, OPEN, "Open Inference Host", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit Inference Host", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &separator, &open, &quit])?;
    let builder = TrayIconBuilder::with_id("inference-host")
        .icon(icon.clone())
        .tooltip("Inference Host")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => crate::desktop::show(app),
            QUIT => crate::desktop::quit(app),
            _ => {}
        });

    #[cfg(windows)]
    let builder = builder
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::desktop::show(tray.app_handle());
            }
        });
    let tray = builder.build(app)?;
    app.listen("runtime-status", move |event| {
        let Some(text) = status_line(event.payload()) else {
            return;
        };
        // Do not wait for the UI thread while the runtime is emitting an event.
        let item = status.clone();
        let icon = tray.clone();
        let _ = tray.app_handle().run_on_main_thread(move || {
            let _ = item.set_text(&text);
            let _ = icon.set_tooltip(Some(format!("Inference Host · {text}")));
        });
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::status_line;

    #[test]
    fn label_shows_only_phase_and_recognized_engine() {
        for (phase, label) in [
            ("starting", "Starting"),
            ("ready", "Ready"),
            ("stopping", "Stopping"),
            ("failed", "Failed"),
        ] {
            let status = crate::domain::RuntimeStatus {
                phase: phase.into(),
                backend: Some("Basalt".into()),
                model: Some("private.basalt".into()),
                message: "private details".into(),
                ..Default::default()
            };
            assert_eq!(
                status_line(&serde_json::to_string(&status).unwrap()),
                Some(format!("{label} · Basalt"))
            );
        }
        assert_eq!(
            status_line(r#"{"phase":"ready","backend":"folder/name"}"#).as_deref(),
            Some("Ready")
        );
    }

    #[test]
    fn external_and_idle_states_omit_identifiers_and_ignore_invalid_updates() {
        let status = serde_json::to_string(&crate::domain::RuntimeStatus::default()).unwrap();
        assert_eq!(status_line(&status).as_deref(), Some("Stopped"));
        assert_eq!(
            status_line(r#"{"phase":"connected","model":"secret"}"#).as_deref(),
            Some("Connected to external server")
        );
        assert_eq!(status_line(r#"{"phase":"unknown"}"#), None);
        assert_eq!(status_line("{"), None);
    }
}
