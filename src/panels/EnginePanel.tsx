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

  const withCurrent = (choices: number[], value: number) =>
    choices.includes(value) ? choices : [...choices, value].sort((a, b) => a - b);

  const selected = models.find((item) => item.file === runtime.model);
  const glimmer = runtime.backend === "llama.cpp" && selected?.runtimeDefaults?.backend === "llama.cpp";
  const managed = !glimmer && !uses("{spec}");
  const specOptions = glimmer && selected?.acceleration === "DFlash2"
    ? ["none", "dflash2"]
    : capability.specOptions;

  const selectModel = (file: string) => {
    const model = models.find((item) => item.file === file);
    if (model)
      onRuntimeChange({
        ...(model.runtimeDefaults ?? (glimmer ? { ...runtime, spec: "none", vision: false } : runtime)),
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
              onClick={() => onRuntimeChange(defaultRuntime(data, backend))}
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
      {(runtime.backend === "NInfer" || runtime.backend === "Infernix" || glimmer) && (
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
            <option value="on">On / images and video</option>
          </select>
          <small>
            {glimmer
              ? "Uses the matching mmproj GGUF and additional GPU memory."
              : "Requires Vision weights in the artifact and additional GPU memory."}
          </small>
        </Field>
      )}
      <Field label="KV cache precision" badge="Restart">
        <select
          value={runtime.kvType}
          disabled={!uses("{kv}")}
          onChange={(event) =>
            onRuntimeChange({ ...runtime, kvType: event.target.value })
          }
        >
          {capability.kvTypes.map((value) => (
            <option value={value} key={value}>
              {value.toUpperCase()}
            </option>
          ))}
        </select>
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
        <Field label="KV capacity" badge="Restart">
          <select
            value={
              runtime.backend === "NInfer"
                ? (runtime.contextCapacityGib ?? 6)
                : (runtime.kvCapacity ?? 0)
            }
            disabled={runtime.backend === "Strata" || !!cli}
            onChange={(event) =>
              onRuntimeChange({
                ...runtime,
                ...(runtime.backend === "NInfer"
                  ? { contextCapacityGib: Number(event.target.value) }
                  : { kvCapacity: Number(event.target.value) }),
              })
            }
          >
            {(runtime.backend === "Strata"
              ? [0]
              : runtime.backend === "NInfer"
                ? [0, 2, 4, 6, 8]
                : kvCapacities
            ).map((value) => (
              <option
                value={value}
                key={value}
                disabled={
                  runtime.backend === "Infernix" &&
                  value > 0 &&
                  value < runtime.context
                }
              >
                {value === 0
                  ? "auto / maximize"
                  : runtime.backend === "NInfer"
                    ? `${value} GiB`
                    : `${formatTokens(value)} / ${value.toLocaleString()}`}
              </option>
            ))}
          </select>
          {runtime.backend === "NInfer" && (
            <small>
              Shared GPU context budget. The 6 GiB default leaves headroom; auto
              may use nearly all VRAM. Old token-based capacity settings no
              longer apply to NInfer.
            </small>
          )}
        </Field>
        <Field label="Speculation" badge={managed ? "Automatic" : "Restart"}>
          {managed ? <output className="spec-readout">
            <strong>{speculationSetting(runtime, capability, selected)}</strong>
            {runtime.backend === "Basalt" && selected?.acceleration &&
              <small>In pack · {selected.acceleration}</small>}
          </output> : <select
            value={runtime.spec || capability.defaultSpec}
            onChange={(event) =>
              onRuntimeChange({ ...runtime, spec: event.target.value })
            }
          >
            {specOptions.map((value) => (
              <option value={value} key={value}>
                {speculationSetting({ ...runtime, spec: value }, capability, selected)}
              </option>
            ))}
          </select>}
          {managed && runtime.backend === "Basalt" && selected?.acceleration &&
            <small>Basalt selects the drafter at startup. Monitor shows draft acceptance.</small>}
        </Field>
      </div>
    </Panel>
  );
}
