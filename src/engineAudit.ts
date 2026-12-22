// Reviewed references only. Never execute a user-supplied CLI to populate this panel.
// See docs/COMPATIBILITY.md for sources and how to refresh these notes.
const references = new Map([
  ["Basalt", {
    source: "Basalt 0.10.0 · CLI help",
    note: "Packs can offer MTP, DFlash2 or a combined mode. Basalt chooses based on the pack and GPU layout. Available KV formats vary by model.",
  }],
  ["Infernix", {
    source: "Infernix 2026.12.21 · CLI help",
    note: "Lists MTP, DFlash, DFlash2, DSpark and DSpine. VQ2 is absent from the KV options in this build.",
  }],
  ["NInfer", {
    source: "NInfer 1882c6ad · source schema",
    note: "Lists MTP, DFlash and DFlash2. This revision also accepts FP8, NVFP4 and K8V4. The local Docker image may differ.",
  }],
  ["Strata", {
    source: "Strata c62d5e3a · source and native help",
    note: "The native engine lists FP16, INT8, Q4_0 and K8V4. The MTP verification window can vary with suffix drafting.",
  }],
  ["llama.cpp", {
    source: "llama.cpp 18e1bd7e5 · CLI help",
    note: "Includes draft-mtp, draft-dflash and draft-dflash2. This host binds DFlash2 only for a recognized target and draft pair.",
  }],
]);

export function engineReference(id: string, fast: boolean) {
  if (id === "llama.cpp" && fast) return {
    source: "llama.cpp f280b2698 · FastMTP CLI help",
    note: "Lists draft-mtp and draft-dflash. This build does not list draft-dflash2.",
  };
  return references.get(id);
}

export const vq2Warning = "VQ2 is absent from Infernix 2026.12.21 help. Check your build before starting.";
