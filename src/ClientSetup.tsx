import { useEffect, useRef, useState } from "react";
import { connection, recipes, servedModels } from "./clientConfigs";
import { Glyph } from "./Glyph";
import type { RuntimeStatus } from "./types";

type ClientProps = { status: RuntimeStatus; contextBound: boolean };

export function ClientSetup({ status, contextBound }: ClientProps) {
  const [open, setOpen] = useState(false);
  return <>
    <button type="button" className="connect-client" onClick={() => setOpen(true)}>
      <Glyph name="terminal" size={16} /> Connect client
    </button>
    {open && <SetupDialog status={status} contextBound={contextBound} onClose={() => setOpen(false)} />}
  </>;
}

function SetupDialog({ status, contextBound, onClose }: ClientProps & { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [recipe, setRecipe] = useState(recipes[0]);
  const [ids, setIds] = useState<string[]>([]);
  const [selected, setSelected] = useState("");
  const [failed, setFailed] = useState(false);
  const preferred = status.preset?.runtime.modelId;

  useEffect(() => {
    if (dialog.current && !dialog.current.open) dialog.current.showModal();
  }, []);

  useEffect(() => {
    if (failed) return;
    let active = true;
    setIds([]);
    servedModels().then(models => {
      if (!active) return;
      setIds(models);
      setSelected(preferred && models.includes(preferred) ? preferred : models[0]);
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [failed, preferred]);

  return <dialog ref={dialog} className="preset-dialog client-dialog" aria-labelledby="connect-title" onClose={onClose}>
    <div className="preset-dialog-header">
      <h2 id="connect-title">Connect a client</h2>
      <button type="button" className="preset-close" aria-label="Close client setup" onClick={() => dialog.current?.close()}>×</button>
    </div>
    <p className="preset-dialog-intro">Copy a snippet or share the connection details with an agent. This dialog never writes files.</p>
    {failed ? <div className="runtime-actions">
      <p role="alert">Couldn’t verify a model at /v1/models. Check the local server and its browser access settings.</p>
      <button type="button" onClick={() => setFailed(false)}>Retry</button>
    </div> : !ids.length ? <p role="status">Checking served models…</p> : <>
      <div className="field-grid">
        <label className="field"><span>Client</span>
          <select value={recipe.label} onChange={event => setRecipe(recipes[event.target.selectedIndex])}>
            {recipes.map(item => <option key={item.label}>{item.label}</option>)}
          </select>
        </label>
        <label className="field"><span>Served model</span>
          <select value={selected} onChange={event => setSelected(event.target.value)}>
            {ids.map(id => <option key={id}>{id}</option>)}
          </select>
        </label>
      </div>
      <Snippet key={JSON.stringify([selected, recipe.label])} status={status} contextBound={contextBound} model={selected} recipe={recipe} />
    </>}
  </dialog>;
}

function Snippet({ status, contextBound, model, recipe }: ClientProps & {
  model: string; recipe: typeof recipes[number];
}) {
  const [feedback, setFeedback] = useState("");
  let info: ReturnType<typeof connection>;
  try { info = connection(status, model, contextBound); }
  catch (error) { return <p role="alert">{(error as Error).message}</p>; }
  const text = recipe.render(info);
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setFeedback("Copied");
    } catch {
      setFeedback("Select the text and copy manually.");
    }
  }
  return <>
    <div className="client-preview">
      <code>{recipe.destination}</code>
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: Keyboard users need to scroll long configuration snippets. */}
      <pre tabIndex={0}>{text}</pre>
    </div>
    <p className="client-hint">{recipe.hint} {recipe.placeholderKey ? "The key “local” is a placeholder." : ""}</p>
    <div className="runtime-actions client-actions">
      <small aria-live="polite">{feedback || (info.context ? "Limits from the running preset" : "No verified preset limits · omitted")}</small>
      <button type="button" onClick={copy}>
        <Glyph name={feedback === "Copied" ? "check" : "copy"} size={15} /> Copy snippet
      </button>
    </div>
  </>;
}
