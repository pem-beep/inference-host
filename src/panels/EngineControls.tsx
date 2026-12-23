import { setEngineControl } from "../runtimeSettings";
import type { EngineControl, EngineControlValue, RuntimeSettings } from "../types";

export function EngineControls({ controls = [], runtime, onRuntimeChange }: {
  controls?: EngineControl[];
  runtime: RuntimeSettings;
  onRuntimeChange: (next: RuntimeSettings) => void;
}) {
  const saved = runtime.controls ?? {};
  const removed = Object.keys(saved).filter(key => !controls.some(control => control.id === key));
  if (!controls.length && !removed.length) return null;

  function update(key: string, value?: EngineControlValue) {
    onRuntimeChange(setEngineControl(runtime, key, value));
  }

  function field(control: EngineControl) {
    const { id, label, flag } = control;
    const inputId = `engine-control-${id}`;
    const value = Object.hasOwn(saved, id) ? saved[id] : undefined;
    const set = (next?: EngineControlValue) => update(id, next);
    const numeric = control.type === "integer" || control.type === "number";
    const stale = value !== undefined && (control.type === "choice" ? typeof value !== "string" || !control.options.includes(value)
      : control.type === "boolean" ? typeof value !== "boolean"
      : typeof value !== "number" || (control.type === "integer" && !Number.isSafeInteger(value))
      || (control.min !== undefined && value < control.min) || (control.max !== undefined && value > control.max));
    return <div key={id} className="field generation-field">
      <span>
        <label htmlFor={inputId}>{label}</label>
        {value !== control.default && <button type="button" className="generation-reset"
          aria-label={`Reset ${label}`} onClick={() => set(control.default)}>Reset</button>}
      </span>
      {numeric ? <input id={inputId} type="number" form="preset-save" placeholder="Engine default"
        step={control.type === "integer" ? 1 : "any"} min={control.min} max={control.max}
        value={typeof value === "number" ? value : ""}
        onChange={event => {
          const input = event.target;
          if (Number.isFinite(input.valueAsNumber)) set(input.valueAsNumber);
          else if (!input.validity.badInput) set();
        }} />
        : control.type === "choice" ? <select id={inputId} value={stale ? "" : String(value ?? "")}
          onChange={event => set(event.target.value || undefined)}>
          <option value="">Engine default</option>
          {control.options.map(option => <option key={option} value={option}>{option}</option>)}
        </select> : <select id={inputId} value={value === true ? "send" : ""}
          onChange={event => set(event.target.value === "send")}>
          <option value="">Omit flag</option>
          <option value="send">Send flag</option>
        </select>}
      <small><code>{flag}</code>
        {numeric && control.min !== undefined && ` · Min ${control.min}`}
        {numeric && control.max !== undefined && ` · Max ${control.max}`}
      </small>
      {stale && <small role="alert">Saved value “{String(value)}” is no longer supported. Reset or replace it.</small>}
    </div>;
  }

  return <div className="field-grid engine-controls">
    {controls.map(field)}
    {removed.map(id => <div className="field generation-field" key={id}>
      <span>{id}
        <button type="button" className="generation-reset" aria-label={`Remove ${id}`}
          onClick={() => update(id)}>Remove</button>
      </span>
      <small role="alert">This engine no longer defines this setting. Saved value “{String(saved[id])}”.</small>
    </div>)}
  </div>;
}
