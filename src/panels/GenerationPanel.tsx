import {
  formatTokens, generationEffortsFor, generationFields, outputs, samplingWarnings, setOverride,
} from "../runtimeSettings";
import type { BackendCapability, GenerationSettings, RuntimeSettings } from "../types";
import { Glyph } from "../Glyph";

const ranges = {
  temperature: [0, 2, 0.05], topP: [0, 1, 0.01], minP: [0, 1, 0.01],
  presencePenalty: [-2, 2, 0.1], frequencyPenalty: [-2, 2, 0.1], repeatPenalty: [0.5, 1.5, 0.05],
};

export function GenerationPanel({
  capability, runtime, onRuntimeChange, generation, onGenerationChange, piConfigured,
}: {
  capability: BackendCapability;
  piConfigured?: boolean;
  runtime: RuntimeSettings;
  onRuntimeChange: (next: RuntimeSettings) => void;
  generation: GenerationSettings;
  onGenerationChange: (next: GenerationSettings) => void;
}) {
  const efforts = generationEffortsFor(capability);
  const warnings = samplingWarnings(runtime, generation);
  const fields = generationFields(runtime, capability, generation, piConfigured);
  const available = fields.filter(f => f.optional && !f.enabled);
  const overrides = fields.filter(f => f.enabled);
  const fixed = fields.filter(f => !f.optional && f.destination !== "Saved only");

  function field({ key, label, value, token, enabled, destination }: typeof fields[number]) {
    const id = `generation-${key}`;
    function update(next: string) {
      onGenerationChange({ ...generation, [key]: key === "reasoningEffort" ? next : Number(next) });
    }
    function control() {
      if (key === "maxTokens") {
        const choices = outputs.includes(generation.maxTokens) ? outputs : [...outputs, generation.maxTokens];
        return <select id={id} value={value} onChange={e => update(e.target.value)}>
          {choices.map(n => <option key={n} value={n}>{formatTokens(n)} / {n.toLocaleString()}</option>)}
        </select>;
      }
      if (key === "reasoningEffort") {
        return <select id={id} value={value} onChange={e => update(e.target.value)}>
          {efforts.map(level => <option key={level} value={level}>{level.toUpperCase()}</option>)}
        </select>;
      }
      if (key === "topK") {
        return <input id={id} type="number" min={0} step={1} value={value} onChange={e => update(e.target.value)} />;
      }
      const [min, max, step] = ranges[key];
      return <div className="range">
        <input id={id} type="range" value={value} min={min} max={max} step={step}
          onChange={e => update(e.target.value)} />
        <output htmlFor={id}>{Number(value).toFixed(step < 0.1 ? 2 : 1)}</output>
      </div>;
    }
    return <div className="field generation-field" key={key}>
      <span>
        <label htmlFor={id}>{label}</label>
        {enabled ? <button type="button" className="generation-reset"
          aria-label={`Remove ${label} override`} onClick={() => onRuntimeChange(setOverride(runtime, token, false))}>Remove</button>
          : destination === "Pi config" || destination === "Client limit" ? <em>{destination}</em>
          : null}
      </span>
      {control()}
    </div>;
  }

  const temp = [...fixed, ...overrides].find(f => f.key === "temperature");
  const summary = [[...fixed, ...overrides].some(f => f.key === "maxTokens") ? `${formatTokens(generation.maxTokens)} output` : "",
    temp && temp.destination !== "Pi config" ? `Temp ${temp.value}` : "",
    overrides.length ? `${overrides.length} override${overrides.length === 1 ? "" : "s"}` : "",
  ].filter(Boolean).join(" · ");

  return <details className="panel generation-defaults">
    <summary>
      <Glyph name="sliders" size={19} />
      <h2>Generation defaults</h2>
      <span>{warnings.length ? "Review settings" : summary}</span>
      <Glyph name="arrow" size={15} />
    </summary>
    <div className="panel-body">
      <p className="runtime-message">
        {available.length ? "Unset values come from the engine. " : ""}Changes apply at launch.
        {piConfigured && ` Pi uses the saved temperature of ${generation.temperature}.`}
      </p>
      {warnings.map(message => <p role="status" className="generation-warning" key={message}>{message}</p>)}
      <div className="field-grid">
        {fixed.map(field)}
        {!!available.length && <label className="field generation-field">
          <span>Add setting</span>
          <select value="" onChange={event => {
            const selected = available.find(f => f.key === event.target.value);
            if (selected) onRuntimeChange(setOverride(runtime, selected.token, true));
          }}>
            <option value="" disabled>Choose a setting…</option>
            {available.map(f => <option key={f.key} value={f.key}>{f.label} · {f.value}</option>)}
          </select>
        </label>}
        {overrides.map(field)}
      </div>
    </div>
  </details>;
}
