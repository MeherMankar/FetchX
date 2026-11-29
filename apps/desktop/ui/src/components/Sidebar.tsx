import type { NavSection } from "../App";
import type { QueueSnapshot } from "../api/types";
import type { StatusCounts } from "../lib/status";
import { SnapshotBar } from "./SnapshotBar";

interface SidebarProps {
  active: NavSection;
  counts: StatusCounts;
  snapshot: QueueSnapshot | null;
  onSelect: (section: NavSection) => void;
}

interface NavItem {
  section: NavSection;
  label: string;
  count?: number;
}

function NavIcon({ section }: { section: NavSection }) {
  return (
    <svg
      className="nav-icon"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {section === "all" && (
        <path d="M3 8.5v4h10v-4M5.25 6.25 8 9l2.75-2.75M8 8.5V2.75" />
      )}
      {section === "active" && (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <path d="M8 4.5v3.8l2.2 1.2" />
        </>
      )}
      {section === "paused" && <path d="M5.5 3.5v9M10.5 3.5v9" />}
      {section === "scheduled" && (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <path d="M8 4.5v3.8l2.2 1.2" />
        </>
      )}
      {section === "completed" && (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <path d="m5.5 8 1.7 1.7L10.75 6" />
        </>
      )}
      {section === "failed" && (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <path d="M8 4.75v3.5M8 10.75h.01" />
        </>
      )}
      {section === "cancelled" && (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <path d="m6 6 4 4m0-4-4 4" />
        </>
      )}
      {section === "history" && (
        <>
          <path d="M2.5 6a5.5 5.5 0 1 1 .7 4.4M2.5 2.8v3.5H6" />
          <path d="M8 4.5v3.8l2.2 1.2" />
        </>
      )}
    </svg>
  );
}

export function Sidebar({ active, counts, snapshot, onSelect }: SidebarProps) {
  const items: NavItem[] = [
    { section: "all", label: "All Downloads", count: counts.total },
    { section: "active", label: "Active", count: counts.active },
    { section: "paused", label: "Paused", count: counts.paused },
    { section: "scheduled", label: "Scheduled", count: counts.scheduled },
    { section: "completed", label: "Completed", count: counts.completed },
    { section: "failed", label: "Failed", count: counts.failed },
    { section: "cancelled", label: "Cancelled", count: counts.cancelled },
    { section: "history", label: "History" },
  ];

  return (
    <nav className="sidebar" aria-label="Download categories">
      <div className="sidebar-brand" aria-hidden="true">
        <img src="/fetchx-logo.png" className="brand-logo" alt="FetchX" width={36} height={36} />
        <span className="brand-name">FetchX</span>
      </div>

      <ul className="nav-list" role="list">
        {items.map((item) => (
          <li key={item.section}>
            <button
              className={`nav-item${active === item.section ? " nav-item--active" : ""}`}
              onClick={() => onSelect(item.section)}
              aria-current={active === item.section ? "page" : undefined}
            >
              <NavIcon section={item.section} />
              <span className="nav-label">{item.label}</span>
              {item.count !== undefined && item.count > 0 && (
                <span className="nav-count" aria-label={`${item.count} items`}>
                  {item.count}
                </span>
              )}
            </button>
          </li>
        ))}
      </ul>

      <div className="sidebar-mobile-nav">
        <select
          className="nav-select"
          value={active}
          aria-label="Download category"
          onChange={(event) => {
            const selected = items.find((item) => item.section === event.currentTarget.value);
            if (selected) onSelect(selected.section);
          }}
        >
          {items.map((item) => (
            <option key={item.section} value={item.section}>
              {item.label}
              {item.count !== undefined ? ` (${item.count})` : ""}
            </option>
          ))}
        </select>
      </div>

      <SnapshotBar snapshot={snapshot} />
    </nav>
  );
}
