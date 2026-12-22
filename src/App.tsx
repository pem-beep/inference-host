import { useEffect, useState } from "react";
import { defaultRuntime } from "./runtimeSettings";
import { ControlTab } from "./ControlTab";
import { TabBar } from "./TabBar";
import { type Tab } from "./tabs";
import { TabViews } from "./TabViews";
import { useRuntime } from "./useRuntime";

import mark from "../src-tauri/icons/host.svg";
import { Glyph } from "./Glyph";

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
  const { data, runtime, status, logs, setData, error } =
    controller;
  const [storageBusy, setStorageBusy] = useState(false);
  const [dockerNames, setDockerNames] = useState<string[] | null>(null);
  const [tab, setTab] = useState<Tab>("control");

  if (!data || !runtime) {
    return (
      <main className="loading">
        <div className="eyebrow">INFERENCE HOST</div>
        <h1>{error || "Loading local catalogue..."}</h1>
      </main>
    );
  }

  return (
    <main className="group-core">
      <header className="masthead">
        <div className="brand"><img src={mark} alt="" /><h1>Inference Host</h1></div>
        <TabBar tab={tab} disabled={storageBusy} onTabChange={setTab} />
        <Endpoint />
      </header>
      {tab !== "control" && (
        <div className="runtime-strip">
          <i className={`status-dot ${status.phase}`} />
          <span>{status.phase}</span>
          <strong>{status.backend}</strong>
          <code>{status.model}</code>
        </div>
      )}
      {tab === "control" && (
        <ControlTab
          controller={controller}
          data={data}
          runtime={runtime}
          storageBusy={storageBusy}
          dockerNames={dockerNames}
        />
      )}
      <TabViews
        tab={tab}
        data={data}
        status={status}
        logs={logs}
        onSelect={(backend, file) => {
          const model = data.models[backend].find((item) => item.file === file);
          controller.setRuntime(defaultRuntime(data, backend, model));
          controller.setPresetName("");
          setTab("control");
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