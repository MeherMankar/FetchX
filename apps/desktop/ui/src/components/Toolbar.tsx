import { useEffect, useRef, useState, type RefObject } from "react";

import type { SortKey } from "../App";

type AccentKey = "sky" | "blue" | "purple" | "green" | "amber" | "red" | "pink" | "teal";

const ACCENT_SWATCHES: { key: AccentKey; color: string; label: string }[] = [
  { key: "sky",    color: "#7ec8e3", label: "Sky" },
  { key: "blue",   color: "#5b9bd5", label: "Blue" },
  { key: "purple", color: "#9b87e0", label: "Purple" },
  { key: "green",  color: "#4cc38a", label: "Green" },
  { key: "amber",  color: "#e2a336", label: "Amber" },
  { key: "red",    color: "#c98989", label: "Red" },
  { key: "pink",   color: "#e878a2", label: "Pink" },
  { key: "teal",   color: "#38c5b2", label: "Teal" },
];

interface ToolbarProps {
  title: string;
  count: number;
  search: string;
  sort: SortKey;
  searchRef: RefObject<HTMLInputElement | null>;
  onSearchChange: (value: string) => void;
  onSortChange: (sort: SortKey) => void;
  onRefresh: () => void;
  dispatchManuallyPaused: boolean;
  dispatchSchedulePaused: boolean;
  onToggleQueueDispatch: () => void;
  onAddClick: () => void;
  onBatchClick: () => void;
  onDeleteSelected: () => void;
  onOpenQueues: () => void;
  onOpenSettings: () => void;
  activeCount: number;
  pausedCount: number;
  queuedCount: number;
  checkedCount: number;
  onPauseAll: () => void;
  onResumeAll: () => void;
  appVersion: string | undefined;
  theme: string;
  onToggleTheme: () => void;
  accent: string;
  onAccentChange: (accent: string) => void;
}

export function Toolbar({
  title,
  count,
  search,
  sort,
  searchRef,
  onSearchChange,
  onSortChange,
  onRefresh,
  dispatchManuallyPaused,
  dispatchSchedulePaused,
  onToggleQueueDispatch,
  onAddClick,
  onBatchClick,
  onDeleteSelected,
  onOpenQueues,
  onOpenSettings,
  activeCount,
  pausedCount,
  queuedCount,
  checkedCount,
  onPauseAll,
  onResumeAll,
  appVersion,
  theme,
  onToggleTheme,
  accent,
  onAccentChange,
}: ToolbarProps) {
  const [actionsOpen, setActionsOpen] = useState(false);
  const actionsRef = useRef<HTMLDivElement>(null);
  const actionsButtonRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!actionsOpen) return;

    const handlePointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && !actionsRef.current?.contains(event.target)) {
        setActionsOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setActionsOpen(false);
        actionsButtonRef.current?.focus();
      }
    };

    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [actionsOpen]);

  const runAction = (action: () => void) => {
    setActionsOpen(false);
    actionsButtonRef.current?.focus();
    action();
  };

  return (
    <header className="toolbar">
      <div className="toolbar-heading-row">
        <div className="toolbar-left">
          <h1 className="toolbar-title">{title}</h1>
          <span className="toolbar-count" aria-label={`${count} items`}>
            {count} {count === 1 ? "item" : "items"}
          </span>
        </div>

        <div className="toolbar-controls">
          {dispatchSchedulePaused && (
            <span className="queue-schedule-status" role="status">
              Outside schedule
            </span>
          )}
          <label className="visually-hidden" htmlFor="search-input">Search downloads</label>
          <input
            id="search-input"
            ref={searchRef}
            className="search-input"
            type="search"
            placeholder="Search"
            value={search}
            onChange={(event) => onSearchChange(event.target.value)}
            aria-label="Search downloads"
          />

          <div className="toolbar-menu" ref={actionsRef}>
            <button
              ref={actionsButtonRef}
              className="button button-secondary toolbar-menu-trigger"
              type="button"
              aria-label="More actions"
              aria-expanded={actionsOpen}
              aria-controls="toolbar-actions-menu"
              title="More actions"
              onClick={() => setActionsOpen((open) => !open)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <circle cx="3" cy="8" r="1" />
                <circle cx="8" cy="8" r="1" />
                <circle cx="13" cy="8" r="1" />
              </svg>
            </button>

            <div
              className="toolbar-menu-popover"
              id="toolbar-actions-menu"
              role="group"
              aria-label="More download actions"
              hidden={!actionsOpen}
            >
              <label className="toolbar-menu-label" htmlFor="sort-select">Sort by</label>
              <select
                id="sort-select"
                className="sort-select toolbar-menu-sort"
                value={sort}
                onChange={(event) => {
                  onSortChange(event.target.value as SortKey);
                  setActionsOpen(false);
                  actionsButtonRef.current?.focus();
                }}
                aria-label="Sort downloads"
              >
                <option value="newest">Newest first</option>
                <option value="oldest">Oldest first</option>
                <option value="filename">Filename A–Z</option>
                <option value="progress">Progress</option>
                <option value="size">Size</option>
                <option value="speed">Speed</option>
                <option value="priority">Priority</option>
                <option value="queue">Queue position</option>
              </select>

              <div className="toolbar-menu-divider" />
              <button className="toolbar-menu-item" type="button" onClick={() => runAction(onBatchClick)}>
                Batch add downloads
              </button>
              {activeCount > 0 && (
                <button className="toolbar-menu-item" type="button" onClick={() => runAction(onPauseAll)}>
                  Pause all active downloads
                </button>
              )}
              {pausedCount > 0 && (
                <button className="toolbar-menu-item" type="button" onClick={() => runAction(onResumeAll)}>
                  Resume all paused downloads
                </button>
              )}
              <button
                className="toolbar-menu-item"
                type="button"
                onClick={() => runAction(onToggleQueueDispatch)}
              >
                {dispatchManuallyPaused ? "Resume queued downloads" : "Hold queued downloads"}
              </button>
              <button className="toolbar-menu-item" type="button" onClick={() => runAction(onRefresh)}>
                Refresh downloads list
              </button>
              <button className="toolbar-menu-item" type="button" onClick={() => runAction(onToggleTheme)}>
                {theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
              </button>
              <div className="toolbar-menu-divider" />
              <span className="toolbar-menu-label">Accent color</span>
              <div className="accent-picker" role="group" aria-label="Accent color">
                {ACCENT_SWATCHES.map((swatch) => (
                  <button
                    key={swatch.key}
                    type="button"
                    className={`accent-swatch${accent === swatch.key ? " accent-swatch--active" : ""}`}
                    style={{ background: swatch.color }}
                    aria-label={swatch.label}
                    aria-pressed={accent === swatch.key}
                    title={swatch.label}
                    onClick={() => {
                      onAccentChange(swatch.key);
                      localStorage.setItem("fetchx_accent", swatch.key);
                    }}
                  />
                ))}
              </div>
              {appVersion && (
                <span className="toolbar-version" aria-label={`App version ${appVersion}`}>
                  {appVersion.startsWith("v") || appVersion.startsWith("alpha") || appVersion.startsWith("beta")
                    ? appVersion
                    : `v${appVersion}`}
                </span>
              )}
            </div>
          </div>
        </div>
      </div>

      <div className="toolbar-action-row" role="group" aria-label="Download actions">
        <button
          className="toolbar-command toolbar-command--primary"
          type="button"
          title="New download (A); Ctrl+V to paste from the clipboard"
          onClick={onAddClick}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 2.5v7m-2.5-2.5L8 9.5l2.5-2.5M3 9.5v3h10v-3" />
          </svg>
          <span>New Download</span>
        </button>

        <span className="toolbar-command-separator" aria-hidden="true" />

        <button
          className="toolbar-command"
          type="button"
          disabled={pausedCount === 0}
          title="Resume paused downloads"
          onClick={onResumeAll}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M5.5 3.5v9L12 8l-6.5-4.5Z" />
          </svg>
          <span>Resume</span>
        </button>
        <button
          className="toolbar-command"
          type="button"
          disabled={activeCount === 0}
          title="Pause active downloads"
          onClick={onPauseAll}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M5.5 3.5v9m5-9v9" />
          </svg>
          <span>Pause</span>
        </button>

        <span className="toolbar-command-separator" aria-hidden="true" />

        <button
          className="toolbar-command"
          type="button"
          disabled={queuedCount === 0 || !dispatchManuallyPaused || dispatchSchedulePaused}
          title="Start queued downloads"
          onClick={onToggleQueueDispatch}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M5.5 3.5v9L12 8l-6.5-4.5Z" />
          </svg>
          <span>Start Queue</span>
        </button>
        <button
          className="toolbar-command"
          type="button"
          disabled={queuedCount === 0 || dispatchManuallyPaused}
          title="Stop queued downloads"
          onClick={onToggleQueueDispatch}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <rect x="4" y="4" width="8" height="8" rx="1" />
          </svg>
          <span>Stop Queue</span>
        </button>
        <button
          className="toolbar-command toolbar-command--mobile-visible"
          type="button"
          title="Show queued downloads"
          onClick={onOpenQueues}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M3 3.5h10M3 6.5h10M3 9.5h10M3 12.5h10" />
          </svg>
          <span>Queues</span>
        </button>

        <span className="toolbar-command-separator" aria-hidden="true" />

        <button
          className={`toolbar-command toolbar-command--delete${checkedCount > 0 ? " toolbar-command--delete-selected" : ""}`}
          type="button"
          disabled={checkedCount === 0}
          title={checkedCount > 0 ? `Delete ${checkedCount} selected downloads` : "Select downloads to delete"}
          onClick={onDeleteSelected}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M3.5 4.5h9m-7.5 0 .5 8h5l.5-8M6.5 4.5v-2h3v2m-2.5 2v4m2-4v4" />
          </svg>
          <span>Delete</span>
        </button>

        <span className="toolbar-command-separator" aria-hidden="true" />

        <button
          className="toolbar-command toolbar-command--mobile-visible"
          type="button"
          title="Open settings"
          onClick={onOpenSettings}
        >
          <svg className="toolbar-command-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M6.7 2.5h2.6l.3 1.4c.4.1.7.3 1 .6l1.4-.4 1.3 2.2-1.1 1c.1.4.1.8 0 1.2l1.1 1-1.3 2.2-1.4-.4c-.3.3-.6.5-1 .6l-.3 1.4H6.7l-.3-1.4c-.4-.1-.7-.3-1-.6l-1.4.4-1.3-2.2 1.1-1c-.1-.4-.1-.8 0-1.2l-1.1-1L4 4.1l1.4.4c.3-.3.6-.5 1-.6l.3-1.4Z" />
            <circle cx="8" cy="8" r="2" />
          </svg>
          <span>Settings</span>
        </button>
      </div>
    </header>
  );
}
