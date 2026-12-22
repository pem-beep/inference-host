import { useState } from "react";
import { endpoint } from "./clientConfigs";
import { Glyph } from "./Glyph";
import { tabs, type Tab } from "./tabs";
import notices from "./fonts/NOTICES.txt?raw";

type Guide = {
  title: string;
  icon: Parameters<typeof Glyph>[0]["name"];
  intro: string;
  steps: [string, string, string?][];
  tip: string;
  target: Exclude<Tab, "help">;
};

export const guides: Guide[] = [
  {
    title: "Start a model", icon: "play", target: "models",
    intro: "Take a model from your local library to a running server. You’ll need a compatible engine and its model files.",
    steps: [
      ["Choose a model", "Use Engines → Manage engines to show the engines you use. Open Models and select the engine beside your file. If several engines match, choose the one you installed. This opens Runtime without starting a server."],
      ["Review the launch", "Choose a context size and number of slots. Start with one slot to keep memory use down. Open Runtime diagnostics and select Inspect command to see exactly what will run."],
      ["Start and verify", "Select Start and wait for Ready. Test endpoint checks the list of served models. Send a short prompt from your client to verify that the model can generate a reply."],
    ],
    tip: "No models listed? Open “Find missing files” to check the directory, file type and engine path.",
  },
  {
    title: "Connect a client", icon: "terminal", target: "control",
    intro: "Your client sends prompts directly to the running server. The local address stays the same when you switch engines.",
    steps: [
      ["Get the model ID", "In Runtime, choose Connect client. Select a model returned by the server. Its ID can be different from the filename."],
      ["Copy a provider", "Choose your client and merge the snippet into its existing settings. For a custom tool, choose Any agent. Use this base URL for an OpenAI-compatible client.", endpoint],
      ["Test your workflow", "Select the new provider in your client. Send a short message, then try a tool call if your agent uses tools. Check the model ID again after switching models."],
    ],
    tip: "The copy dialog never writes settings. Optional file updates for Pi, Hermes and DeepSeek are configured separately.",
  },
  {
    title: "Save a preset", icon: "presets", target: "control",
    intro: "Keep a small context for quick edits and a larger one for reviewing a codebase. Each engine has its own collection.",
    steps: [
      ["Set the limits", "Context is shared by the input and generated reply in each session. Leave room for the response when choosing the maximum output."],
      ["Name the setup", "In Saved presets, enter a new name and select Save current. Include the task and context size so you can recognize it later."],
      ["Switch configurations", "Select a preset, check its details and load it. To apply new launch settings, stop the running server and start the selected configuration when your work is finished."],
    ],
    tip: "Inspect command shows which settings the engine receives. A saved generation option may still need to be set in your client.",
  },
  {
    title: "Read the monitor", icon: "track", target: "track",
    intro: "Check how quickly the server reads a prompt, begins a reply and generates the remaining tokens.",
    steps: [
      ["Prefill and first token", "Prefill measures how quickly the engine reads input. Time to first token measures the wait before the reply starts. Compare similar prompts when tuning a preset."],
      ["Decode and drafting", "Decode measures output tokens per second. On supporting engines, draft acceptance shows how many proposed tokens were kept. It cannot identify the drafter by itself."],
      ["GPU headroom", "VRAM used includes other applications. If memory is tight, try fewer slots or a shorter context. Monitor samples GPU 0 through NVIDIA’s driver while Monitor is visible."],
    ],
    tip: "An empty chart means there are no samples yet. A zero is a measured value. Available metrics vary by engine.",
  },
  {
    title: "Find missing files", icon: "models", target: "models",
    intro: "A file appears when its location and file type match an engine’s discovery rules.",
    steps: [
      ["Check the directory", "Compare the folder in Models with model_dir in settings.local.toml. Relative paths start beside that file. Most engines scan only the top level."],
      ["Check the file format", "Use GGUF for llama.cpp and a Basalt pack for Basalt. Keep all Infernix shards together. Strata reads prepared configurations in strata_dir."],
      ["Refresh the catalog", "Select Rescan files after adding a model. Restart the panel after changing paths. For NInfer, enable it in Manage engines first. Complete the Docker setup under NInfer, then choose Manage Docker storage to check for a matching filename."],
    ],
    tip: "NInfer runs from its Docker volume. Seeing a matching Windows file alone does not confirm that the volume contains the model.",
  },
  {
    title: "Fix a failed launch", icon: "refresh", target: "engines",
    intro: "Check the engine path, the local port and the resources required by the selected preset.",
    steps: [
      ["Verify the engine", "In Engines, expand Setup and launch options. Check the executable or Docker image and confirm that the model format matches this version of the engine."],
      ["Check port 8080", "Only one server can own the port. If another server is already responding, confirm which model it serves before starting a new one.", "(Invoke-RestMethod " + endpoint + "/models).data.id"],
      ["Reduce memory use", "If the engine reports an allocation failure, retry with one slot and a smaller context. Review the resolved command before trying different cache formats."],
    ],
    tip: "A successful model list request confirms discovery. A generated reply is the next check.",
  },
  {
    title: "Add an engine", icon: "engines", target: "engines",
    intro: "Register a trusted command-line server or Docker image using a local JSON definition.",
    steps: [
      ["Choose a template", "In a source checkout, copy the native or Docker example from examples/engines into engines.local. Assign a unique ID and check every argument."],
      ["Validate the definition", "In PowerShell at the project root, point the host at your folder and run the check. It builds a launch plan without starting a model.", '$env:LLM_ENGINE_DIR = (Resolve-Path .\\engines.local).Path\nnpm.cmd run check:engines -- $env:LLM_ENGINE_DIR'],
      ["Load the engine", "After validation succeeds, start run.bat from that shell. Check Engines, inspect the resolved command and test a response with a compatible model."],
    ],
    tip: "Treat definitions like executable scripts. Keep the ID stable so existing presets continue to work.",
  },
];

function CopyExample({ text }: { text: string }) {
  const [label, setLabel] = useState("Copy");
  return <div className="example">
    <pre>{text}</pre>
    <button type="button" className="guide-copy" onClick={async () => {
      try { await navigator.clipboard.writeText(text); setLabel("Copied"); }
      catch { setLabel("Copy manually"); }
    }}><Glyph name={label === "Copied" ? "check" : "copy"} size={14} />{label}</button>
  </div>;
}

export default function Help({ navigate }: { navigate: (tab: Tab) => void }) {
  const [query, setQuery] = useState("");
  const [selected, select] = useState(guides[0]);
  const term = query.trim().toLowerCase();
  const results = guides.filter(g => [g.title, g.intro, g.tip, ...g.steps.flat()].join(" ").toLowerCase().includes(term));
  const active = results.includes(selected) ? selected : results[0];
  return <div className="guide-layout">
    <nav className="panel guide-nav" aria-label="Help topics">
      <input type="search" aria-label="Search help" placeholder="Search help…" value={query} onChange={e => setQuery(e.target.value)} />
      <div className="guide-links">
        {results.map(g => <button key={g.title} type="button" aria-current={g === active ? "page" : undefined}
          onClick={() => select(g)}><Glyph name={g.icon} />{g.title}</button>)}
      </div>
    </nav>
    {active ? <article className="panel guide-article" key={active.title}>
      <span className="eyebrow">{tabs[active.target]} guide</span>
      <h2>{active.title}</h2>
      <p>{active.intro}</p>
      <ol>{active.steps.map(([title, body, example]) =>
        <li key={title}><h3>{title}</h3><p>{body}</p>{example && <CopyExample text={example} />}</li>
      )}</ol>
      <aside><Glyph name="help" />{active.tip}</aside>
      <button className="primary" type="button" onClick={() => navigate(active.target)}>
        Open {tabs[active.target]} <Glyph name="arrow" size={15} />
      </button>
    </article> : <div className="panel guide-article">
      <h2>No matching topics</h2><p>Try “model”, “engine” or “Docker”.</p>
      <button type="button" className="primary" onClick={() => setQuery("")}>Show all topics</button>
    </div>}
    <details className="licenses"><summary>Font licenses</summary><pre>{notices}</pre></details>
  </div>;
}
