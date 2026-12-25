import { enginePathKey } from "./runtimeSettings";
import { engineReference } from "./engineAudit";
import { Glyph } from "./Glyph";
import { useState } from "react";
import { loadBootstrap } from "./api";
import { DockerModels } from "./DockerModels";
import { engineIds, modelFormats, previewCapabilities } from "./engines";
import type { BackendCapability, BootstrapData, ModelInfo, RuntimeSettings, RuntimeStatus } from "./types";

// Quantization tags describe filenames only. Never use them for launch decisions.
export function describeFile(file: string, bytes?: number | null) {
  const leaf = file.split(/[\\/]/).pop() ?? file;
  const stem = leaf.replace(/\.[^.]+$/, "");
  const quant = stem.match(/(?:^|[-_. ])((?:I?Q[2-8](?:_[0-9A-Z]+)*|NVFP4|BF16|FP16|INT[48]))(?=$|[-. ])/i)?.[1];
  const size = bytes == null ? null : bytes < 1048576 ? bytes.toLocaleString() + " B"
    : bytes < 1073741824 ? (bytes / 1048576).toFixed(1) + " MiB" : (bytes / 1073741824).toFixed(2) + " GiB";
  return { stem, quant, size };
}

export default function Inventory({
  tab, data, status, current, onSelect, onDockerInventory, onDockerBusy, onCatalogueChanged,
}: {
  tab: "engines" | "models";
  current?: RuntimeSettings;
  data: BootstrapData;
  status: RuntimeStatus;
  onSelect: (backend: string, file?: string) => void;
  onDockerInventory: (names: string[] | null) => void;
  onDockerBusy: (busy: boolean) => void;
  onCatalogueChanged: (data: BootstrapData) => void;
}) {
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
    return <div className="inventory">
      {issues}
      <EngineBrowser data={data} status={status} current={current} onSelect={onSelect} busy={busy}
        storage={data.ninferDocker && <DockerModels volume={data.ninferDocker.volume} status={status} modelDir={data.modelDir}
          onInventory={onDockerInventory} onBusy={changeBusy}
          onChanged={async () => onCatalogueChanged(await loadBootstrap())} />}
      />
    </div>;
  }

  const files = new Map<string, BootstrapData["models"][string]>();
  for (const id of ids) {
    for (const model of data.models[id]) {
      const { file } = model;
      const matches = files.get(file) ?? [];
      matches.push(model);
      files.set(file, matches);
    }
  }
  const shown = [...files].filter(([file, matches]) =>
    [file, ...matches.flatMap(m => [m.backend, m.label, m.id])].some((item) => item.toLowerCase().includes(query.trim().toLowerCase())),
  ).sort(([a], [b]) => a.localeCompare(b));
  return (
    <section className="inventory">
      <div className="inventory-head">
        <strong>{shown.length} of {files.size} {files.size === 1 ? "file" : "files"}</strong>
        <code className="catalog-dir">{data.modelDir}</code>
      </div>
      <div className="inventory-buttons">
        <input type="search" placeholder="Filter by file or engine" aria-label="Filter models" value={query} onChange={(e) => setQuery(e.target.value)} />
        <button type="button" disabled={busy} onClick={() => void rescan()}><Glyph name="refresh" size={15} />Rescan files</button>
      </div>
      {issues}
      {error && <p role="alert">{error}</p>}
      {shown.length === 0 && <p>{query ? "No matches for this filter." : "Place model files in the configured folder and rescan."}</p>}
      <div className="model-list">
        {shown.map(([file, matches]) => {
          const { stem, quant, size } = describeFile(file, matches[0].sizeBytes);
          const active = status.phase === "ready" && status.model === file && matches.some(m => m.backend === status.backend);
          return <article className="model-row" key={file}>
            <div>
              <h3>{matches[0].backend === "Strata" ? matches[0].label : stem}</h3>
              <code>{file}</code>
            </div>
            <div className="model-tags">
              {active && <span className="running-label">Running</span>}
              {quant && <span title="From filename only">{quant}</span>}
              {size && <span title="Local file size">{size}</span>}
            </div>
            <div className="inventory-buttons">
              {matches.map(({ backend }) => (
                <button type="button" key={backend} disabled={busy} onClick={() => onSelect(backend, file)}>{backend} <Glyph name="arrow" size={14} /></button>
              ))}
            </div>
          </article>;
        })}
      </div>
      <p>Select an engine to configure it. Quantization tags come from filenames.</p>
    </section>
  );
}

type EngineProps = {
  data: BootstrapData;
  status: RuntimeStatus;
  current?: RuntimeSettings;
  onSelect: (backend: string, file?: string) => void;
};

function EngineBrowser({ data, status, current, onSelect, busy, storage }: EngineProps & {
  busy: boolean;
  storage: React.ReactNode;
}) {
  const [showStorage, setShowStorage] = useState(false);
  const ids = engineIds(data.capabilities);
  const running = status.phase === "ready" ? status.backend : null;
  const [choice, setChoice] = useState(running ?? current?.backend);
  const id = choice && ids.includes(choice) ? choice : ids[0];
  if (!id) return <p>No engine definitions loaded.</p>;

  return <section className="panel engine-browser">
    <nav aria-label="Choose an engine" className="engine-nav">
      <div className="engine-nav-head"><span>Engine</span><span>Models</span></div>
      {ids.map(name => {
        const cap = data.capabilities[name];
        const docker = cap.cli?.docker || name === "NInfer";
        const count = data.models[name].length;
        return <button key={name} type="button" aria-pressed={name === id}
          disabled={busy} onClick={() => { setChoice(name); setShowStorage(false); }}>
          <Glyph name={docker ? "models" : name === "Strata" ? "sliders" : "terminal"} size={19} />
          <span><strong>{name}</strong>
            <small>{docker ? "Docker" : "Native"}</small>
          </span>
          {name === running && <span className="running-label">Running</span>}
          <b title={count + " matching files"}>{count}</b>
        </button>;
      })}
    </nav>
    <div className="engine-detail">
      {id === "NInfer" && data.ninferDocker && showStorage ? storage :
        <EngineDetail key={id} id={id} data={data} status={status} current={current} onSelect={onSelect} />}
      {id === "NInfer" && data.ninferDocker && <button type="button" className="storage-link" disabled={busy}
        aria-expanded={showStorage} onClick={() => setShowStorage(!showStorage)}>
        <Glyph name="models" />{showStorage ? "Back to NInfer" : "Manage Docker storage"}
      </button>}
    </div>
  </section>;
}

function EngineDetail({ id, data, status, current, onSelect }: EngineProps & { id: string }) {
  const models = data.models[id];
  const initialFile = current?.backend === id ? current.model : status.backend === id ? status.model : null;
  const [file, setFile] = useState(initialFile);
  const model = models.find(m => m.file === file) ?? models[0];

  return <article>
    <header>
      <h3>{id}</h3>
      <button className="primary" type="button" onClick={() => onSelect(id, model?.file)}>
        Configure in Runtime <Glyph name="arrow" size={15} />
      </button>
    </header>
    {id === "NInfer" && data.ninferDocker && <p>Local files need a matching copy in the <code>{data.ninferDocker.volume}</code> Docker volume.</p>}
    <fieldset>
      <legend><Glyph name="models" />Matching files</legend>
      {models.length ? <div className="engine-files">
        {models.map(item => {
          const { size } = describeFile(item.file, item.sizeBytes);
          return <label key={item.file}>
            <input type="radio" name="engine-file" checked={model.file === item.file}
              onChange={() => setFile(item.file)} />
            <span>{item.label || item.file}</span>
            {size && <small>{size}</small>}
          </label>;
        })}
      </div> : <p>No matches. Check the setup below, then rescan in Models.</p>}
    </fieldset>
    <Capabilities id={id} model={model} data={data} />
  </article>;
}

// Describe the host's bindings, never infer a running setting from a preset.
export function engineCapabilities(id: string, engine: BackendCapability, model?: ModelInfo) {
  const cli = engine.cli;
  const formats = modelFormats(id, engine);
  const kv = !cli || cli.args.includes("{kv}")
    ? engine.kvTypes.map(type => type.toUpperCase()) : [];
  const modes = cli?.controls?.find(c => c.id === "drafter");
  const methods = id === "Basalt" && modes?.type === "choice"
    ? modes.options.filter(mode => mode !== "off" && model?.canSelectDrafter)
      .map(mode => mode === "dflash2" ? "DFlash2" : mode.toUpperCase())
    : !cli || cli.args.includes("{spec}")
    ? engine.specOptions.filter(s => s !== "none").map(s => {
      switch (s) {
        case "mtp": case "mtp4": return "MTP";
        case "dflash": return "DFlash";
        case "dflash2": return "DFlash2";
        default: return s;
      }
    }) : [];
  const fast = id === "llama.cpp" && model?.acceleration === "FastMTP";
  const evidence = id === "Basalt" && model?.acceleration ? model.acceleration + " in pack"
    : fast ? model?.draftPresent === undefined ? "FastMTP · draft not checked"
      : model.draftPresent ? "FastMTP · draft file found" : "FastMTP · draft file missing"
    : id === "llama.cpp" && model?.draftPresent === false ? "DFlash2 · draft file missing"
    : id === "llama.cpp" && model?.acceleration === "DFlash2" ? "DFlash2 · draft file found"
    : null;
  const variable = enginePathKey(id, engine, model) ?? "";
  const image = cli?.docker?.image;
  const speculation = id === "Basalt" ? ["Automatic", "Off", ...methods].join(" · ")
    : fast ? "FastMTP" : id === "llama.cpp" && (model?.acceleration === "DFlash2" || model?.draftPresent === false)
    ? "DFlash2" : methods.length ? methods.join(" · ")
    : id === "llama.cpp" && model ? "No draft binding for this file" : "No control exposed";
  return { formats, kv, methods, evidence, variable, image, speculation, reference: engineReference(id, fast) };
}

function Capabilities({ id, model, data }: { id: string; model?: ModelInfo; data: BootstrapData }) {
  const { enginePaths: paths, ninferDocker: ninfer, engineFiles, installedEngines } = data;
  const engine = data.capabilities[id];
  const cli = engine.cli;
  const { formats, kv, speculation, evidence, variable, image, reference } = engineCapabilities(id, engine, model);
  const location = paths?.[variable];
  const docker = id === "NInfer" || !!image;
  const missing = !docker && !!paths && !location?.exists;
  return <>
    <section className="capabilities">
      <h4><Glyph name="engines" />Inference Host controls</h4>
      <dl>
        {engineFiles && <div><dt>Definition</dt><dd>
          {Object.hasOwn(engineFiles, id) ? <code>{engineFiles[id]}</code>
            : Object.hasOwn(previewCapabilities, id) ? "Built-in fallback"
            : installedEngines?.includes(id) ? "Imported" : "Custom"}
        </dd></div>}
        <div><dt>Launch method</dt><dd>{docker ? "Docker" : "Native"}</dd></div>
        <div><dt>{id === "Strata" ? "Configuration files" : "Model formats"}</dt>
          <dd>{formats.map(format => <code key={format}>{format}</code>)}</dd></div>
        <div><dt>KV cache formats</dt>
          <dd>{kv.length ? kv.map(type => <code key={type}>{type}</code>) : "Not exposed by this definition"}</dd></div>
        {cli?.kvPoolFlag && <div><dt>KV reservation</dt><dd>Dynamic, token count or full pool</dd></div>}
        {cli?.controls?.filter(control => id !== "Basalt" || control.id !== "drafter").map(control => <div key={control.id}>
          <dt>{control.label}</dt><dd><code>{control.flag}</code></dd>
        </div>)}
        <div><dt>Speculative decoding</dt><dd>{speculation}</dd></div>
        {model?.projectorPresent !== undefined && <div><dt>Vision projector</dt>
          <dd>{model.projectorPresent ? "File found" : "File missing"}</dd></div>}
        {model && <div><dt>Selected file</dt><dd>{evidence ?? (id === "Basalt"
          ? "No recognized drafter section found" : id === "Strata" ? "Configuration only · files checked at launch"
          : "File match only · drafting unverified")}</dd></div>}
        <div><dt>Numeric metrics</dt><dd>{cli?.metrics ? "Configured" : "Not configured"}</dd></div>
      </dl>
    </section>
    {reference && <details key={reference.source}>
      <summary>Reference build · {reference.source}</summary>
      <p>{reference.note}</p>
      <p>Reviewed 23 Dec 2026. Your installed version and selected model may differ.</p>
    </details>}
    {missing && <p role="status">
      {location ? "Configured path missing" : "Path not configured"} · <code>{variable}</code>
    </p>}
    <details key={id} open={missing || (id === "NInfer" && !ninfer)}>
      <summary>Setup and launch options</summary>
      {id === "NInfer" ? <>
        {ninfer ? <>
          <p>Docker image <code>{ninfer.image}</code> · GPU access requested</p>
          <p>Volume <code>{ninfer.volume}</code> mounted read-only at <code>/models</code></p>
          <p>Storage helper <code>{ninfer.helperImage}</code></p>
        </> : <p role="status">Docker setup required. Set <code>ninfer_image</code>, <code>ninfer_volume</code> and <code>ninfer_helper_image</code> in <code>settings.local.toml</code> and restart. Use an existing volume and a trusted local helper image with Python 3.</p>}
      </> : image ? <>
        <p>Docker image <code>{image}</code> · GPU access {cli?.docker?.gpu ? "requested" : "not requested"}</p>
        <p>The selected file is mounted read-only. Set the image and GPU option under <code>cli.docker</code> in your engine definition.</p>
      </> : <>
        <p>{id === "Strata" ? "Strata directory" : "Executable"} · <code>{variable}</code></p>
        <code className="launch-value">{location?.path || (paths ? "No usable path configured" : "Path unavailable in preview")}</code>
        <p>Use <strong>Local setup</strong> while the server is stopped, or set <code>{variable.toLowerCase()}</code> in <code>settings.local.toml</code> and restart. Environment variables take precedence.</p>
      </>}
      {cli && <><p>Argument template</p><code className="launch-value">{cli.args.join(" ")}</code></>}
      {cli?.kvPoolFlag && <p>Optional KV reservation <code>{cli.kvPoolFlag}</code> accepts a token count or <code>full</code>.</p>}
      {!!cli?.optionalArgs?.length && <>
        <p>Optional arguments · set in Generation defaults</p>
        <code className="launch-value">{cli.optionalArgs.map(pair => pair.join(" ")).join(" ")}</code>
      </>}
    </details>
  </>;
}
