import { Performance, Sparkline } from "./Performance";
import { useEffect, useMemo, useRef, useState } from "react";
import { queryGpuStats } from "./api";
import { startGpuPolling } from "./gpuPolling";
import type { ReqDoneEvent, ReqStartEvent, ThroughputEvent } from "./logstats";
import { parseStatLine } from "./logstats";
import type { BootstrapData, GpuStats, RuntimeStatus } from "./types";

const SERIES_MAX = 120;
const FEED_MAX = 40;

type TrackProps = {
  capabilities: BootstrapData["capabilities"];
  noLogs: boolean;
  logs: string[];
  status: RuntimeStatus;
};

type FeedEvent = ThroughputEvent | ReqStartEvent | ReqDoneEvent;

export function Track({ logs, status, noLogs, capabilities }: TrackProps) {
  const [gpu, setGpu] = useState<GpuStats | null>(null);
  useEffect(() => startGpuPolling<GpuStats | null>(queryGpuStats, setGpu), []);
  // Keep parsed results only for the current bounded snapshot.
  const previous = useRef(new Map<string, FeedEvent | null>());
  const parsed = useMemo(() => {
    const events = new Map<string, FeedEvent | null>();
    let throughput: ThroughputEvent | null = null;
    let lastStart: ReqStartEvent | null = null;
    let lastDone: ReqDoneEvent | null = null;
    let requests = 0;
    const feed: { seq: number; event: FeedEvent }[] = [];
    let seq = 0;
    const decodeSeries: number[] = [];
    const prefillSeries: number[] = [];
    const ttftSeries: number[] = [];
    const cacheSeries: number[] = [];
    const hostSeries: number[] = [];
    for (const line of noLogs ? [] : logs) {
      const event = previous.current.has(line)
        ? previous.current.get(line) ?? null : parseStatLine(line);
      events.set(line, event);
      if (!event) continue;
      feed.push({ seq: seq++, event });
      if (feed.length > FEED_MAX) feed.shift();
      switch (event.kind) {
        case "throughput":
          throughput = event;
          pushSeries(decodeSeries, event.decode);
          pushSeries(prefillSeries, event.prefill);
          pushSeries(hostSeries, event.hostPct);
          break;
        case "req-start":
          lastStart = event;
          break;
        case "req-done":
          if (event.slot !== undefined) {
            throughput = null;
            pushSeries(decodeSeries, event.decode);
          }
          lastDone = event;
          requests += 1;
          pushSeries(ttftSeries, event.ttftMs);
          pushSeries(cacheSeries, event.cachePct);
          break;
      }
    }
    return {
      events,
      throughput,
      lastStart,
      lastDone,
      requests,
      feed,
      decodeSeries,
      prefillSeries,
      ttftSeries,
      cacheSeries,
      hostSeries,
    };
  }, [logs, noLogs]);

  useEffect(() => { previous.current = parsed.events; }, [parsed.events]);
  const busy = parsed.throughput ? parsed.throughput.running > 0 : false;
  const numeric = noLogs || (!!status.backend && capabilities[status.backend]?.cli?.metrics === "basalt");
  const online = status.phase === "ready" || status.phase === "connected";
  // While generating, show the engine's live 5s window. When idle that window
  // decays toward zero — fall back to the exact per-request numbers from the
  // last `req#N done` line instead.
  const decode = busy
    ? (parsed.throughput?.decode ?? parsed.lastDone?.decode ?? null)
    : (parsed.lastDone?.decode ?? parsed.throughput?.decode ?? null);
  const prefill = busy
    ? (parsed.throughput?.prefill ?? parsed.lastDone?.prefill ?? null)
    : (parsed.lastDone?.prefill ?? parsed.throughput?.prefill ?? null);

  // Rolling GPU history (events arrive ~2s apart; keep the last 120).
  const gpuBuffer = useRef<
    {
      util: number | null;
      vram: number | null;
      temp: number | null;
      power: number | null;
    }[]
  >([]);
  const gpuVramPct =
    gpu && gpu.vramUsedMib !== null && gpu.vramTotalMib
      ? (gpu.vramUsedMib / gpu.vramTotalMib) * 100
      : null;
  useEffect(() => {
    if (!gpu) return;
    const buffer = gpuBuffer.current;
    buffer.push({
      util: gpu.utilization,
      vram: gpuVramPct,
      temp: gpu.temperatureC,
      power: gpu.powerW,
    });
    if (buffer.length > SERIES_MAX) buffer.shift();
  }, [gpu, gpuVramPct]);
  const pickSeries = (
    get: (s: (typeof gpuBuffer.current)[number]) => number | null,
  ) => gpuBuffer.current.map(get).filter((v): v is number => v !== null);
  const utilSeries = pickSeries((s) => s.util);
  const vramSeries = pickSeries((s) => s.vram);
  const tempSeries = pickSeries((s) => s.temp);
  const powerSeries = pickSeries((s) => s.power);

  return (
    <div className="track">
      <div className="track-head">
        <div>
          <div className="eyebrow">{noLogs ? "Numeric metrics / No logs" : "Live telemetry"}</div>
          <h2 className="track-title">{status.model ?? "Monitor"}</h2>
        </div>
        <div className={`track-stamp${busy ? " hot" : ""}`}>
          {online ? (numeric ? "online" : busy ? "generating" : "idle") : "offline"}
        </div>
      </div>

      {numeric ? <Performance status={status} capabilities={capabilities} /> : <>
      <div className="track-readout">
        <div className="track-cell">
          <span>Engine</span>
          <strong>{online ? (status.backend ?? "External") : status.phase}</strong>
        </div>
        <div className="track-cell">
          <span>State</span>
          <strong className={busy ? "hot" : ""}>
            {!online ? "offline" : noLogs ? "untracked" : busy ? "generating" : "idle"}
          </strong>
        </div>
        <div className="track-cell">
          <span>Decode</span>
          <strong>
            {decode === null ? "—" : `${decode.toFixed(1)} tok/s`}
          </strong>
        </div>
        <div className="track-cell">
          <span>Prefill</span>
          <strong>
            {prefill === null ? "—" : `${prefill.toFixed(1)} tok/s`}
          </strong>
        </div>
        <div className="track-cell">
          <span>Requests</span>
          <strong>{String(parsed.requests)}</strong>
        </div>
        <div className="track-cell">
          <span>Last req</span>
          <strong>
            {parsed.lastDone?.slot !== undefined
              ? "Slot " + parsed.lastDone.slot + " / " + parsed.lastDone.output + " tok"
              : parsed.lastDone
              ? `#${parsed.lastDone.req} · ${parsed.lastDone.output ?? 0} tok · ${
                  parsed.lastDone.totalS ?? 0
                }s`
              : "—"}
          </strong>
        </div>
      </div>

      <div className="track-plots">
        <Sparkline
          label="Decode"
          unit="tok/s"
          values={parsed.decodeSeries}
          live={busy}
        />
        <Sparkline
          label="Prefill"
          unit="tok/s"
          values={parsed.prefillSeries}
          live={busy}
        />
        <Sparkline
          label="TTFT"
          unit="ms"
          values={parsed.ttftSeries}
          live={busy}
        />
      </div>

      <div className="track-gauges">
        <Gauge
          label="KV cache hit"
          unit="%"
          values={parsed.cacheSeries}
          tone="good-high"
          live={busy}
        />
        <Gauge
          label="Host CPU"
          unit="%"
          values={parsed.hostSeries}
          tone="heat"
          live={online}
        />
      </div>

      </>}
      {gpu ? (
        <div className="gpu">
          <div className="gpu-head">
            <div>
              <div className="eyebrow">GPU · {gpu.name}</div>
              <h3 className="gpu-title">HARDWARE</h3>
            </div>
          </div>
          <div className="gpu-readout">
            <div className="track-cell">
              <span>VRAM</span>
              <strong>
                {gpu.vramUsedMib === null || !gpu.vramTotalMib
                  ? "—"
                  : `${(gpu.vramUsedMib / 1024).toFixed(1)} / ${(gpu.vramTotalMib / 1024).toFixed(1)} GB`}
              </strong>
            </div>
            <div className="track-cell">
              <span>Utilization</span>
              <strong>
                {gpu.utilization === null
                  ? "—"
                  : `${gpu.utilization.toFixed(0)}%`}
              </strong>
            </div>
            <div className="track-cell">
              <span>Temp</span>
              <strong>
                {gpu.temperatureC === null
                  ? "—"
                  : `${gpu.temperatureC.toFixed(0)}°C`}
              </strong>
            </div>
            <div className="track-cell">
              <span>Power</span>
              <strong>
                {gpu.powerW === null ? "—" : `${gpu.powerW.toFixed(0)} W`}
              </strong>
            </div>
          </div>
          <div className="track-gauges">
            <Gauge
              label="VRAM used"
              unit="%"
              values={vramSeries}
              tone="heat"
              live={online}
            />
            <Gauge
              label="GPU utilization"
              unit="%"
              values={utilSeries}
              tone="heat"
              live={online}
            />
          </div>
          <div className="gpu-histos">
            <Histogram label="Temp" unit="°C" values={tempSeries} />
            <Histogram label="Power" unit="W" values={powerSeries} />
            <Histogram label="Util" unit="%" values={utilSeries} />
            <Histogram label="VRAM" unit="%" values={vramSeries} />
          </div>
        </div>
      ) : (
        <div className="gpu gpu-none">
          <span>GPU telemetry unavailable — nvidia-smi not found</span>
        </div>
      )}

      {!noLogs && <div className="track-feed">
        <div className="feed-head">
          <span>Event log</span>
          <span>{parsed.feed.length} events · newest first</span>
        </div>
        {parsed.feed.length === 0 && (
          <div className="track-empty">
            {online
              ? "Waiting for engine stats in the log stream…"
              : "Engine not connected."}
          </div>
        )}
        {parsed.feed
          .slice()
          .reverse()
          .map(({ seq, event }) => (
            <div key={seq} className={`track-line ${event.kind}`}>
              {describe(event)}
            </div>
          ))}
      </div>}
    </div>
  );
}

function pushSeries(series: number[], value: number | null) {
  if (value === null) return;
  series.push(value);
  if (series.length > SERIES_MAX) series.shift();
}

function Histogram({
  label,
  unit,
  values,
}: {
  label: string;
  unit: string;
  values: number[];
}) {
  if (values.length === 0) return null;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const avg = values.reduce((a, b) => a + b, 0) / values.length;
  const latest = values[values.length - 1];
  const span = Math.max(max - min, 0.001);
  const bars = values.slice(-60);
  const barHeight = (v: number) => 12 + ((v - min) / span) * 88;
  return (
    <div className="histo">
      <div className="histo-head">
        <span>
          {label} <i>{unit}</i>
        </span>
        <strong>{latest.toFixed(1)}</strong>
      </div>
      <div className="histo-bars">
        {bars.map((v, i) => (
          <span
            key={i}
            className={i === bars.length - 1 ? "last" : undefined}
            style={{ height: `${barHeight(v)}%` }}
          />
        ))}
      </div>
      <div className="histo-foot">
        <span>{min.toFixed(1)}</span>
        <span>{avg.toFixed(1)}</span>
        <span>{max.toFixed(1)}</span>
      </div>
    </div>
  );
}

function Gauge({
  label,
  unit,
  values,
  tone,
  live,
}: {
  label: string;
  unit: string;
  values: number[];
  tone: "heat" | "good-high";
  live: boolean;
}) {
  const n = values.length;
  const last = n ? values[n - 1] : null;
  const min = n ? Math.min(...values) : null;
  const max = n ? Math.max(...values) : null;
  const avg = n ? values.reduce((a, b) => a + b, 0) / n : null;
  const pct = last === null ? 0 : Math.min(100, Math.max(0, last));
  const cls = ["gauge", tone, live && last !== null ? "live" : ""]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={cls}>
      <div className="gauge-head">
        <span className="gauge-label">{label}</span>
        <span className="gauge-value">
          {last === null ? "—" : last.toFixed(1)}
          <em>{unit}</em>
        </span>
      </div>
      <div className="gauge-bar">
        <div
          className="gauge-fill"
          style={{ clipPath: `inset(0 ${(100 - pct).toFixed(2)}% 0 0)` }}
        />
        <div className="gauge-tip" style={{ left: `${pct.toFixed(2)}%` }} />
      </div>
      <div className="gauge-foot">
        <span>min {min === null ? "—" : min.toFixed(1)}</span>
        <span>avg {avg === null ? "—" : avg.toFixed(1)}</span>
        <span>max {max === null ? "—" : max.toFixed(1)}</span>
        <span>{n} pts</span>
      </div>
    </div>
  );
}

function describe(
  event: ThroughputEvent | ReqStartEvent | ReqDoneEvent,
): string {
  switch (event.kind) {
    case "throughput":
      return [
        `decode ${event.decode === null ? "—" : `${event.decode.toFixed(1)} tok/s`}`,
        event.prefill === null
          ? null
          : `prefill ${event.prefill.toFixed(1)} tok/s`,
        `running ${event.running}`,
        event.hostPct === null ? null : `host ${event.hostPct.toFixed(1)}%`,
      ]
        .filter(Boolean)
        .join(" · ");
    case "req-start":
      return `req#${event.req} started · ${event.messages ?? "?"} messages${
        event.thinking ? ` · thinking ${event.thinking}` : ""
      }`;
    case "req-done":
      return [
        event.slot === undefined ? "req#" + event.req + " done" : "Slot " + event.slot + " done",
        event.acceptance === undefined ? null : event.acceptance + "% accepted",
        event.draftLength === undefined ? null : event.draftLength + " tokens/window",
        event.output === null ? null : `${event.output} tok out`,
        event.ttftMs === null ? null : `TTFT ${event.ttftMs}ms`,
        event.totalS === null ? null : `total ${event.totalS}s`,
        event.cachePct === null ? null : `cache ${event.cachePct.toFixed(1)}%`,
        event.decode === null
          ? null
          : `decode ${event.decode.toFixed(1)} tok/s`,
      ]
        .filter(Boolean)
        .join(" · ");
  }
}