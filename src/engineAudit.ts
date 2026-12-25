// Reviewed references only. Never execute a user-supplied CLI to populate the engine list.
// See docs/COMPATIBILITY.md for sources and how to refresh these notes.
const references = new Map([
  ["Basalt", {
    source: "Basalt 0.11.0 · CLI help",
    note: "Automatic leaves the drafter to Basalt. Manual selection requires a recognized Qwen4-Exp pack with both drafters. KV precision, draft window and vision support depend on the model and GPU layout. Maximum response applies only to client settings.",
  }],
  ["Infernix", {
    source: "Infernix 2026.12.21 · CLI help",
    note: "Top K accepts 0–20 for most models and 0–64 for Muse. The host omits repeat penalty and reasoning effort. VQ2 is absent from this build’s help.",
  }],
  ["NInfer", {
    source: "NInfer schema 1882c6ad · Docker CLI help",
    note: "The reviewed image listed the same flags as the schema. Top K accepts 0–20, with 0 selecting 20. The host omits repeat penalty and reasoning effort.",
  }],
  ["Strata", {
    source: "Strata c62d5e3a · source and native help",
    note: "Strata reads sampling defaults from the generated configuration. Top K accepts 1–64. Top P and repeat must be positive. Presence and frequency penalties must be nonnegative.",
  }],
  ["llama.cpp", {
    source: "llama.cpp 18e1bd7e5 · CLI help",
    note: "DFlash2 requires a matching target and draft pair. Set reasoning effort in Generation defaults to pass it to the chat template.",
  }],
]);

export function engineReference(id: string, fast: boolean) {
  if (id === "llama.cpp" && fast) return {
    source: "llama.cpp f280b2698 · FastMTP CLI help",
    note: "Lists draft-mtp and draft-dflash. This build omits draft-dflash2. Set reasoning effort in Generation defaults to pass it to the chat template.",
  };
  return references.get(id);
}

export const vq2Warning = "VQ2 is absent from Infernix 2026.12.21 help. Check your build before starting.";
