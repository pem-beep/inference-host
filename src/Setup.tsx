import { useEffect, useRef, useState } from "react";
import { pickSetupPath, saveSetup } from "./api";
import { enginePathKey } from "./runtimeSettings";
import { engineIds } from "./engines";
import { Glyph } from "./Glyph";
import type { BackendCapability, BootstrapData } from "./types";
import "./Setup.css";

type PathField = {
  env: string;
  label: string;
  folder?: boolean;
  hint: string;
};

function pathsFor(id: string, engine: BackendCapability): PathField[] {
  if (id === "Strata") {
    return [{ env: "STRATA_DIR", label: "Strata folder", folder: true, hint: "Choose the prepared Strata repository" }];
  }
  const paths: PathField[] = [
    { env: "LLM_MODEL_DIR", label: "Model folder", folder: true, hint: "Choose the folder containing your models" },
  ];
  const env = enginePathKey(id, engine);
  if (env) {
    const executable = id === "llama.cpp" ? "llama-server.exe" : id === "Infernix" ? "infernix-serve.exe"
      : id === "Basalt" ? "basalt.exe" : "the server .exe";
    paths.push({ env, label: "Server executable", hint: `Choose ${executable}` });
  }
  if (id === "llama.cpp") {
    paths.push({ env: "FAST_MTP_SERVER", label: "FastMTP executable", hint: "Choose a FastMTP build of llama-server.exe" });
  }
  return paths;
}

export function Setup({ data, initialBackend, onClose, onSaved }: {
  data: BootstrapData;
  initialBackend?: string;
  onClose: () => void;
  onSaved: (backend: string) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const engineSelect = useRef<HTMLSelectElement>(null);
  const ids = engineIds(data.capabilities);
  const [backend, setBackend] = useState(() => {
    if (initialBackend && ids.includes(initialBackend)) return initialBackend;
    const configured = ids.find(id => pathsFor(id, data.capabilities[id]).some(path => data.enginePaths?.[path.env]?.exists));
    return configured ?? (ids.includes("llama.cpp") ? "llama.cpp" : ids[0]);
  });
  const [edits, setEdits] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const engine = data.capabilities[backend];
  const fields = pathsFor(backend, engine);
  const locked = (env: string) => data.lockedKeys?.includes(env);
  const readOnly = locked("LLM_CONTROL_SETTINGS");
  const original = (env: string) => env === "LLM_MODEL_DIR" ? data.modelDir : data.enginePaths?.[env]?.path ?? "";
  const changed = fields.filter(({ env }) => !locked(env) && edits[env] !== undefined && edits[env] !== original(env));

  useEffect(() => {
    if (dialog.current && !dialog.current.open) {
      dialog.current.showModal();
      engineSelect.current?.focus();
    }
  }, []);

  function edit(env: string, value: string) {
    setError("");
    setEdits(previous => ({ ...previous, [env]: value }));
  }

  async function browse(path: PathField) {
    setBusy(true);
    setError("");
    try {
      const selected = await pickSetupPath(!!path.folder);
      if (selected) edit(path.env, selected);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function save() {
    if (busy || readOnly || !changed.length) return;
    const needs = (key: string) => !(edits[key]?.trim() || data.enginePaths?.[key]?.exists);
    if (backend !== "Strata" && data.modelDirExists === false && !edits.LLM_MODEL_DIR?.trim()) {
      setError("Choose an existing model folder.");
      return;
    }
    const key = enginePathKey(backend, engine);
    if (key && needs(key) && !(backend === "llama.cpp" && !needs("FAST_MTP_SERVER"))) {
      setError(backend === "Strata" ? "Choose your Strata folder." : "Choose the server executable.");
      return;
    }
    const changes: Record<string, string> = {};
    for (const { env, label, folder } of changed) {
      const value = edits[env].trim();
      if (!/^(?:[a-z]:[\\/]|[\\/]{2})/i.test(value) || (!folder && !/\.exe$/i.test(value))) {
        setError(`${label} requires a full path to ${folder ? "a folder" : "an .exe file"}.`);
        return;
      }
      changes[env === "LLM_MODEL_DIR" ? "model_dir" : env.toLowerCase()] = value;
    }
    setBusy(true);
    setError("");
    try {
      await saveSetup(changes);
      await onSaved(backend);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  function pathInput(field: PathField) {
    const { env, label, hint } = field;
    const value = edits[env] ?? original(env);
    const exists = env === "LLM_MODEL_DIR" ? data.modelDirExists : data.enginePaths?.[env]?.exists;
    const missing = value === original(env) && exists === false;
    const id = `setup-${env}`;
    return <div key={env} className="field">
      <span>
        <label htmlFor={id}>{label}</label>
        {locked(env) ? <small>Set by <code>{env}</code></small>
          : missing ? <small className="setup-missing">Path not found</small>
          : env === "LLM_MODEL_DIR" && <small>Shared across engines</small>}
      </span>
      <div className="setup-path">
        <input id={id} value={value} placeholder={hint} spellCheck={false} autoComplete="off"
          readOnly={readOnly || locked(env)} onChange={event => edit(env, event.target.value)} />
        <button type="button" disabled={readOnly || locked(env)} aria-label={`Browse for ${label.toLowerCase()}`}
          onClick={() => void browse(field)}>Browse</button>
      </div>
    </div>;
  }

  return <dialog ref={dialog} className="preset-dialog setup-dialog" aria-labelledby="setup-title"
    onClose={onClose} onCancel={event => { if (busy) event.preventDefault(); }}>
    <form onSubmit={event => { event.preventDefault(); void save(); }}>
      <div className="preset-dialog-header">
        <h2 id="setup-title"><Glyph name="sliders" size={21} /> Local setup</h2>
        <button className="preset-close" type="button" aria-label="Close setup" disabled={busy}
          onClick={() => dialog.current?.close()}>×</button>
      </div>
      <fieldset disabled={busy}>
        <label className="field">
          <span>Engine <small>{engine.summary}</small></span>
          <select ref={engineSelect} aria-label="Engine" value={backend} onChange={event => { setBackend(event.target.value); setError(""); }}>
            {ids.map(id => <option key={id}>{id}</option>)}
          </select>
        </label>
        {fields.map(field => field.env === "FAST_MTP_SERVER"
          ? <details key={field.env} open={!!original(field.env)}>
              <summary>FastMTP <small>Optional</small></summary>
              {pathInput(field)}
            </details>
          : pathInput(field))}
        {backend === "NInfer" && !data.ninferDocker && <p>Configure <code>ninfer_image</code>, <code>ninfer_volume</code> and <code>ninfer_helper_image</code> in <code>settings.local.toml</code>, then reopen Inference Host.</p>}
        {(engine.cli?.docker || (backend === "NInfer" && data.ninferDocker)) && <p>Docker image <code>{engine.cli?.docker?.image ?? data.ninferDocker?.image}</code></p>}
        {backend === "Strata" && <p>Choose the prepared repository containing your <code>strata-*.json</code> files.</p>}
        {readOnly && <p role="status">Edit the file selected by <code>LLM_CONTROL_SETTINGS</code> and reopen Inference Host.</p>}
        {error && <p className="setup-warning" role="alert">{error}</p>}
      </fieldset>
      <div className="runtime-actions preset-dialog-actions">
        {!readOnly && <small>Saving rescans your models.</small>}
        <button type="button" disabled={busy} onClick={() => dialog.current?.close()}>Cancel</button>
        <button type="submit" className="primary" disabled={busy || readOnly || !changed.length}>Save paths</button>
      </div>
    </form>
  </dialog>;
}
