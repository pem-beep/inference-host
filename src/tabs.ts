export const tabs = {
  control: "Runtime",
  engines: "Engines",
  models: "Models",
  track: "Monitor",
} as const;

export type Tab = keyof typeof tabs;
