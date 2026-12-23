import { Glyph } from "../Glyph";
import { useEffect, useRef, useState } from "react";
import { formatTokens, generationFields, kvSetting, speculationSetting } from "../runtimeSettings";
import type { BootstrapData, Backend, GenerationSettings, Preset, RuntimeSettings } from "../types";
import { Panel } from "../ui";


function suggestedName(runtime: RuntimeSettings, generation: GenerationSettings): string {
  const model = runtime.model.replace(/\.[^.]+$/, "");
  const spec = runtime.spec && runtime.spec !== "none" ? ` · ${runtime.spec.toUpperCase()}` : "";
  return `${model} · ${formatTokens(runtime.context)} · ${runtime.kvType.toUpperCase()}${spec} · ${formatTokens(generation.maxTokens)} out`;
}

function PresetDetails({ data, preset, onClose, onApply }: { data: BootstrapData; preset: Preset; onClose: () => void; onApply: (preset: Preset) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
  }, []);
  const r = preset.runtime;
  const g = preset.generation;
  const kv = kvSetting(r, data.capabilities[r.backend]);
  const rows: [string, string][] = [
    ["Backend", r.backend], ["Model file", r.model], ["Model ID", r.modelId],
    ["Context", `${r.context.toLocaleString()} tokens`], ["Concurrency", String(r.concurrency)],
    ["KV type", r.kvType], ...(kv ? [[kv.label, kv.value] as [string, string]] : []),
    ["Speculation setting", speculationSetting(r, data.capabilities[r.backend],
      data.models[r.backend]?.find(model => model.file === r.model))], ["Vision", r.vision ? "On" : "Off"],
    ["Token embeddings", r.backend === "Infernix" && r.embeddingHost ? "Host RAM" : "GPU / default"],
  ];
  for (const [id, value] of Object.entries(r.controls ?? {})) {
    const control = data.capabilities[r.backend].cli?.controls?.find(item => item.id === id);
    const label = control ? `${control.label} · ${control.flag}` : `${id} · Unavailable`;
    rows.push([label, typeof value === "boolean" ? (value ? "Send flag" : "Omit flag") : String(value)]);
  }
  for (const field of generationFields(r, data.capabilities[r.backend], g, data.piConfigured)) {
    if (field.destination === "Saved only") continue;
    const value = field.key === "maxTokens" ? `${g.maxTokens.toLocaleString()} tokens` : field.value;
    rows.push([field.label, `${value} · ${field.destination}`]);
  }
  return (
    <dialog ref={dialog} className="preset-dialog" aria-labelledby="preset-dialog-title" onClose={onClose}>
      <div className="preset-dialog-header"><h2 id="preset-dialog-title">{preset.name}</h2><button type="button" className="preset-close" onClick={onClose} aria-label="Close preset details">×</button></div>
      <p className="preset-dialog-intro">Saved settings · {r.backend}</p>
      <dl className="preset-details">{rows.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
      <div className="preset-dialog-actions"><button type="button" className="primary" onClick={() => { onApply(preset); onClose(); }}>Load configuration</button></div>
    </dialog>
  );
}

export function PresetsPanel({ data, backends, presets, presetName, onPresetNameChange, onSave, onRemove, onApply, runtime, generation, busy }: {
  data: BootstrapData;
  backends: Backend[];
  presets: Preset[]; presetName: string; onPresetNameChange: (name: string) => void; onSave: () => void;
  onRemove: (backend: Backend, name: string) => void; onApply: (preset: Preset) => void; runtime: RuntimeSettings; generation: GenerationSettings;
  busy: boolean;
}) {
  const [folder, setFolder] = useState<Backend>(runtime.backend);
  useEffect(() => setFolder(runtime.backend), [runtime.backend]);
  const [selected, setSelected] = useState<Preset | null>(null);
  const visible = presets.filter((preset) => preset.runtime.backend === folder);
  const suggestion = suggestedName(runtime, generation);
  const name = presetName.trim() || runtime.model;
  const replacesPreset = presets.some(
    (preset) => preset.runtime.backend === runtime.backend && preset.name === name,
  );
  return (
    <Panel number="03" title="Saved presets">
      <nav className="preset-folders" aria-label="Configuration folders">
        {backends.map((backend) => <button type="button" key={backend} className={`preset-folder ${folder === backend ? "active" : ""}`} aria-pressed={folder === backend} onClick={() => setFolder(backend)}>{backend}<small>{presets.filter((preset) => preset.runtime.backend === backend).length}</small></button>)}
      </nav>
      <div className="preset-library">
        <section className="preset-list" aria-label={`${folder} configurations`}>
          {visible.length === 0 && <p className="empty">No {folder} presets saved yet.</p>}
          {visible.map((preset) => <article className="preset" key={preset.name}>
            <button type="button" className="preset-main" onClick={() => setSelected(preset)}>
              <Glyph name="presets" size={16} />
              <span className="preset-copy"><strong>{preset.name}</strong><small>{formatTokens(preset.runtime.context)} context / {preset.runtime.kvType.toUpperCase()} / {formatTokens(preset.generation.maxTokens)} output{preset.runtime.spec && preset.runtime.spec !== "none" ? ` / ${preset.runtime.spec.toUpperCase()}` : ""}</small></span><Glyph name="arrow" size={15} /></button>
            <button type="button" className="preset-delete" disabled={busy} onClick={() => { if (window.confirm(`Delete ${preset.runtime.backend} configuration “${preset.name}”?`)) onRemove(preset.runtime.backend, preset.name); }} aria-label={`Delete ${preset.name}`}><Glyph name="trash" size={15} /></button>
          </article>)}
        </section>
        <form id="preset-save" className="preset-save" onSubmit={(event) => {
          event.preventDefault();
          if (busy || !name) return;
          setFolder(runtime.backend);
          onSave();
        }}>
          <label className="preset-eyebrow" htmlFor="preset-name">Save to {runtime.backend}</label>
          <div className="preset-compose">
            <input id="preset-name" placeholder="Preset name" value={presetName} onChange={(event) => onPresetNameChange(event.target.value)} />
            <button type="submit" className="primary" disabled={busy || !name}>{replacesPreset ? "Update" : "Save current"}</button>
          </div>
          {runtime.model && <button type="button" className="preset-suggest" onClick={() => onPresetNameChange(suggestion)}>Use suggested name</button>}
        </form>
      </div>
      {selected && <PresetDetails data={data} preset={selected} onClose={() => setSelected(null)} onApply={onApply} />}
    </Panel>
  );
}
