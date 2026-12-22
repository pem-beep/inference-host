import { ClientSetup } from "../ClientSetup";
import { Performance } from "../Performance";
import { Glyph } from "../Glyph";
import { useState } from "react";
import { visibleLogLines } from "../logstats";
import { formatTokens, speculationSetting } from "../runtimeSettings";
import type { BootstrapData, RuntimeSettings, RuntimeStatus } from "../types";
import type { useRuntime } from "../useRuntime";

// Static contour artwork. Independent of diagnostics polling.
const contours = (
  <svg className="contours" aria-hidden="true" viewBox="0 0 600 200" preserveAspectRatio="none" fill="none">
    {Array.from({ length: 39 }, (_, i) => {
      const t = i / 38;
      const a = 210 + 150 * t;
      const y = 26 + 142 * t;
      return <path key={i} stroke="currentColor" strokeWidth="1" opacity={0.24 + 0.54 * (1 - t)}
        d={`M-20 ${113 + t * 90} C110 ${127 + t * 105} ${a - 95} ${y} ${a} ${y} S${a + 98} ${180 - 148 * t} 620 ${66 + t * 49}`} />;
    })}
  </svg>
);

const phaseLabel: Record<RuntimeStatus["phase"], string> = {
  stopped: "Stopped",
  starting: "Starting",
  ready: "Ready",
  connected: "External",
  stopping: "Stopping",
  failed: "Failed",
};

function cacheSummary(settings: RuntimeSettings) {
  const capacity =
    settings.backend === "NInfer"
      ? settings.contextCapacityGib ?? 6
      : settings.kvCapacity ?? 0;
  const size = capacity
    ? settings.backend === "NInfer"
      ? `${capacity} GiB`
      : formatTokens(capacity)
    : "Auto";

  return `${settings.kvType.toUpperCase()} · ${size}`;
}

export function ControlPanel({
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
  const model = settings
    ? models[settings.backend]?.find((entry) => entry.file === settings.model)
    : undefined;
  const modelName = (stopped ? model?.id || runtime.model : status.model) ||
    (external ? "External runtime" : "No model selected");
  const missingDockerModel = runtime.backend === "NInfer" &&
    dockerNames !== null && !dockerNames.includes(runtime.model);
  const canStart = stopped && !actions.busy && !storageBusy && !!runtime.model &&
    !missingDockerModel;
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
          <div><dt>Context</dt><dd>{settings.context.toLocaleString()} tokens</dd></div>
          <div><dt>KV cache</dt><dd>{cacheSummary(settings)}</dd></div>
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
              <Glyph name="play" /> Start runtime
            </button>
          )}
          <button type="button" onClick={() => void actions.testEndpoint()} disabled={actions.busy || !(external || status.phase === "ready")}>
            <Glyph name="track" size={15} /> Test endpoint
          </button>
          <button type="button" title="Reconnect to the local server" onClick={() => void actions.reconnect()} disabled={actions.busy || transitioning}>
            <Glyph name="refresh" size={15} /> Reconnect
          </button>
          {(external || status.phase === "ready") && <ClientSetup
            key={JSON.stringify([status.backend, status.model, status.startedAt])} status={status} />}
        </div>
      </div>
      {stopped && missingDockerModel && (
        <p className="runtime-message">Add this model under Models → NInfer volume before starting NInfer.</p>
      )}
      <output className="action-output" hidden={!output}>{output}</output>

      <div className="runtime-footer">
        <div className="logging">
      <label className="log-switch">
        <input type="checkbox" role="switch" checked={actions.noLogs} disabled={actions.busy || transitioning}
          onChange={(event) => void actions.changeLogging(event.target.checked)} /> No logs
      </label>
      {actions.noLogs && <p className="log-hint">
        Raw logs off. Numeric metrics only.
        {external ? " External servers manage their own logs." : !stopped ? " Restart after changing this setting." : ""}
      </p>}
        </div>
      <details className="runtime-diagnostics" onToggle={e => setExpanded(e.currentTarget.open)}>
        <summary><Glyph name="terminal" size={16} /> Runtime diagnostics <Glyph name="arrow" size={13} /></summary>
        {expanded && <Performance status={status} capabilities={capabilities} />}
        <p className="runtime-message">Model directory <code>{modelDir}</code></p>
        <div className="runtime-actions runtime-tools">
          <button type="button" onClick={() => void actions.inspect()} disabled={actions.busy}>
            Inspect command
          </button>
          {runtime.backend === "NInfer" && <button type="button" onClick={() => void actions.clearStale()} disabled={actions.busy || (!stopped && status.phase !== "failed")}>
            Clear stale NInfer
          </button>}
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