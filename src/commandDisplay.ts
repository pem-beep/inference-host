import type { LaunchPlan } from "./types";

// Display argument boundaries. This is not a shell command or a launch path.
export function argument(value: string) {
  if (/^[\w./:@+-]+$/.test(value)) return value;
  return JSON.stringify(value).replace(/\p{Bidi_Control}/gu,
    char => `\\u${char.charCodeAt(0).toString(16).padStart(4, "0")}`);
}

export function displayCommand(plan: LaunchPlan) {
  return [plan.program, ...plan.args].map(argument).join(" ");
}
