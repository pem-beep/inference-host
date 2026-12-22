// Static contour artwork. Independent of diagnostics polling.
export const contours = (
  <svg className="contours" aria-hidden="true" viewBox="0 0 600 200" preserveAspectRatio="none" fill="none">
    {Array.from({ length: 39 }, (_, i) => {
      const t = i / 38;
      const a = 210 + 150 * t;
      const y = 26 + 142 * t;
      return <path key={y} stroke="currentColor" strokeWidth="1" opacity={0.24 + 0.54 * (1 - t)}
        d={`M-20 ${113 + t * 90} C110 ${127 + t * 105} ${a - 95} ${y} ${a} ${y} S${a + 98} ${180 - 148 * t} 620 ${66 + t * 49}`} />;
    })}
  </svg>
);

const paths = {
  control: "M4 4h16v6H4z M4 14h16v6H4z M7 7h1m-1 10h1",
  engines: "M5 5h14v14H5z M9 9h6v6H9z M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
  models: "M12 3 2 8l10 5 10-5z M2 12l10 5 10-5 M2 16l10 5 10-5",
  track: "M2 12h5l3-9 4 18 3-9h5",
  help: "M3 4q4-2 9 1 5-3 9-1v15q-4-2-9 1-5-3-9-1z M12 5v15",
  copy: "M9 9h11v12H9z M5 15H3V3h11v2",
  check: "m4 12 5 5L20 6",
  play: "M6 4l13 8-13 8z",
  stop: "M6 6h12v12H6z",
  refresh: "M20 10a8 8 0 1 0-1 7 M20 4v6h-6",
  presets: "M5 4q0-1 1-1h12q1 0 1 1v17l-7-5-7 5z",
  sliders: "M3 7h5m4 0h9M3 17h10m4 0h4 M8 4h4v6H8z M13 14h4v6h-4z",
  terminal: "m4 6 6 6-6 6m9 0h7",
  trash: "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
  arrow: "m9 6 6 6-6 6",
};

export function Glyph({ name, size = 17 }: { name: keyof typeof paths; size?: number }) {
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill={name === "play" || name === "stop" ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
      <path d={paths[name]} />
    </svg>
  );
}
