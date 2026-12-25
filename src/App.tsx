import { useEffect, useState } from "react";
import { defaultRuntime, needsSetup } from "./runtimeSettings";
import { Setup } from "./Setup";
import { RuntimeTab } from "./RuntimeTab";
import { TabBar } from "./TabBar";
import { tabs } from "./tabs";
import { TabViews } from "./TabViews";
import { useRuntime } from "./useRuntime";

import mark from "../src-tauri/icons/host.svg";
import { contours, Glyph } from "./Glyph";

import { activeBackend, ManageEngines, visibleData } from "./ManageEngines";
import { endpoint } from "./clientConfigs";

function Endpoint() {
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 1800);
    return () => window.clearTimeout(timer);
  }, [notice]);
  async function copy() {
    try {
      await navigator.clipboard.writeText(endpoint);
      setNotice("Copied");
    } catch {
      setNotice("Select to copy");
    }
  }
  return (
    <div className="endpoint">
      <span aria-live="polite">{notice || "API"}</span>
      <code>{endpoint}</code>
      <button type="button" aria-label="Copy API endpoint" title="Copy API endpoint" onClick={copy}>
        <Glyph name={notice === "Copied" ? "check" : "copy"} size={16} />
      </button>
    </div>
  );
}

export default function App() {
  const controller = useRuntime();
  const { data: all, hidden, setHidden, runtime, status, logs, setData, error } =
    controller;
  const [storageBusy, setStorageBusy] = useState(false);
  const [dockerNames, setDockerNames] = useState<string[] | null>(null);
  // Keep changes on disk separate from the running registry until restart.
  const [installedEngines, setInstalledEngines] = useState<string[]>();
  const { tab, setTab } = controller;

  // undefined only until the user has opened or dismissed first-run setup.
  const [setup, setSetup] = useState<boolean>();
  if (!all || !runtime) {
    if (!error) return null;
    return (
      <main className="startup-error" role="alert">
        <h1>Couldn’t open Inference Host</h1>
        <p>{error}</p>
        <button type="button" className="primary" onClick={() => window.location.reload()}>Try again</button>
      </main>
    );
  }

  const canConfigure = (status.phase === "stopped" || status.phase === "failed")
    && !storageBusy && !controller.actions.busy && !controller.presetBusy;
  const active = activeBackend(status);
  const data = visibleData(all, hidden, active ?? runtime.backend);
  function changeEngines(next: string[]) {
    if (!all || !runtime) return;
    const updated = visibleData(all, next, active);
    if (!Object.hasOwn(updated.capabilities, runtime.backend)) {
      const ids = Object.keys(updated.capabilities);
      const backend = ids.find(id => updated.models[id].length) ?? ids[0];
      controller.setRuntime(defaultRuntime(updated, backend));
      controller.setPresetName("");
    }
    setHidden(next);
  }

  return (
    <main className="group-core">
      {(setup ?? (canConfigure && needsSetup(all))) && <Setup
        data={data}
        initialBackend={setup ? runtime.backend : undefined}
        onClose={() => setSetup(false)}
        onSaved={async backend => {
          await controller.reloadSetup(backend);
          setDockerNames(null);
          setSetup(false);
          setTab("runtime");
        }}
      />}
      <header className="masthead">
        <div className="brand"><img src={mark} alt="" /><h1>Inference Host</h1></div>
        <TabBar tab={tab} disabled={storageBusy} onTabChange={setTab} />
        <Endpoint />
      </header>
      {tab !== "runtime" && (
        <div className="page-header panel">
          {contours}
          <h2><Glyph name={tab} size={23} />{tabs[tab]}</h2>
          {tab === "engines" ? <div className="engine-tools">
            {canConfigure && <button type="button" className="manage-engines" onClick={() => setSetup(true)}>Local setup</button>}
            <ManageEngines all={all} visible={data} active={active} disabled={storageBusy} onChange={changeEngines}
              canConfigure={canConfigure} installed={installedEngines ?? all.pendingEngines ?? all.installedEngines} onInstalled={setInstalledEngines} />
          </div> : <div className="runtime-strip">
            <i className={`status-dot ${status.phase}`} />
            <span>{status.phase}</span>
            <strong>{status.backend}</strong>
            <code>{status.model}</code>
          </div>}
        </div>
      )}
      {tab === "runtime" && (
        <RuntimeTab
          controller={controller}
          onSetup={canConfigure ? () => setSetup(true) : undefined}
          data={data}
          runtime={runtime}
          storageBusy={storageBusy}
          dockerNames={dockerNames}
        />
      )}
      <TabViews
        navigate={setTab}
        current={runtime}
        tab={tab}
        data={data}
        status={status}
        logs={logs}
        onSelect={(backend, file) => {
          if (tab === "engines" && runtime.backend === backend && runtime.model === file) {
            setTab("runtime");
            return;
          }
          const model = data.models[backend].find((item) => item.file === file);
          const selected = defaultRuntime(data, backend, model);
          if (runtime.backend === backend) selected.controls = runtime.controls;
          controller.setRuntime(selected);
          controller.setPresetName("");
          setTab("runtime");
        }}
        onDockerInventory={setDockerNames}
        onDockerBusy={setStorageBusy}
        onCatalogueChanged={(next) => {
          setData(next);
          if (!next.models[runtime.backend].some((model) => model.file === runtime.model)) {
            controller.setRuntime(defaultRuntime(next, runtime.backend));
            controller.setPresetName("");
          }
        }}
      />
    </main>
  );
}
