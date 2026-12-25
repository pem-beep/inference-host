import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { RuntimeStatus } from "./types";

type Model = { name: string; size: number; stamp: string };
type Inventory = { models: Model[]; consumers: string[] };
type Progress = { stage: string; done: number; total: number };
const size = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(2)} GiB`;

export function DockerModels({
  status,
  modelDir,
  volume,
  onInventory,
  onBusy,
  onChanged,
}: {
  status: RuntimeStatus;
  modelDir: string;
  volume: string;
  onInventory: (names: string[]) => void;
  onBusy: (busy: boolean) => void;
  onChanged: () => Promise<void>;
}) {
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [source, setSource] = useState("");
  const [removing, setRemoving] = useState<Model | null>(null);
  const [confirmation, setConfirmation] = useState("");
  const [progress, setProgress] = useState<Progress | null>(null);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const stopped = status.phase === "stopped" || status.phase === "failed";
  const blocked =
    busy || loading || !stopped || !inventory || inventory.consumers.length > 0;

  const refresh = useCallback(async (clearError = true) => {
    setRemoving(null);
    setConfirmation("");
    setLoading(true);
    if (clearError) setError("");
    try {
      if (!window.__TAURI_INTERNALS__)
        throw new Error("Open the desktop app to inspect Docker models.");
      const next = await invoke<Inventory>("docker_model_list");
      setInventory(next);
      onInventory(next.models.map((model) => model.name));
    } catch (reason) {
      setInventory(null);
      setError((current) =>
        clearError
          ? String(reason)
          : `${current}\nRefresh: ${String(reason)}`.trim(),
      );
    } finally {
      setLoading(false);
    }
  }, [onInventory]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function choose() {
    setError("");
    setBusy(true);
    onBusy(true);
    try {
      const path = await invoke<string | null>("docker_model_pick");
      if (path) {
        setSource(path);
        setRemoving(null);
        setMessage("");
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
      onBusy(false);
    }
  }

  async function operate(action: "add" | "remove") {
    setBusy(true);
    onBusy(true);
    setError("");
    setMessage("");
    setProgress({
      stage: "Checking Docker and running consumers",
      done: 0,
      total: 0,
    });
    let off: (() => void) | undefined;
    try {
      off = await listen<Progress>("docker-model-progress", (event) =>
        setProgress(event.payload),
      );
      if (action === "add") {
        await invoke("docker_model_add", { source });
        setSource("");
        setMessage(
          "Model added. Local and Docker copies verified. Select compatible settings in Runtime and test a response.",
        );
      } else {
        await invoke("docker_model_remove", { model: removing, confirmation });
        setMessage(`Removed ${removing?.name} from Docker volume ${volume}.`);
        setRemoving(null);
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      off?.();
      // Refresh even on failure: a local copy may have completed before a Docker error.
      await refresh(false);
      try {
        await onChanged();
      } catch (reason) {
        setError((current) =>
          `${current}\nCatalog refresh: ${String(reason)}`.trim(),
        );
      }
      setBusy(false);
      onBusy(false);
      setProgress(null);
    }
  }

  return (
    <section className="panel docker-models" aria-label="Docker Models">
      <header>
        <h2>NInfer storage</h2>
      </header>
      <div className="panel-body">
        <div className="docker-model-toolbar">
          <div>
            <strong>{volume}</strong>
            <p>
              Models stored in Docker. Adding or removing a model requires no
              image rebuild.
            </p>
          </div>
          <button type="button" disabled={busy || loading} onClick={() => void refresh()}>
            {loading ? "Refreshing…" : "Refresh"}
          </button>
          <button type="button"
            className="primary"
            disabled={blocked}
            onClick={() => void choose()}
          >
            Add model…
          </button>
        </div>
        {!stopped && (
          <p className="docker-model-notice">
            Stop inference in Runtime to add or remove models.
          </p>
        )}
        {!!inventory?.consumers.length && (
          <p className="docker-model-notice">
            Volume in use: {inventory.consumers.join(", ")}. Stop these
            containers before making changes.
          </p>
        )}
        {error && (
          <p className="storage-error" role="alert">
            {error}
          </p>
        )}
        {message && (
          <p className="docker-model-notice" role="status">
            {message}
          </p>
        )}
        {progress && (
          <div className="docker-model-progress" role="status">
            <span>{progress.stage}</span>
            <progress
              max={progress.total || 1}
              value={progress.total ? progress.done : undefined}
            />
            {progress.total > 0 && (
              <small>
                {size(progress.done)} / {size(progress.total)} ·{" "}
                {Math.min(
                  100,
                  Math.round((progress.done / progress.total) * 100),
                )}
                %
              </small>
            )}
            <small>
              Keep Inference Host open until the operation finishes.
            </small>
          </div>
        )}
        {source && (
          <div className="docker-model-confirm">
            <strong>Add this model?</strong>
            <p className="docker-model-path">{source}</p>
            <p>
              A matching copy is kept in {modelDir}. Existing files are never
              overwritten. Copies are verified before use.
            </p>
            <button type="button"
              className="primary"
              disabled={blocked}
              onClick={() => void operate("add")}
            >
              Copy and verify
            </button>
            <button type="button" disabled={busy} onClick={() => setSource("")}>
              Cancel
            </button>
          </div>
        )}
        {removing && (
          <fieldset
            className="docker-model-confirm"
            aria-label="Confirm model removal"
          >
            <strong className="docker-model-path">Delete {removing.name} from {volume}?</strong>
            <p>
              This permanently deletes {size(removing.size)}. This may be your only copy.
              Verify your backup first. Inference Host has not checked for one.
            </p>
            <label className="field">
              Type the full filename to confirm
              <input value={confirmation} disabled={blocked} autoComplete="off" spellCheck={false}
                onChange={event => setConfirmation(event.target.value)} />
            </label>
            <button type="button"
              className="docker-model-delete"
              disabled={blocked || confirmation !== removing.name}
              onClick={() => void operate("remove")}
            >
              Delete permanently
            </button>
            <button type="button" disabled={busy} onClick={() => setRemoving(null)}>
              Cancel
            </button>
          </fieldset>
        )}
        {inventory && (
          <>
            <div className="docker-model-summary">
              {inventory.models.length} models ·{" "}
              {size(
                inventory.models.reduce((sum, model) => sum + model.size, 0),
              )}
            </div>
            {inventory.models.length === 0 ? (
              <p className="empty">
                No .ninfer models in this volume. Add a local .ninfer artifact
                to get started.
              </p>
            ) : (
              <table className="docker-model-table">
                <thead>
                  <tr>
                    <th>Filename</th>
                    <th>Size</th>
                    <th>
                      <span className="docker-model-actions-label">
                        Actions
                      </span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {inventory.models.map((model) => (
                    <tr key={model.name}>
                      <td>{model.name}</td>
                      <td title={`${model.size.toLocaleString()} bytes`}>
                        {size(model.size)}
                        <small>{model.size.toLocaleString()} bytes</small>
                      </td>
                      <td>
                        <button type="button"
                          disabled={blocked}
                          aria-label={`Remove ${model.name}`}
                          onClick={() => {
                            setConfirmation("");
                            setRemoving(model);
                            setSource("");
                            setMessage("");
                          }}
                        >
                          Remove…
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </>
        )}
        <p className="storage-note">
          Accepts .ninfer artifacts supported by your installed engine. Hugging
          Face cache blobs must be identified by their original .ninfer
          filename. GGUF files stay in your model folder.
        </p>
      </div>
    </section>
  );
}
