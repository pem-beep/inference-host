//! One in-memory draft survives destruction of the main WebView. It is never
//! saved in the preset store and is discarded when the host exits.
use crate::domain::Preset;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    tab: String,
    preset: Preset,
    baseline: Option<Preset>,
    launch_id: Option<u64>,
}

#[derive(Default)]
pub struct Editor(Mutex<Session>);

#[derive(Clone, Default, Serialize)]
pub struct Session {
    epoch: u32,
    #[serde(skip)]
    revision: u32,
    draft: Option<Draft>,
}

impl Session {
    fn open(&mut self) -> Self {
        self.epoch += 1;
        self.revision = 0;
        self.clone()
    }

    fn remember(&mut self, epoch: u32, revision: u32, draft: Draft) {
        // Ignore delayed edits from an old window or an earlier keystroke.
        if epoch == self.epoch && revision > self.revision {
            self.revision = revision;
            self.draft = Some(draft);
        }
    }
}

#[tauri::command]
pub fn open_editor(editor: tauri::State<'_, Editor>) -> Session {
    editor.0.lock().unwrap().open()
}

#[tauri::command]
pub fn remember_editor(editor: tauri::State<'_, Editor>, epoch: u32, revision: u32, draft: Draft) {
    editor.0.lock().unwrap().remember(epoch, revision, draft);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_edit_from_the_current_window_survives() {
        let draft = |name: &str| -> Draft {
            serde_json::from_value(serde_json::json!({
                "launchId": 7, "tab": "models",
                "preset": {
                    "schemaVersion": 1, "name": name,
                    "runtime": {
                        "backend": "Example", "model": "m.gguf", "modelId": "m",
                        "context": 8192, "concurrency": 1, "kvType": "f16", "controls": {"threads": 8}
                    },
                    "generation": serde_json::from_str::<serde_json::Value>(
                        include_str!("../../src/generationDefaults.json")
                    ).unwrap()
                }
            })).unwrap()
        };
        let mut session = Session::default();
        let first = session.open();
        assert!(first.draft.is_none());
        let mut edit = draft("latest");
        edit.baseline = Some(draft("original").preset);
        session.remember(first.epoch, 2, edit);
        session.remember(first.epoch, 1, draft("older"));
        let second = session.open();
        let restored = second.draft.unwrap();
        assert_eq!(restored.tab, "models");
        assert_eq!(restored.launch_id, Some(7));
        assert_eq!(restored.baseline.unwrap().name, "original");
        let selected = restored.preset;
        assert_eq!(selected.name, "latest");
        assert_eq!(selected.runtime.controls["threads"], 8);
        session.remember(second.epoch, 1, draft("new window"));
        session.remember(first.epoch, 3, draft("old window"));
        assert_eq!(session.open().draft.unwrap().preset.name, "new window");
    }
}
