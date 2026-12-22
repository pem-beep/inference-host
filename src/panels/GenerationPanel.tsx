import {
  generationEffortsFor,
  formatTokens,
  outputs,
  resolveEffort,
} from "../runtimeSettings";
import type { BackendCapability, GenerationSettings } from "../types";
import { Field, Panel, Range } from "../ui";

export function GenerationPanel({
  capability,
  generation,
  onGenerationChange,
}: {
  capability: BackendCapability;
  generation: GenerationSettings;
  onGenerationChange: (next: GenerationSettings) => void;
}) {
  const efforts = generationEffortsFor(capability);
  return (
    <Panel number="02" title="Generation">
      <p className="runtime-message">Presets retain these values. Inspect the launch command to see which ones the engine receives. Clients can supply their own request settings.</p>
      <div className="field-grid">
        <Field label="Maximum response" badge="Preset">
          <select
            value={generation.maxTokens}
            onChange={(event) =>
              onGenerationChange({
                ...generation,
                maxTokens: Number(event.target.value),
              })
            }
          >
            {outputs.map((value) => (
              <option value={value} key={value}>
                {formatTokens(value)} / {value.toLocaleString()}
              </option>
            ))}
          </select>
        </Field>
        <Range
          label="Temperature"
          value={generation.temperature}
          min={0}
          max={1.5}
          step={0.05}
          onChange={(temperature) =>
            onGenerationChange({ ...generation, temperature })
          }
        />
        <Range
          label="Top P"
          value={generation.topP}
          min={0}
          max={1}
          step={0.01}
          onChange={(topP) => onGenerationChange({ ...generation, topP })}
        />
        <Range
          label="Min P"
          value={generation.minP}
          min={0}
          max={1}
          step={0.01}
          onChange={(minP) => onGenerationChange({ ...generation, minP })}
        />
        <Field label="Top K" badge="Preset">
          <input
            type="number"
            value={generation.topK}
            min={0}
            max={200}
            onChange={(event) =>
              onGenerationChange({
                ...generation,
                topK: Number(event.target.value),
              })
            }
          />
        </Field>
        <Field label="Reasoning effort" badge="Preset">
          <select
            value={resolveEffort(efforts, generation.reasoningEffort)}
            onChange={(event) =>
              onGenerationChange({
                ...generation,
                reasoningEffort: event.target
                  .value as GenerationSettings["reasoningEffort"],
              })
            }
          >
            {efforts.map((value) => (
              <option value={value} key={value}>
                {value.toUpperCase()}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <details>
        <summary>Penalty controls</summary>
        <div className="field-grid details-grid">
          <Range
            label="Presence"
            value={generation.presencePenalty}
            min={-2}
            max={2}
            step={0.1}
            onChange={(presencePenalty) =>
              onGenerationChange({ ...generation, presencePenalty })
            }
          />
          <Range
            label="Frequency"
            value={generation.frequencyPenalty}
            min={-2}
            max={2}
            step={0.1}
            onChange={(frequencyPenalty) =>
              onGenerationChange({ ...generation, frequencyPenalty })
            }
          />
          <Range
            label="Repeat"
            value={generation.repeatPenalty}
            min={0.5}
            max={1.5}
            step={0.05}
            onChange={(repeatPenalty) =>
              onGenerationChange({ ...generation, repeatPenalty })
            }
          />
        </div>
      </details>
    </Panel>
  );
}
