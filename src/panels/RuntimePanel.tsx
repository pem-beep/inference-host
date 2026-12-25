import { ClientSetup } from "../ClientSetup";
import { Performance } from "../Performance";
import { contours, Glyph } from "../Glyph";
import { useState } from "react";
import { visibleLogLines } from "../logstats";
import { kvSetting, runtimeBindings, speculationSetting } from "../runtimeSettings";
import type { BootstrapData, RuntimeSettings, RuntimeStatus } from "../types";
import type { useRuntime } from "../useRuntime";

const phaseLabel: Record<RuntimeStatus["phase"], string> = {
  stopped: "Stopped",
  starting: "Starting",
  ready: "Ready",
  connected: "External",
  stopping: "Stopping",
  failed: "Failed",
};

export function RuntimePanel({
  onSetup,
  ninferConfigured,
  capabilities,
  status,
  runtime,
  models,
  modelDir,
  actions,
  storageBusy,
  dockerNames,
  output,
  logs,
}: {
  onSetup?: () => void;
  ninferConfigured: boolean;
  capabilities: BootstrapData["capabilities"];
  status: RuntimeStatus;
  runtime: RuntimeSettings;
  models: BootstrapData["models"];
  modelDir: string;
  actions: ReturnType<typeof useRuntime>["actions"];
  storageBusy: boolean;
  dockerNames: string[] | null;
  output: string;
  logs: string[];
}) {
  const [expanded, setExpanded] = useState(false);
  const [showStats, setShowStats] = useState(false);
  const stopped = status.phase === "stopped";
  const external = status.phase === "connected";
  const transitioning = status.phase === "starting" || status.phase === "stopping";
  const settings = stopped ? runtime : status.preset?.runtime;
  const bound = runtimeBindings(settings && capabilities[settings.backend]);
  const model = settings
    ? models[settings.backend]?.find((entry) => entry.file === settings.model)
    : undefined;
  const modelName = (stopped ? model?.id || runtime.model : status.model) ||
    (external ? "External runtime" : "No model selected");
  const missingDockerSetup = runtime.backend === "NInfer" && !ninferConfigured;
  const missingDockerModel = runtime.backend === "NInfer" &&
    dockerNames !== null && !dockerNames.includes(runtime.model);
  const check = actions.check;
  const canStart = !check.pending && !check.error && stopped && !actions.busy && !storageBusy && !!runtime.model &&
    !missingDockerSetup && !missingDockerModel;
  const canStop = !stopped && !external && status.phase !== "stopping";
  const visibleLogs = actions.noLogs ? [] : visibleLogLines(logs, showStats);

  return (
    <section className="runtime-card" aria-label="Runtime">
      <div className="runtime-overview">
        {contours}
        <div className="runtime-identity">
          <p className="runtime-phase" role="status" title={status.message}>
            <i className={`status-dot ${status.phase}`} />
            {phaseLabel[status.phase]}
          </p>
          <h2>{modelName}</h2>
          {(!stopped && status.phase !== "ready") && <p className="runtime-message">{status.message}</p>}
      {settings && (
        <dl className="runtime-metrics">
          <div><dt>Engine</dt><dd>{settings.backend}</dd></div>
          <div><dt>Context</dt><dd>{bound.context ? `${settings.context.toLocaleString()} tokens` : "Engine managed"}</dd></div>
          <div><dt>KV cache</dt><dd>{[bound.kv && settings.kvType.toUpperCase(), kvSetting(settings, capabilities[settings.backend])?.value].filter(Boolean).join(" · ") || "Engine managed"}</dd></div>
          <div><dt>Speculation setting</dt><dd>{speculationSetting(settings, capabilities[settings.backend], model)}</dd></div>
          {settings.backend === "Basalt" && model?.acceleration &&
            <div><dt>Drafters in pack</dt><dd>{model.acceleration}</dd></div>}
        </dl>
      )}
        </div>
        <div className="runtime-actions primary-controls">
          {canStop ? (
            <button type="button" className="stop-runtime" onClick={() => void actions.stop()}>
              <Glyph name="stop" /> Stop runtime
            </button>
          ) : !external && (
            <button type="button" className="primary" onClick={() => void actions.start()} disabled={!canStart}>
              <Glyph name="play" /> {check.pending ? "Checking launch…" : "Start runtime"}
            </button>
          )}
          <button type="button" onClick={() => void actions.testEndpoint()} disabled={actions.busy || !(external || status.phase === "ready")}>
            <Glyph name="track" size={15} /> Test endpoint
          </button>
          <button type="button" title="Reconnect to the local server" onClick={() => void actions.reconnect()} disabled={actions.busy || transitioning}>
            <Glyph name="refresh" size={15} /> Reconnect
          </button>
          {(external || status.phase === "ready") && <ClientSetup
            key={JSON.stringify([status.backend, status.model, status.startedAt])} status={status} contextBound={bound.context} />}
        </div>
      </div>
      {stopped && missingDockerSetup && (
        <p className="runtime-message">Configure Docker under Engines → NInfer before starting this model.</p>
      )}
      {stopped && !missingDockerSetup && missingDockerModel && (
        <p className="runtime-message">Add this model under Engines → NInfer → Manage Docker storage before starting NInfer.</p>
      )}
      {stopped && !missingDockerSetup && !missingDockerModel && check.error &&
        <div className="launch-issue" role="status">
          <span>{check.error}</span>
          <button type="button" onClick={check.retry}>Check again</button>
        </div>}
      {status.warnings?.map(warning => (
        <div className="launch-issue" role="status" key={warning}><span>{warning}</span></div>
      ))}
      <output className="action-output" hidden={!output}>{output}</output>

      <div className="runtime-footer">
      {onSetup && <button type="button" className="setup-link" onClick={onSetup}>
        <Glyph name="sliders" size={15} /> Local setup
      </button>}
      <details className="runtime-diagnostics" onToggle={e => setExpanded(e.currentTarget.open)}>
        <summary><Glyph name="terminal" size={16} /> Runtime diagnostics <Glyph name="arrow" size={13} /></summary>
        {expanded && <Performance status={status} capabilities={capabilities} />}
        <p className="runtime-message">Model directory <code>{modelDir}</code></p>
        <div className="runtime-actions runtime-tools">
          <button type="button" onClick={() => void actions.inspect()} disabled={actions.busy}>
            Inspect command
          </button>
        </div>
        {!actions.noLogs && <><div className="console-head">
          <span>Runtime log</span>
          <button
            type="button"
            className={showStats ? "chip on" : "chip"}
            onClick={() => setShowStats(!showStats)}
            aria-pressed={showStats}
          >
            Throughput stats
          </button>
        </div>
        <pre className="console runtime-log">{visibleLogs.join("\n") || "No runtime logs."}</pre></>}
      </details>
      </div>
    </section>
  );
}
