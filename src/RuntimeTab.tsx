import { engineIds } from "./engines";
import { RuntimePanel } from "./panels/RuntimePanel";
import { EnginePanel } from "./panels/EnginePanel";
import { GenerationPanel } from "./panels/GenerationPanel";
import { PresetsPanel } from "./panels/PresetsPanel";
import type { BootstrapData, RuntimeSettings } from "./types";
import type { useRuntime } from "./useRuntime";

export function RuntimeTab({
  controller,
  onSetup,
  data,
  runtime,
  storageBusy,
  dockerNames,
}: {
  onSetup?: () => void;
  controller: ReturnType<typeof useRuntime>;
  data: BootstrapData;
  runtime: RuntimeSettings;
  storageBusy: boolean;
  dockerNames: string[] | null;
}) {
  const { actions, status, generation, logs, output } = controller;

  return (
    <div className="runtime-layout">
      <RuntimePanel
        onSetup={onSetup}
        ninferConfigured={!!data.ninferDocker}
        capabilities={data.capabilities}
        status={status}
        runtime={runtime}
        models={data.models}
        modelDir={data.modelDir}
        actions={actions}
        storageBusy={storageBusy}
        dockerNames={dockerNames}
        output={output}
        logs={logs}
      />
      <div className="runtime-columns">
        <div className="runtime-column">
          <EnginePanel
            data={data}
            runtime={runtime}
            onRuntimeChange={controller.setRuntime}
            dockerNames={dockerNames}
          />
          <GenerationPanel
            capability={data.capabilities[runtime.backend]}
            piConfigured={data.piConfigured}
            runtime={runtime}
            onRuntimeChange={controller.setRuntime}
            generation={generation}
            onGenerationChange={controller.setGeneration}
          />
        </div>
        <div className="runtime-column">
          <PresetsPanel
            data={data}
            backends={engineIds(data.capabilities)}
            presets={data.presets}
            baseline={controller.baseline}
            presetName={controller.presetName}
            onPresetNameChange={controller.setPresetName}
            busy={controller.presetBusy}
            onSave={actions.save}
            onRemove={actions.remove}
            onApply={actions.apply}
            runtime={runtime}
            generation={generation}
          />
        </div>
      </div>
    </div>
  );
}
