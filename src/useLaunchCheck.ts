import { useEffect, useState } from "react";
import { previewLaunch } from "./api";
import { displayCommand } from "./commandDisplay";
import type { Preset } from "./types";

// The same Rust planner validates preview, launch and the inline check.
// Match the result to the exact inputs, including a refreshed catalog.
export function useLaunchCheck(preset: Preset | null) {
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{ preset: Preset; attempt: number; error: string; command: string }>();
  useEffect(() => {
    if (!preset) {
      setResult(undefined);
      return;
    }
    let active = true;
    const timer = setTimeout(async () => {
      let error = "";
      let command = "";
      try { command = displayCommand(await previewLaunch(preset)); }
      catch (reason) { error = String(reason) || "Could not check launch settings."; }
      if (active) setResult({ preset, attempt, error, command });
    }, 160);
    return () => { active = false; clearTimeout(timer); };
  }, [preset, attempt]);
  const current = result?.preset === preset && result?.attempt === attempt;
  return {
    pending: !!preset && !current,
    error: current ? result?.error : undefined,
    command: current ? result?.command : undefined,
    retry: () => setAttempt(n => n + 1),
  };
}
