import { useEffect, useRef, useState } from "react";
import { pickSetupPath, saveSetup } from "./api";
import { enginePathKey, needsSetup } from "./runtimeSettings";
import { engineIds, modelFormats } from "./engines";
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
    { env: "INFERENCE_HOST_MODEL_DIR", label: "Model folder", folder: true, hint: "Choose the folder containing your models" },
  ];
  const env = enginePathKey(id, engine);
  if (env) {
    paths.push({ env, label: "Server executable", hint: "Choose the server executable" });
  }
  if (id === "llama.cpp") {
    paths.push({ env: "FAST_MTP_SERVER", label: "FastMTP executable", hint: "Choose a FastMTP build of llama-server" });
  }
  return paths;
}

function originalPath(data: BootstrapData, env: string) {
  if (env !== "INFERENCE_HOST_MODEL_DIR") return data.enginePaths?.[env]?.path ?? "";
  // A default directory that hasn't been created yet is not a user error.
  return needsSetup(data) && data.modelDirExists === false && !data.lockedKeys?.includes(env) ? "" : data.modelDir;
}

// Edits belong to the whole dialog. The engine picker only changes which fields are visible.
export function changedPaths(data: BootstrapData, edits: Record<string, string>) {
  const fields = new Map<string, PathField>();
  for (const [id, engine] of Object.entries(data.capabilities)) {
    for (const field of pathsFor(id, engine)) {
      const { env } = field;
      if (edits[env] === undefined || data.lockedKeys?.includes(env)) continue;
      if (edits[env] !== originalPath(data, env)) fields.set(env, field);
    }
  }
  return [...fields.values()];
}

function ServerGuide({ backend }: { backend: string }) {
  const releases = "https://github.com/ggml-org/llama.cpp/releases";
  const [copy, setCopy] = useState<"idle" | "copied" | "manual">("idle");
  async function copyLink() {
    try {
      await navigator.clipboard.writeText(releases);
      setCopy("copied");
    } catch {
      setCopy("manual");
    }
  }
  return <div className="setup-guide">
    <Glyph name="runtime" size={19} />
    <div>
      <strong>Server and model files are separate downloads</strong>
      <p>Get the {backend} build for your hardware. Keep the server and its libraries together.</p>
      {backend === "llama.cpp" && (copy === "manual"
        ? <code role="status">{releases}</code>
        : <button type="button" onClick={copyLink} title={releases} aria-live="polite">
            <Glyph name={copy === "copied" ? "check" : "copy"} size={14} />
            {copy === "copied" ? "Link copied" : "Copy llama.cpp releases link"}
          </button>)}
    </div>
  </div>;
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
  const firstRun = needsSetup(data);
  const fields = pathsFor(backend, engine);
  const locked = (env: string) => data.lockedKeys?.includes(env);
  const readOnly = locked("INFERENCE_HOST_SETTINGS");
  const original = (env: string) => originalPath(data, env);
  const changed = changedPaths(data, edits);
  const editingCurrent = changed.some(({ env }) => fields.some(field => field.env === env));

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
    if (editingCurrent && backend !== "Strata" && data.modelDirExists === false && !edits.INFERENCE_HOST_MODEL_DIR?.trim()) {
      setError(locked("INFERENCE_HOST_MODEL_DIR")
        ? "Set INFERENCE_HOST_MODEL_DIR to an existing folder, then quit and relaunch Inference Host."
        : "Choose the folder containing your model files.");
      return;
    }
    const key = enginePathKey(backend, engine);
    if (editingCurrent && key && needs(key) && !(backend === "llama.cpp" && !needs("FAST_MTP_SERVER"))) {
      setError(locked(key) ? `Update ${key} in your environment, then quit and relaunch Inference Host.`
        : backend === "Strata" ? "Choose your Strata folder." : "Choose the server executable.");
      return;
    }
    const changes: Record<string, string> = {};
    for (const { env, label } of changed) {
      const value = edits[env].trim();
      if (!value) {
        setError(`Choose a path for ${label} (${env}).`);
        return;
      }
      changes[env === "INFERENCE_HOST_MODEL_DIR" ? "model_dir" : env.toLowerCase()] = value;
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
    const exists = env === "INFERENCE_HOST_MODEL_DIR" ? data.modelDirExists : data.enginePaths?.[env]?.exists;
    const missing = value && value === original(env) && exists === false;
    const id = `setup-${env}`;
    return <div key={env} className="field">
      <span>
        <label htmlFor={id}>{label}</label>
        {locked(env) ? <small className={missing ? "setup-missing" : ""}>{missing && "Path not found · "}{env === "INFERENCE_HOST_MODEL_DIR" ? "Override with" : "Set by"} <code>{env}</code></small>
          : missing ? <small className="setup-missing">Path not found</small>
          : env === "INFERENCE_HOST_MODEL_DIR" ? <small>{firstRun
            ? `${modelFormats(backend, engine).join(" or ")} · Top level only`
            : "Shared across engines"}</small>
          : firstRun && env === "LLAMA_SERVER" && <small>llama-server.exe or llama-server</small>}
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
        {firstRun && fields.some(field => !field.folder) && <ServerGuide key={backend} backend={backend} />}
        {fields.map(field => field.env === "FAST_MTP_SERVER"
          ? <details key={field.env} open={!!original(field.env)}>
              <summary>FastMTP <small>Optional</small></summary>
              {pathInput(field)}
            </details>
          : pathInput(field))}
        {backend === "NInfer" && !data.ninferDocker && <p>Configure <code>ninfer_image</code>, <code>ninfer_volume</code> and <code>ninfer_helper_image</code> in <code>settings.local.toml</code>, then quit and relaunch Inference Host.</p>}
        {(engine.cli?.docker || (backend === "NInfer" && data.ninferDocker)) && <p>Docker image <code>{engine.cli?.docker?.image ?? data.ninferDocker?.image}</code></p>}
        {backend === "Strata" && <p>Choose the prepared repository containing your <code>strata-*.json</code> files.</p>}
        {readOnly && <p role="status">Edit the custom settings file or change <code>INFERENCE_HOST_SETTINGS</code>, then quit and relaunch Inference Host.</p>}
        {error && <p className="setup-warning" role="alert">{error}</p>}
      </fieldset>
      <div className="runtime-actions preset-dialog-actions">
        {!readOnly && <small>{changed.some(({ env }) => !fields.some(field => field.env === env))
          ? "Saving includes edits for other engines."
          : firstRun ? "Save paths, then select a model in Runtime." : "Saving rescans your models."}</small>}
        <button type="button" disabled={busy} onClick={() => dialog.current?.close()}>{firstRun ? "Set up later" : "Cancel"}</button>
        <button type="submit" className="primary" disabled={busy || readOnly || !changed.length}>Save paths</button>
      </div>
    </form>
  </dialog>;
}
