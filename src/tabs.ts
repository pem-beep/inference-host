export const tabs = {
  control: "Runtime",
  engines: "Engines",
  models: "Models",
  track: "Monitor",
  help: "Help",
} as const;

export type Tab = keyof typeof tabs;
