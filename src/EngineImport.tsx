import { useRef, useState } from "react";
import { installEngine, previewEngineImport } from "./api";
import { Glyph } from "./Glyph";
import { argument, displayCommand } from "./commandDisplay";
import type { EngineControl, EngineImportPreview } from "./types";

function controlArgument(control: EngineControl) {
  if (control.type === "boolean") return "· switch";
  if (control.type === "choice") return `<${control.options.map(argument).join(" | ")}>`;
  const parts: string[] = [control.type];
  if (control.min !== undefined) parts.push(`min ${control.min}`);
  if (control.max !== undefined) parts.push(`max ${control.max}`);
  return `<${parts.join(", ")}>`;
}

export function ImportReview({ preview }: { preview: EngineImportPreview }) {
  const { id, engine, plan, warnings } = preview;
  const cli = engine.cli;
  if (!cli) return <p role="alert">Missing launch arguments in this definition.</p>;
  const optional = (cli.optionalArgs ?? []).map(([flag, token]) => `${argument(flag)} ${token}`);
  if (cli.kvPoolFlag) optional.push(`${argument(cli.kvPoolFlag)} <tokens | full>`);
  for (const control of cli.controls ?? []) {
    const { when } = control;
    const details = [argument(control.label)];
    if (control.type === "choice" && control.omit !== undefined)
      details.push(`omit flag for ${argument(control.omit)}`);
    if (when) {
      const compare = "equals" in when ? `= ${argument(String(when.equals))}`
        : `≠ ${argument(String(when.notEquals))}`;
      details.push(`when ${when.control} ${compare}`);
      if ("inactiveValue" in control) details.push(`otherwise ${control.inactiveValue}`);
    }
    optional.push(`${argument(control.flag)} ${controlArgument(control)} · ${details.join(" · ")}`);
  }
  return <>
    <div className="engine-import-summary">
      <Glyph name={cli.docker ? "models" : "terminal"} size={20} />
      <div><h3>{id}</h3>
        <p>{cli.docker ? <>Docker · <code>{cli.docker.image}</code>{cli.docker.gpu && " · GPU access"}</>
          : <>Native · <code>{cli.env}</code></>} · .{cli.extension}</p>
      </div>
    </div>
    <div>
      <strong>Sample launch</strong>
      <p>Uses example paths and default settings. Nothing runs during import.</p>
      <pre>{displayCommand(plan)}</pre>
      {plan.workingDir && <p>Working directory · <code>{plan.workingDir}</code></p>}
    </div>
    {optional.length > 0 && <div>
      <strong>Optional arguments</strong>
      <pre>{optional.join("\n")}</pre>
    </div>}
    {[...new Set(warnings)].map(warning => <p role="alert" key={warning}>{warning}</p>)}
  </>;
}

export function EngineImport({ canConfigure, onInstalled, onClose }: {
  canConfigure: boolean;
  onInstalled: (ids: string[]) => void;
  onClose: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [name, setName] = useState("");
  const [review, setReview] = useState<{ source: string; preview: EngineImportPreview }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [added, setAdded] = useState(false);

  async function read(file: File) {
    setName(file.name);
    setReview(undefined);
    setError("");
    setBusy(true);
    try {
      if (!/\.json$/i.test(file.name)) throw "Choose a JSON engine definition.";
      if (file.size > 256 * 1024) throw "Choose a definition of 256 KiB or less.";
      const source = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
      setReview({ source, preview: await previewEngineImport(source) });
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function install() {
    if (!review || !canConfigure || busy) return;
    setBusy(true);
    setError("");
    try {
      // Install exactly what was reviewed, even if the original file has changed.
      onInstalled(await installEngine(review.source));
      setAdded(true);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  return <dialog className="preset-dialog engine-import" aria-labelledby="engine-import-title"
    ref={node => { if (node && !node.open) node.showModal(); }} onClose={onClose}
    onCancel={event => { if (busy) event.preventDefault(); }}>
    <div className="preset-dialog-header">
      <h2 id="engine-import-title"><Glyph name={added ? "check" : "engines"} size={21} />
        {added ? "Engine added" : "Add engine"}</h2>
      <button type="button" className="preset-close" aria-label="Close" disabled={busy} onClick={onClose}>×</button>
    </div>
    <div className="engine-import-body">
      {added && review ? <p role="status">
        Close and relaunch Inference Host to load <strong>{review.preview.id}</strong>.{" "}
        {review.preview.engine.cli?.docker ? "Make sure the Docker image is available locally."
          : <>Then choose the server executable in <strong>Local setup</strong>.</>}
      </p> : <>
        <div className="engine-import-file">
          <input type="file" accept=".json" hidden ref={input} onChange={event => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file) void read(file);
          }} />
          <span>{name || "Choose an engine definition to review."}</span>
          <button type="button" className="manage-engines" disabled={busy} onClick={() => input.current?.click()}>
            {review ? "Change file" : "Choose JSON file"}
          </button>
        </div>
        {review && <>
          <ImportReview preview={review.preview} />
          <details><summary>Original JSON</summary><pre>{review.source}</pre></details>
        </>}
        <p>Definitions control how your server starts. Only add files from sources you trust.</p>
        {error && <p role="alert">{error}</p>}
        {!canConfigure && <p role="alert">Stop the runtime before adding an engine.</p>}
      </>}
    </div>
    <div className="preset-dialog-actions">
      <button type="button" className="manage-engines" disabled={busy} onClick={onClose}>{added ? "Done" : "Cancel"}</button>
      {!added && review?.preview.engine.cli && <button type="button" className="primary" disabled={!canConfigure || busy}
        onClick={() => void install()}>Trust and add</button>}
    </div>
  </dialog>;
}
