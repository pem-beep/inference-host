import { useState } from "react";
import { loadBootstrap } from "./api";
import { DockerModels } from "./DockerModels";
import { engineIds } from "./engines";
import type { BootstrapData, RuntimeStatus } from "./types";

export default function Inventory({
  tab, data, status, onSelect, onDockerInventory, onDockerBusy, onCatalogueChanged,
}: {
  tab: "engines" | "models";
  data: BootstrapData;
  status: RuntimeStatus;
  onSelect: (backend: string, file?: string) => void;
  onDockerInventory: (names: string[] | null) => void;
  onDockerBusy: (busy: boolean) => void;
  onCatalogueChanged: (data: BootstrapData) => void;
}) {
  const [volume, setVolume] = useState(false);
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState("");
  const [error, setError] = useState("");
  const ids = engineIds(data.capabilities);
  const changeBusy = (value: boolean) => {
    setBusy(value);
    onDockerBusy(value);
  };
  const rescan = async () => {
    changeBusy(true);
    setError("");
    try {
      onCatalogueChanged(await loadBootstrap());
      onDockerInventory(null);
    } catch (reason) {
      setError(String(reason));
    } finally {
      changeBusy(false);
    }
  };
  const issues = data.engineWarnings.map((warning) => <p role="alert" key={warning}>{warning}</p>);

  if (tab === "engines") {
    return (
      <section className="inventory">
        <div className="inventory-head">
          <h2>Engines <small>{ids.length}</small></h2>
          <span>Choose an engine to configure its runtime</span>
        </div>
        {issues}
        {ids.map((id) => {
          const engine = data.capabilities[id];
          const cli = engine.cli;
          const count = data.models[id].length;
          return (
            <article className="inventory-row" key={id}>
              <div>
                <h3>{id}</h3>
                <small>{engine.summary}</small>
              </div>
              <div>
                <code>{cli?.docker?.image || cli?.env || (id === "NInfer" ? "ninfer:local" : id === "Strata" ? "STRATA_DIR" : "INFERNIX_SERVER")}</code>
                <small>{count} matching {count === 1 ? "model" : "models"} · KV {engine.kvTypes.join(" / ")}</small>
                {engine.setupError && <p role="status">{engine.setupError}</p>}
                <details>
                  <summary>Setup and defaults</summary>
                  <p>Context {engine.defaultContext ?? 65536} · Slots {engine.defaultConcurrency ?? 1} · KV {engine.defaultKvType} · Speculation {engine.defaultSpec}</p>
                  {cli?.docker ? (
                    <p>Install this image locally. Docker mounts the selected model read-only. GPU access {cli.docker.gpu ? "enabled" : "disabled"}.</p>
                  ) : cli?.env ? (
                    <p>Set <code>{cli.env.toLowerCase()}</code> in settings.local.toml to the executable path and reopen the panel.</p>
                  ) : (
                    <p>{id === "NInfer" ? "Start Docker Desktop and check the NInfer volume in Models." : "Set the corresponding path in settings.local.toml and reopen the panel."}</p>
                  )}
                  {cli && <code>{cli.args.join(" ")}</code>}
                </details>
              </div>
              <button type="button" onClick={() => onSelect(id)}>Configure →</button>
            </article>
          );
        })}
        <p>To add an engine, put its reviewed JSON definition in the folder set by <code>LLM_ENGINE_DIR</code> and restart the panel. Model counts reflect file matches, not a completed launch test.</p>
      </section>
    );
  }

  const files = new Map<string, string[]>();
  for (const id of ids) {
    for (const { file } of data.models[id]) {
      const matches = files.get(file) ?? [];
      matches.push(id);
      files.set(file, matches);
    }
  }
  const shown = [...files].filter(([file, matches]) =>
    [file, ...matches].some((item) => item.toLowerCase().includes(query.trim().toLowerCase())),
  ).sort(([a], [b]) => a.localeCompare(b));
  return (
    <section className="inventory">
      <div className="inventory-head">
        <h2>Models <small>{files.size} catalog files</small></h2>
        <div className="inventory-buttons">
          <button type="button" disabled={busy} aria-pressed={!volume} onClick={() => setVolume(false)}>Catalog</button>
          <button type="button" disabled={busy} aria-pressed={volume} onClick={() => setVolume(true)}>NInfer volume</button>
        </div>
      </div>
      {volume ? (
        <DockerModels active status={status} modelDir={data.modelDir}
          onInventory={onDockerInventory} onBusy={changeBusy}
          onChanged={async () => onCatalogueChanged(await loadBootstrap())} />
      ) : (
        <>
          <code>{data.modelDir}</code>
          <div className="inventory-buttons">
            <input type="search" placeholder="Filter by file or engine" aria-label="Filter models" value={query} onChange={(e) => setQuery(e.target.value)} />
            <button type="button" disabled={busy} onClick={() => void rescan()}>Rescan files</button>
          </div>
          {issues}
          {error && <p role="alert">{error}</p>}
          {shown.length === 0 && <p>{query ? "No matches for this filter." : "Place model files in the configured folder and rescan."}</p>}
          {shown.map(([file, matches]) => (
            <article className="inventory-row model-row" key={file}>
              <code>{file}</code>
              <div className="inventory-buttons">
                {matches.map((id) => (
                  <button type="button" key={id} disabled={busy} onClick={() => onSelect(id, file)}>{id} →</button>
                ))}
              </div>
            </article>
          ))}
          <p>Select an engine to prepare a configuration. NInfer uses its volume copy. Other Docker definitions mount the selected local file. Strata lists prepared configurations.</p>
        </>
      )}
    </section>
  );
}
