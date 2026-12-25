import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { startGpuPolling } from "./gpuPolling";
import type { BootstrapData, RuntimeStatus } from "./types";

type Sample = Record<"decode" | "prefill" | "running" | "generated" | "requests" |
  "meanDecode" | "meanTtftMs" | "cachePct" | "draftOffered" | "draftAccepted", number | null>;

export function draftSummary(offered: number | null, accepted: number | null) {
  if (offered === null) return "Unavailable";
  if (offered === 0) return "No proposals yet";
  if (accepted === null || accepted > offered) return offered.toLocaleString() + " proposed";
  const rate = (100 * accepted / offered).toFixed(1);
  return `${rate}% · ${accepted.toLocaleString()} of ${offered.toLocaleString()}`;
}

export function Performance({ status, capabilities }: {
  status: RuntimeStatus;
  capabilities: BootstrapData["capabilities"];
}) {
  if (status.phase !== "ready") return <p>Start a managed server to see token speed.</p>;
  if (!status.backend || !capabilities[status.backend]?.cli?.metrics) {
    return <p>This engine has no numeric metrics configured.</p>;
  }
  return <Charts basalt={capabilities[status.backend].cli?.metrics === "basalt"} key={[status.backend, status.model, status.launchId].join("/")} />;
}

function Charts({ basalt }: { basalt: boolean }) {
  const [samples, setSamples] = useState<Sample[] | null>([]);
  useEffect(() => startGpuPolling(
    () => invoke<Sample | null>("runtime_performance"),
    sample => setSamples(old => sample ? [...(old ?? []).slice(-119), sample] : null),
    document, 1000,
  ), []);
  const current = samples?.at(-1);
  if (!samples) return <p>Metrics unavailable. Check that the server has metrics enabled.</p>;
  const series = (key: keyof Sample) => samples.map(s => s[key]).filter((v): v is number => v !== null);
  const live = (current?.running ?? 0) > 0;
  return <section className="performance" aria-label="Server performance">
    <div className="track-readout">
      <div className="track-cell"><span>Running</span><strong>{current?.running ?? "—"}</strong></div>
      <div className="track-cell"><span>Tokens out</span><strong>{current?.generated?.toLocaleString() ?? "—"}</strong></div>
      <div className="track-cell"><span>Avg decode</span><strong>{current?.meanDecode?.toFixed(1) ?? "—"} tok/s</strong></div>
      <div className="track-cell"><span>Cache hits</span><strong>{current?.cachePct?.toFixed(1) ?? "—"}%</strong></div>
      {basalt && <div className="track-cell draft-acceptance">
        <span>Drafts accepted · session</span>
        <strong>{current ? draftSummary(current.draftOffered, current.draftAccepted) : "—"}</strong>
      </div>}
    </div>
    <div className="track-plots">
      <Sparkline label="Decode" unit="tok/s" values={series("decode")} live={live} />
      <Sparkline label="Prefill" unit="tok/s" values={series("prefill")} live={live} />
      <Sparkline label="Avg first token" unit="ms" values={series("meanTtftMs")} live={live} />
    </div>
  </section>;
}

export function Sparkline({
  label,
  unit,
  values,
  live,
  unavailable = false,
}: {
  label: string;
  unit: string;
  values: number[];
  live: boolean;
  unavailable?: boolean;
}) {
  if (unavailable) return (
    <div className="plot"><div className="plot-head"><span className="plot-label">{label}</span></div>
      <div className="plot-body"><div className="plot-empty">Sensor unavailable</div></div>
    </div>
  );
  const W = 100;
  const H = 40;
  const PX = 3;
  const PT = 5;
  const PB = 4;
  const n = values.length;
  const max = n ? Math.max(...values) : 1;
  const innerH = H - PT - PB;
  const toX = (i: number) =>
    n <= 1 ? W / 2 : PX + (i / (n - 1)) * (W - PX * 2);
  const toY = (v: number) => H - PB - (v / (max || 1)) * innerH;
  const points = values.map(
    (v, i) => `${toX(i).toFixed(2)},${toY(v).toFixed(2)}`,
  );
  const line = points.length ? `M ${points.join(" L ")}` : "";
  const area = points.length
    ? `${line} L ${toX(n - 1).toFixed(2)},${(H - PB).toFixed(2)} L ${toX(0).toFixed(2)},${(H - PB).toFixed(2)} Z`
    : "";
  const last = n ? values[n - 1] : null;
  const min = n ? Math.min(...values) : null;
  const avg = n ? values.reduce((a, b) => a + b, 0) / n : null;

  return (
    <div className="plot">
      <div className="plot-head">
        <span className="plot-label">{label}</span>
        <span className="plot-value">
          {last === null ? "—" : last.toFixed(1)}
          <em>{unit}</em>
        </span>
      </div>
      <div className="plot-body">
        {n < 2 ? (
          <div className="plot-empty">Collecting samples…</div>
        ) : (
          <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
            {[1, 2, 3].map((q) => (
              <line
                key={q}
                x1={PX}
                x2={W - PX}
                y1={PT + (innerH * q) / 4}
                y2={PT + (innerH * q) / 4}
                className="plot-grid"
                vectorEffect="non-scaling-stroke"
              />
            ))}
            <path d={area} className="plot-area" />
            <path
              d={line}
              className="plot-line"
              vectorEffect="non-scaling-stroke"
            />
            <path
              d={`M ${toX(n - 1).toFixed(2)} ${toY(values[n - 1]).toFixed(2)}`}
              className={`plot-dot${live ? " live" : ""}`}
              vectorEffect="non-scaling-stroke"
            />
          </svg>
        )}
      </div>
      <div className="plot-foot">
        <span>min {min === null ? "—" : min.toFixed(1)}</span>
        <span>avg {avg === null ? "—" : avg.toFixed(1)}</span>
        <span>max {n ? max.toFixed(1) : "—"}</span>
        <span>{n} pts</span>
      </div>
    </div>
  );
}
