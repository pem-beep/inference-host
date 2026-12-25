import { Glyph } from "../Glyph";
import { useEffect, useRef, useState } from "react";
import { controlActive, formatTokens, generationBinding, generationFields, kvSetting, runtimeBindings, speculationSetting } from "../runtimeSettings";
import type { BootstrapData, Backend, BackendCapability, GenerationSettings, Preset, RuntimeSettings } from "../types";
import { Panel } from "../ui";


function summary(runtime: RuntimeSettings, generation: GenerationSettings, cap: BackendCapability, name = false) {
  const bound = runtimeBindings(cap);
  return [
    name && runtime.model.replace(/\.[^.]+$/, ""),
    bound.context && formatTokens(runtime.context) + (name ? "" : " context"),
    bound.kv && runtime.kvType.toUpperCase(),
    runtime.backend === "Basalt" && (runtime.controls?.drafter || runtime.controls?.draftWindow) && speculationSetting(runtime, cap),
    (bound.spec || runtime.backend === "llama.cpp") && runtime.spec && runtime.spec !== "none" && runtime.spec.toUpperCase(),
    generationBinding(runtime, cap, "maxTokens").destination !== "Saved only" &&
      formatTokens(generation.maxTokens) + (name ? " out" : " output"),
  ].filter(Boolean).join(name ? " · " : " / ") || runtime.model;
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
  const bound = runtimeBindings(data.capabilities[r.backend]);
  const rows: [string, string][] = [
    ["Backend", r.backend], ["Model file", r.model], ["Model ID", r.modelId],
    ["Context", bound.context ? `${r.context.toLocaleString()} tokens` : "Engine managed"],
    [bound.multiplier ? "Context multiplier" : "Concurrency", bound.slots || bound.multiplier ? String(r.concurrency) : "Engine managed"],
    ["KV type", bound.kv ? r.kvType : "Engine managed"], ...(kv ? [[kv.label, kv.value] as [string, string]] : []),
    ["Speculation setting", speculationSetting(r, data.capabilities[r.backend],
      data.models[r.backend]?.find(model => model.file === r.model))],
  ];
  if (r.backend === "Basalt") rows.push(["Vision", String(r.controls?.vision ?? "Engine default (Off)")]);
  else if (["NInfer", "Infernix", "llama.cpp"].includes(r.backend)) rows.push(["Vision", r.vision ? "On" : "Off"]);
  if (r.backend === "Infernix") rows.push(["Token embeddings", r.embeddingHost ? "Host RAM" : "GPU / default"]);
  for (const [id, value] of Object.entries(r.controls ?? {})) {
    if (r.backend === "Basalt" && ["drafter", "draftWindow", "vision"].includes(id)) continue;
    const control = data.capabilities[r.backend].cli?.controls?.find(item => item.id === id);
    const inactive = control && !controlActive(control, r);
    const omitted = control?.type === "choice" && control.omit === value;
    const label = control ? `${control.label} · ${inactive ? "Inactive" : omitted ? "Flag omitted" : control.flag}` : `${id} · Unavailable`;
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

export function PresetsPanel({ data, backends, presets, baseline, presetName, onPresetNameChange, onSave, onRemove, onApply, runtime, generation, busy }: {
  baseline: Preset | null;
  data: BootstrapData;
  backends: Backend[];
  presets: Preset[]; presetName: string; onPresetNameChange: (name: string) => void; onSave: (expected: Preset | null) => void;
  onRemove: (expected: Preset) => void; onApply: (preset: Preset) => void; runtime: RuntimeSettings; generation: GenerationSettings;
  busy: boolean;
}) {
  const [folder, setFolder] = useState<Backend>(runtime.backend);
  useEffect(() => setFolder(runtime.backend), [runtime.backend]);
  const [selected, setSelected] = useState<Preset | null>(null);
  const visible = presets.filter((preset) => preset.runtime.backend === folder);
  const suggestion = summary(runtime, generation, data.capabilities[runtime.backend], true);
  const name = presetName.trim() || runtime.model;
  const existing = presets.find(
    (preset) => preset.runtime.backend === runtime.backend && preset.name === name,
  );
  const expected = baseline?.runtime.backend === runtime.backend && baseline.name === name ? baseline : null;
  const collision = !!existing && (!expected || !presetName.trim());
  const canSave = !busy && !!name && !collision;
  return (
    <Panel number="03" title="Saved presets">
      <nav className="preset-folders" aria-label="Configuration folders">
        {backends.map((backend) => <button type="button" key={backend} className={`preset-folder ${folder === backend ? "active" : ""}`} aria-pressed={folder === backend} onClick={() => setFolder(backend)}>{backend}<small>{presets.filter((preset) => preset.runtime.backend === backend).length}</small></button>)}
      </nav>
      <div className="preset-library">
        <section className="preset-list" aria-label={`${folder} configurations`}>
          {visible.length === 0 && <p className="empty">No {folder} presets saved yet.</p>}
          {visible.map((preset, index) => <article className="preset" key={`${preset.name}-${index}`}>
            <button type="button" className="preset-main" onClick={() => setSelected(preset)}>
              <Glyph name="presets" size={16} />
              <span className="preset-copy"><strong>{preset.name}</strong><small>{summary(preset.runtime, preset.generation, data.capabilities[folder])}</small></span><Glyph name="arrow" size={15} /></button>
            <button type="button" className="preset-delete" disabled={busy} onClick={() => { if (window.confirm(`Delete ${preset.runtime.backend} configuration “${preset.name}”?`)) onRemove(preset); }} aria-label={`Delete ${preset.name}`}><Glyph name="trash" size={15} /></button>
          </article>)}
        </section>
        <form id="preset-save" className="preset-save" onSubmit={(event) => {
          event.preventDefault();
          if (!canSave) return;
          setFolder(runtime.backend);
          onSave(expected);
        }}>
          <label className="preset-eyebrow" htmlFor="preset-name">Save to {runtime.backend}</label>
          <div className="preset-compose">
            <input id="preset-name" placeholder="Preset name" value={presetName} onChange={(event) => onPresetNameChange(event.target.value)} />
            <button type="submit" className="primary" disabled={!canSave}>{expected ? "Update" : "Save current"}</button>
          </div>
          {collision && <small role="status">A preset already uses this name. Enter a new name or load the preset to update it.</small>}
          {runtime.model && <button type="button" className="preset-suggest" onClick={() => onPresetNameChange(suggestion)}>Use suggested name</button>}
        </form>
      </div>
      {selected && <PresetDetails data={data} preset={selected} onClose={() => setSelected(null)} onApply={onApply} />}
    </Panel>
  );
}
