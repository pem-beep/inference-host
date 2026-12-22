import { Glyph } from "./Glyph";
import type { ReactNode } from "react";

export function Panel({
  number,
  title,
  children,
}: {
  number: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="panel">
      <header>
        <Glyph name={number === "01" ? "engines" : number === "02" ? "sliders" : "presets"} size={19} />
        <h2>{title}</h2>
      </header>
      <div className="panel-body">{children}</div>
    </section>
  );
}

export function Field({
  label,
  badge,
  children,
}: {
  label: string;
  badge?: string;
  children: ReactNode;
}) {
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: Each caller supplies its nested control through children.
    <label className="field">
      <span>
        {label}
        {badge && !["Preset", "Live", "Restart"].includes(badge) && <em>{badge}</em>}
      </span>
      {children}
    </label>
  );
}

export function Range({
  label,
  value,
  min,
  max,
  step,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label} badge="Live">
      <div className="range">
        <input
          type="range"
          value={value}
          min={min}
          max={max}
          step={step}
          onChange={(event) => onChange(Number(event.target.value))}
        />
        <output>{value.toFixed(step < 0.1 ? 2 : 1)}</output>
      </div>
    </Field>
  );
}

export function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="metric">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}
