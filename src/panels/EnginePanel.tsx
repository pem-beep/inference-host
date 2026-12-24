import { vq2Warning } from "../engineAudit";
import { engineIds, modelFormats } from "../engines";
import {
  contexts,
  defaultRuntime,
  formatTokens,
  kvCapacities,
  speculationSetting,
} from "../runtimeSettings";
import type { BootstrapData, RuntimeSettings } from "../types";
import { Field, Panel } from "../ui";
import { EngineControls } from "./EngineControls";

export function EnginePanel({
  data,
  runtime,
  onRuntimeChange,
  dockerNames,
}: {
  data: BootstrapData;
  runtime: RuntimeSettings;
  onRuntimeChange: (next: RuntimeSettings) => void;
  dockerNames: string[] | null;
}) {
  const backends = engineIds(data.capabilities);
  const cli = data.capabilities[runtime.backend].cli;
  const uses = (...tokens: string[]) =>
    !cli || tokens.some((token) => cli.args.includes(token));
  const models = data.models[runtime.backend];
  const capability = data.capabilities[runtime.backend];
  const budget = runtime.backend === "NInfer";
  const poolLimit = runtime.context * runtime.concurrency;

  function setCount(key: "kvPool" | "kvCapacity" | "contextCapacityGib", raw: string) {
    const value = Number(raw);
    if (Number.isInteger(value) && value >= 0 && value <= 0xffffffff) {
      onRuntimeChange({ ...runtime, [key]: value });
    }
  }

  const withCurrent = (choices: number[], value: number) =>
    choices.includes(value) ? choices : [...choices, value].sort((a, b) => a - b);

  const selected = models.find((item) => item.file === runtime.model);
  const llama = runtime.backend === "llama.cpp";
  const fastChanged = llama && selected && (selected.runtimeDefaults?.spec === "fastMtp") !== (runtime.spec === "fastMtp");
  const dflash = llama && !fastChanged && (selected?.acceleration === "DFlash2" || runtime.spec === "dflash2");
  const managed = !dflash && !uses("{spec}");
  const specOptions = dflash ? ["none", "dflash2"] : capability.specOptions;
  const staleKv = !capability.kvTypes.includes(runtime.kvType);
  const staleSpec = !llama && !!runtime.spec && !specOptions.includes(runtime.spec);

  const selectModel = (file: string) => {
    const model = models.find((item) => item.file === file);
    if (model)
      onRuntimeChange({
        ...(model.runtimeDefaults ?? (llama ? { ...runtime, spec: "none", vision: false } : runtime)),
        generationOverrides: runtime.generationOverrides,
        controls: runtime.controls,
        kvPool: runtime.kvPool,
        model: model.file,
        modelId: model.id,
      });
  };

  return (
    <Panel number="01" title="Engine settings">
      {data.engineWarnings?.length > 0 && (
        <details role="alert">
          <summary>Engine setup issues ({data.engineWarnings.length})</summary>
          {data.engineWarnings.map((message) => <p key={message}>{message}</p>)}
        </details>
      )}
      <div className="backend-grid">
        {backends.map(
          (backend) => (
            <button type="button"
              className={`backend-card ${runtime.backend === backend ? "active" : ""}`}
              aria-pressed={runtime.backend === backend}
              title={data.capabilities[backend].summary}
              key={backend}
              onClick={() => { if (runtime.backend !== backend) onRuntimeChange(defaultRuntime(data, backend)); }}
            >
              <strong>{backend}</strong>

            </button>
          ),
        )}
      </div>
      <div className="engine-caption">
        <span>{capability.summary.replaceAll(" / ", "  ·  ")}</span>
        <span>Applies on start</span>
      </div>
      <Field
        label={
          runtime.backend === "Strata"
            ? "Prepared model / memory mode"
            : "Model"
        }
        badge={`${models.length} found`}
      >
        <select
          value={runtime.model}
          onChange={(event) => selectModel(event.target.value)}
        >
          {runtime.model && !selected && <option value={runtime.model}>Missing · {runtime.model}</option>}
          {!runtime.model && <option value="">{models.length ? "Choose a model" : "No matching files"}</option>}
          {models.map((model) => (
            <option value={model.file} key={model.file}>
              {model.label}
              {runtime.backend === "NInfer" &&
              dockerNames &&
              !dockerNames.includes(model.file)
                ? " — not in Docker"
                : ""}
            </option>
          ))}
        </select>
        {llama && selected && (fastChanged || selected.id !== runtime.modelId) && <small>
          {fastChanged ? "FastMTP profile changed." : `Saved model ID · ${runtime.modelId}`}{" "}
          <button type="button" className="generation-reset" onClick={() => selectModel(selected.file)}>
            Apply current model defaults
          </button>
        </small>}
      </Field>
      {!models.length && (
        <p className="model-empty" role="status">
          {runtime.backend === "Strata"
            ? <>Choose a prepared Strata folder containing <code>strata-*.json</code> files in Local setup.</>
            : <>Choose a folder in Local setup or place <code>{modelFormats(runtime.backend, capability).join(" or ")}</code> files
              directly in <code>{data.modelDir}</code>. Then select <strong>Models → Rescan files</strong>.</>}
        </p>
      )}
      <div className="field-grid">
        <Field label="Context per session" badge="Restart">
          <select
            value={runtime.context}
            disabled={!uses("{context}", "{totalContext}")}
            onChange={(event) => {
              const context = Number(event.target.value);
              onRuntimeChange({
                ...runtime,
                context,
                kvCapacity:
                  (runtime.kvCapacity ?? 0) > 0
                    ? Math.max(runtime.kvCapacity ?? 0, context)
                    : 0,
              });
            }}
          >
            {withCurrent(contexts, runtime.context).map((value) => (
              <option value={value} key={value}>
                {formatTokens(value)} / {value.toLocaleString()}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Concurrent slots" badge="Restart">
          <select
            value={runtime.concurrency}
            disabled={runtime.backend === "Strata" || !uses("{concurrency}", "{totalContext}")}
            onChange={(event) =>
              onRuntimeChange({
                ...runtime,
                concurrency: Number(event.target.value),
              })
            }
          >
            {withCurrent(runtime.backend === "Strata" ? [1] : [1, 2, 3, 4, 6, 8], runtime.concurrency).map(
              (value) => (
                <option value={value} key={value}>
                  {value}
                </option>
              ),
            )}
          </select>
        </Field>
      </div>
      {(runtime.backend === "NInfer" || runtime.backend === "Infernix" ||
        (llama && (selected?.projectorPresent !== undefined || runtime.vision))) && (
        <Field label="Vision" badge="Restart">
          <select
            value={runtime.vision ? "on" : "off"}
            onChange={(event) =>
              onRuntimeChange({
                ...runtime,
                vision: event.target.value === "on",
              })
            }
          >
            <option value="off">Off / text only</option>
            <option value="on" disabled={llama && !selected?.projectorPresent}>
              {llama ? "On / use projector" : "On / images and video"}
            </option>
          </select>
          <small>
            {llama
              ? selected?.projectorPresent ? "Uses the matching mmproj GGUF and additional GPU memory."
                : "Projector unavailable. Check the profile and rescan files, or use text only."
              : "Requires Vision weights in the artifact and additional GPU memory."}
          </small>
        </Field>
      )}
      <Field label="KV cache precision" badge="Restart">
        <select
          value={runtime.kvType}
          disabled={!uses("{kv}") && !staleKv}
          onChange={(event) =>
            onRuntimeChange({ ...runtime, kvType: event.target.value })
          }
        >
          {staleKv && <option value={runtime.kvType} disabled>{runtime.kvType} · Unsupported</option>}
          {capability.kvTypes.map((value) => (
            <option value={value} key={value}>
              {value.toUpperCase()}
            </option>
          ))}
        </select>
        {staleKv && <small role="alert">Choose a supported KV cache precision.</small>}
        {runtime.backend === "Infernix" && runtime.kvType === "vq2" && <small role="status">{vq2Warning}</small>}
      </Field>
      {runtime.backend === "Infernix" && (
        <Field label="Token embeddings" badge="Restart">
          <select
            value={runtime.embeddingHost ? "host" : "gpu"}
            onChange={(event) =>
              onRuntimeChange({
                ...runtime,
                embeddingHost: event.target.value === "host",
              })
            }
          >
            <option value="gpu">GPU / default</option>
            <option value="host">Host RAM / free VRAM</option>
          </select>
          <small>
            Host mode uses pinned system RAM for embeddings. Supported Infernix
            artifacts can free VRAM; prompt processing may be slower. DFlash2
            can remain enabled. Restart to apply.
          </small>
        </Field>
      )}
      <div className="field-grid">
        {cli?.kvPoolFlag ? <div className="kv-reservation">
          <Field label="KV reservation" badge="Shared across slots">
            <select value={typeof runtime.kvPool === "number" ? "custom" : runtime.kvPool ?? "dynamic"}
              onChange={event => {
                const mode = event.target.value;
                onRuntimeChange({ ...runtime,
                  kvPool: mode === "custom" ? runtime.context : mode === "full" ? "full" : undefined,
                });
              }}>
              <option value="dynamic">Dynamic</option>
              <option value="custom">Reserve tokens</option>
              <option value="full">Reserve all · {poolLimit.toLocaleString()} tokens</option>
            </select>
            {runtime.kvPool == null && <small>Grows and shrinks with active conversations.</small>}
            {runtime.kvPool === "full" && <small>Allocates every slot’s full context at launch. Requires enough free memory.</small>}
          </Field>
          {typeof runtime.kvPool === "number" && <Field label="Reserved tokens" badge={`Up to ${poolLimit.toLocaleString()}`}>
            <input type="number" form="preset-save" required min={1} max={poolLimit} step={1}
              value={runtime.kvPool || ""} onChange={event => setCount("kvPool", event.target.value)} />
            {runtime.kvPool < 1 || runtime.kvPool > poolLimit
              ? <small role="alert">Enter 1 to {poolLimit.toLocaleString()} tokens across all slots.</small>
              : <small>The pool can grow beyond this reservation.</small>}
          </Field>}
        </div> : cli && runtime.kvPool != null ? (
          <div className="field">
            <span>KV reservation</span>
            <small role="alert">This engine no longer supports the saved reservation ({runtime.kvPool}).</small>
            <button type="button" className="generation-reset"
              onClick={() => onRuntimeChange({ ...runtime, kvPool: undefined })}>Remove reservation</button>
          </div>
        ) : (runtime.backend === "Infernix" || runtime.backend === "NInfer") &&
          <Field label={budget ? "Context pool" : "KV capacity"} badge={budget ? "GiB" : "Tokens"}>
            <input type="number" form="preset-save" min={budget ? 1 : runtime.context} step={1} list="kv-choices"
              placeholder="Auto" value={(budget ? runtime.contextCapacityGib ?? 6 : runtime.kvCapacity) || ""}
              onChange={event => setCount(budget ? "contextCapacityGib" : "kvCapacity", event.target.value)} />
            <datalist id="kv-choices">
              {(budget ? [2, 4, 6, 8] : kvCapacities.filter(n => n >= runtime.context)).map(n =>
                <option key={n} value={n} />)}
            </datalist>
            <small>{budget
              ? "Clear for automatic sizing, which can use most of the GPU memory."
              : `At least ${runtime.context.toLocaleString()} tokens. Clear for automatic sizing.`}</small>
          </Field>}
        <Field label="Speculation" badge={managed ? "Automatic" : "Restart"}>
          {managed && !staleSpec ? <output className="spec-readout">
            <strong>{speculationSetting(runtime, capability, selected)}</strong>
            {runtime.backend === "Basalt" && selected?.acceleration &&
              <small>In pack · {selected.acceleration}</small>}
          </output> : <select
            value={runtime.spec || capability.defaultSpec}
            onChange={(event) =>
              onRuntimeChange({ ...runtime, spec: event.target.value })
            }
          >
            {staleSpec && <option value={runtime.spec} disabled>{runtime.spec} · Unsupported</option>}
            {specOptions.map((value) => (
              <option value={value} key={value} disabled={dflash && value === "dflash2" && !selected?.draftPresent}>
                {speculationSetting({ ...runtime, spec: value }, capability, selected)}
              </option>
            ))}
          </select>}
          {staleSpec && <small role="alert">Choose a supported speculation setting.</small>}
          {llama && !fastChanged && selected?.draftPresent === false &&
            <small>{selected.acceleration === "FastMTP" ? "FastMTP draft required." : "DFlash2 draft missing."} Check the profile and rescan files.</small>}
          {dflash && selected?.draftPresent === undefined && <small>DFlash2 requires a matching model profile.</small>}
          {managed && runtime.backend === "Basalt" && selected?.acceleration &&
            <small>Basalt selects the drafter at startup. Monitor shows draft acceptance.</small>}
        </Field>
      </div>
      <EngineControls controls={cli?.controls} runtime={runtime} onRuntimeChange={onRuntimeChange} />
    </Panel>
  );
}
