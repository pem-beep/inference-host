import { useState } from "react";
import { removeEngine } from "./api";
import { EngineImport } from "./EngineImport";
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

interface ManagerProps {
  all: BootstrapData;
  visible: BootstrapData;
  active: string | null;
  disabled: boolean;
  canConfigure: boolean;
  installed?: string[];
  onInstalled: (ids: string[]) => void;
  onChange: (hidden: string[]) => void;
}

export function ManageEngines(props: ManagerProps) {
  const { all, disabled, canConfigure, installed, onInstalled, onChange } = props;
  const [dialog, setDialog] = useState<"manage" | "import">();
  const [sessionOnly, setSessionOnly] = useState(false);
  const pending = installed && (installed.some(id => !all.installedEngines?.includes(id))
    || all.installedEngines?.some(id => !installed.includes(id)));
  function save(hidden: string[]) {
    try {
      localStorage.setItem(key, JSON.stringify(hidden));
      setSessionOnly(false);
    } catch { setSessionOnly(true); }
    onChange(hidden);
    setDialog(undefined);
  }

  return <>
    <button className="manage-engines" type="button" disabled={disabled} onClick={() => setDialog("manage")}>
      <Glyph name="sliders" size={15} />Manage engines</button>
    {installed && <button className="manage-engines" type="button" disabled={!canConfigure || disabled}
      title={canConfigure ? "Import a JSON definition" : "Stop the runtime to add an engine"}
      onClick={() => setDialog("import")}><Glyph name="engines" size={15} />Add engine</button>}
    {pending && <small className="engine-restart" role="status">Restart to apply</small>}
    {sessionOnly && <small role="status">Saved for this session only</small>}
    {dialog === "import" && <EngineImport canConfigure={canConfigure} onInstalled={onInstalled} onClose={() => setDialog(undefined)} />}
    {dialog === "manage" && <EnginePicker {...props} onChange={save} onClose={() => setDialog(undefined)} />}
  </>;
}

export function EnginePicker({ all, visible, active, installed, onInstalled, canConfigure, onChange, onClose }:
  ManagerProps & { onClose: () => void }) {
  const [chosen, setChosen] = useState(() => engineIds(visible.capabilities));
  const [removing, setRemoving] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const ids = engineIds(all.capabilities);
  const additions = installed?.filter(id => !ids.includes(id)) ?? [];

  async function remove() {
    if (!removing || !canConfigure || busy) return;
    setBusy(true);
    setError("");
    try {
      onInstalled(await removeEngine(removing));
      setRemoving(undefined);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  return <dialog className="preset-dialog engine-picker" aria-labelledby="engine-picker-title"
      ref={node => { if (node && !node.open) node.showModal(); }} onClose={onClose}
      onCancel={event => { if (busy) event.preventDefault(); }}>
      <div className="preset-dialog-header">
        <h2 id="engine-picker-title">{removing ? "Remove engine?" : "Manage engines"}</h2>
        <button className="preset-close" type="button" aria-label="Close" disabled={busy} onClick={onClose}>×</button>
      </div>
      {removing ? <>
        <p>This removes the imported definition for <strong>{removing}</strong>. Your presets, server and model files stay in place. Quit and relaunch to apply the change. If you have a tray icon, choose <strong>Quit Inference Host</strong> there.</p>
        {error && <p role="alert">{error}</p>}
        <div className="preset-dialog-actions">
          <button type="button" className="manage-engines" disabled={busy} onClick={() => setRemoving(undefined)}>Cancel</button>
          <button type="button" className="remove-definition" disabled={busy || !canConfigure}
            onClick={() => void remove()}>Remove definition</button>
        </div>
      </> : <>
        <p>Choose which engines appear in Runtime, Models and Engines. Hidden engines keep their files and presets.</p>
        {[...ids, ...additions].map(id => {
          const checked = chosen.includes(id) || id === active;
          const added = additions.includes(id);
          const imported = installed?.includes(id);
          const removed = all.installedEngines?.includes(id) && !imported;
          const summary = id === "NInfer"
            ? (all.ninferDocker ? `Docker · ${all.ninferDocker.image}` : "Optional · Docker setup required")
            : all.capabilities[id]?.summary;
          return <div className="engine-choice" key={id}>
            <label>
              <input type="checkbox" checked={added || checked} disabled={added || id === active}
                onChange={() => setChosen(checked ? chosen.filter(item => item !== id) : [...chosen, id])} />
              <span><strong>{id}</strong><small>
                {added ? "Added · restart to load" : removed ? "Removed · restart to unload" : summary}
              </small></span>
            </label>
            {id === active && <small>In use</small>}
            {imported && <button type="button" className="preset-delete" disabled={!canConfigure || id === active}
              aria-label={`Remove ${id} definition`} title={canConfigure ? "Remove imported definition" : "Stop the runtime to remove an engine"}
              onClick={() => { setError(""); setRemoving(id); }}><Glyph name="trash" size={16} /></button>}
          </div>;
        })}
        <div className="preset-dialog-actions">
          {!chosen.length && <small role="alert">Select at least one engine.</small>}
          <button type="button" className="primary" disabled={!chosen.length}
            onClick={() => onChange(ids.filter(id => !chosen.includes(id) && id !== active))}>Save changes</button>
        </div>
      </>}
    </dialog>;
}
