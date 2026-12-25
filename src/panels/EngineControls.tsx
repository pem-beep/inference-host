import { controlActive, setEngineControl } from "../runtimeSettings";
import type { EngineControl, EngineControlValue, ModelInfo, RuntimeSettings } from "../types";

const basaltLabels = new Map([
  ["off", "Off"], ["dynamic", "Dynamic"], ["cpu", "CPU"], ["dflash2", "DFlash2"], ["mtp", "MTP"],
]);

function basaltHint(id: string, model?: ModelInfo) {
  switch (id) {
    case "drafter": return model?.canSelectDrafter ? `In pack · ${model.acceleration}`
      : "Manual selection needs a compatible pack with both drafters.";
    case "draftWindow": return "Includes the accepted token. The maximum depends on the model and slots.";
    case "vision": return "Requires vision weights. CPU uses a separate encoder.";
    case "reasoningBudget": return "Thinking tokens. Leave room for the answer. Zero removes the budget cap.";
  }
}

export function EngineControls({ controls = [], runtime, model, onRuntimeChange }: {
  controls?: EngineControl[];
  runtime: RuntimeSettings;
  model?: ModelInfo;
  onRuntimeChange: (next: RuntimeSettings) => void;
}) {
  const saved = runtime.controls ?? {};
  const basalt = runtime.backend === "Basalt";
  const removed = Object.keys(saved).filter(key => !controls.some(control => control.id === key));
  if (!controls.length && !removed.length) return null;

  function update(key: string, value?: EngineControlValue) {
    onRuntimeChange(setEngineControl(runtime, key, value));
  }

  function field(control: EngineControl) {
    const { id, label, flag } = control;
    const inputId = `engine-control-${id}`;
    const value = Object.hasOwn(saved, id) ? saved[id] : undefined;
    const hint = basalt && basaltHint(id, model);
    const drafter = basalt && id === "drafter";
    const incompatible = drafter && !model?.canSelectDrafter && (value === "dflash2" || value === "mtp");
    const vision = basalt && id === "vision";
    const set = (next?: EngineControlValue) => update(id, next);
    const numeric = control.type === "integer" || control.type === "number";
    const stale = value !== undefined && (control.type === "choice" ? typeof value !== "string" || !control.options.includes(value)
      : control.type === "boolean" ? typeof value !== "boolean"
      : typeof value !== "number" || (control.type === "integer" && !Number.isSafeInteger(value))
      || (control.min !== undefined && value < control.min) || (control.max !== undefined && value > control.max));
    return <div key={id} className="field generation-field">
      <span>
        <label htmlFor={inputId} title={flag}>{label}</label>
        {value !== control.default && <button type="button" className="generation-reset"
          aria-label={`Reset ${label}`} onClick={() => set(control.default)}>Reset</button>}
      </span>
      {numeric ? <input id={inputId} type="number" form="preset-save" placeholder={basalt ? "Automatic" : "Engine default"}
        step={control.type === "integer" ? 1 : "any"} min={control.min} max={control.max}
        value={typeof value === "number" ? value : ""}
        onChange={event => {
          const input = event.target;
          if (Number.isFinite(input.valueAsNumber)) set(input.valueAsNumber);
          else if (!input.validity.badInput) set();
        }} />
        : control.type === "choice" ? <select id={inputId} value={stale ? "" : String(value ?? "")}
          onChange={event => set(event.target.value || undefined)}>
          <option value="">{drafter ? "Automatic" : vision ? "Engine default (Off)" : "Engine default"}</option>
          {control.options.map(option => <option key={option} value={option}
            disabled={drafter && option !== "off" && !model?.canSelectDrafter}>
            {basalt ? basaltLabels.get(option) ?? option : option}
          </option>)}
        </select> : <select id={inputId} value={value === true ? "send" : value === false ? "omit" : ""}
          onChange={event => set(event.target.value === "" ? undefined : event.target.value === "send")}>
          <option value="">Engine default</option>
          <option value="omit">Omit flag</option>
          <option value="send">Send flag</option>
        </select>}
      {incompatible ? <small role="alert">Unavailable for this file. Choose Automatic or Off.</small>
        : hint ? <small>{hint}</small> : <small><code>{flag}</code>
        {numeric && control.min !== undefined && ` · Min ${control.min}`}
        {numeric && control.max !== undefined && ` · Max ${control.max}`}
      </small>}
      {stale && <small role="alert">Saved value “{String(value)}” is no longer supported. Reset or replace it.</small>}
    </div>;
  }

  return <div className="field-grid engine-controls">
    {controls.filter(control => controlActive(control, runtime)).map(field)}
    {removed.map(id => <div className="field generation-field" key={id}>
      <span>{id}
        <button type="button" className="generation-reset" aria-label={`Remove ${id}`}
          onClick={() => update(id)}>Remove</button>
      </span>
      <small role="alert">This engine no longer defines this setting. Saved value “{String(saved[id])}”.</small>
    </div>)}
  </div>;
}
