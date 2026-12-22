import { useState } from "react";
import { engineIds } from "./engines";
import { Glyph } from "./Glyph";
import type { BootstrapData, RuntimeStatus } from "./types";

const key = "inference-host.hidden-engines.v1";

export function initialHidden(data: BootstrapData): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    if (Array.isArray(saved) && saved.every(id => typeof id === "string")) return saved;
  } catch { /* A restricted webview can still run with session preferences. */ }
  return data.presets.some(p => p.runtime.backend === "NInfer") ? [] : ["NInfer"];
}

export function activeBackend(status: RuntimeStatus) {
  return ["ready", "starting", "stopping", "connected"].includes(status.phase) ? status.backend : null;
}

// Filter only the presentation. Keep the full registry, presets and discovery data intact.
export function visibleData(data: BootstrapData, hidden: string[], pinned?: string | null): BootstrapData {
  const ids = engineIds(data.capabilities);
  const shown = ids.filter(id => id === pinned || !hidden.includes(id));
  if (!shown.length) shown.push(ids.includes("llama.cpp") ? "llama.cpp" : ids[0]);
  return {
    ...data,
    capabilities: Object.fromEntries(shown.map(id => [id, data.capabilities[id]])),
    models: Object.fromEntries(shown.map(id => [id, data.models[id]])),
  };
}

export function ManageEngines({ all, visible, active, disabled, onChange }: {
  all: BootstrapData;
  visible: BootstrapData;
  active: string | null;
  disabled: boolean;
  onChange: (hidden: string[]) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [chosen, setChosen] = useState<string[]>([]);
  const [sessionOnly, setSessionOnly] = useState(false);
  function save() {
    const hidden = engineIds(all.capabilities).filter(id => !chosen.includes(id) && id !== active);
    try {
      localStorage.setItem(key, JSON.stringify(hidden));
      setSessionOnly(false);
    } catch { setSessionOnly(true); }
    onChange(hidden);
    setEditing(false);
  }

  return <>
    <button className="manage-engines" type="button" disabled={disabled} onClick={() => {
      setChosen(engineIds(visible.capabilities));
      setEditing(true);
    }}><Glyph name="sliders" size={15} />Manage engines</button>
    {sessionOnly && <small role="status">Saved for this session only</small>}
    {editing && <dialog className="preset-dialog engine-picker" aria-labelledby="engine-picker-title"
      ref={node => { if (node && !node.open) node.showModal(); }} onClose={() => setEditing(false)}>
      <div className="preset-dialog-header">
        <h2 id="engine-picker-title">Manage engines</h2>
        <button className="preset-close" type="button" aria-label="Close" onClick={() => setEditing(false)}>×</button>
      </div>
      <p>Choose which engines appear in Runtime, Models and Engines. Hidden engines keep their files and presets.</p>
      {engineIds(all.capabilities).map(id => {
        const cap = all.capabilities[id];
        const checked = chosen.includes(id) || id === active;
        return <label key={id}>
          <input type="checkbox" checked={checked} disabled={id === active}
            onChange={() => setChosen(checked ? chosen.filter(item => item !== id) : [...chosen, id])} />
          <span><strong>{id}</strong><small>{id === "NInfer" ? (all.ninferDocker ? "Docker · " + all.ninferDocker.image : "Optional · Docker setup required") : cap.summary}</small></span>
          {id === active && <small>In use</small>}
        </label>;
      })}
      <div className="preset-dialog-actions">
        {!chosen.length && <small role="alert">Select at least one engine.</small>}
        <button type="button" className="primary" disabled={!chosen.length} onClick={save}>Save changes</button>
      </div>
    </dialog>}
  </>;
}
