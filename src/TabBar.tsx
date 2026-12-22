import { Glyph } from "./Glyph";
import { type Tab, tabs } from "./tabs";

export function TabBar({ tab, onTabChange, disabled }: {
  tab: Tab;
  onTabChange: (tab: Tab) => void;
  disabled: boolean;
}) {
  return (
    <nav className="tabbar" aria-label="Workspace">
      {(Object.keys(tabs) as Tab[]).map((id) => (
        <button
          key={id}
          type="button"
          className={tab === id ? "tab active" : "tab"}
          aria-current={tab === id ? "page" : undefined}
          disabled={disabled}
          onClick={() => onTabChange(id)}
        >
          <Glyph name={id} /> {tabs[id]}
        </button>
      ))}
      {disabled && <span role="status">Waiting for model storage…</span>}
    </nav>
  );
}