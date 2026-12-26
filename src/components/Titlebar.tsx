import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useState } from 'react';
import type { MouseEvent } from 'react';
import { SolaceLockup } from './SolaceLockup';

const appWindow = isTauri() ? getCurrentWindow() : null;
const controlStyle = 'interactive-transition grid h-full w-[46px] shrink-0 place-items-center bg-transparent text-primary active:brightness-[.8] focus-visible:-outline-offset-2';

function reportWindowError(error: unknown) {
  console.error('Solace window control failed', error);
}

function toggleMaximize() {
  void appWindow?.toggleMaximize().catch(reportWindowError);
}

function handleDragMouseDown(event: MouseEvent<HTMLDivElement>) {
  if (!appWindow || event.button !== 0 || event.detail !== 2) return;

  // Tauri handles the first press for dragging. Consume the second before its
  // document listener so only this handler toggles the window.
  event.preventDefault();
  event.stopPropagation();
  toggleMaximize();
}

export function Titlebar({ title, showSolaceLogo }: { title: string; showSolaceLogo: boolean }) {
  const [maximized, setMaximized] = useState(false);
  const [snapHovered, setSnapHovered] = useState(false);
  const [snapPressed, setSnapPressed] = useState(false);

  useEffect(() => {
    if (!appWindow) return;

    const window = appWindow;
    let mounted = true;
    let resizeRevision = 0;

    function updateMaximized() {
      const revision = ++resizeRevision;
      void window.isMaximized().then((value) => {
        if (mounted && revision === resizeRevision) setMaximized(value);
      }).catch(reportWindowError);
    }

    const subscriptions = Promise.allSettled([
      window.onResized(updateMaximized),
      window.listen('tauri-frame://snap/mouseenter', () => setSnapHovered(true)),
      window.listen('tauri-frame://snap/mouseleave', () => {
        setSnapHovered(false);
        setSnapPressed(false);
      }),
      window.listen('tauri-frame://snap/mousedown', () => setSnapPressed(true)),
      window.listen('tauri-frame://snap/mouseup', () => setSnapPressed(false)),
      window.listen('tauri-frame://snap/click', toggleMaximize),
    ]);

    void subscriptions.then((results) => {
      if (!mounted) return;
      for (const result of results) {
        if (result.status === 'rejected') reportWindowError(result.reason);
      }
      updateMaximized();
    });

    return () => {
      mounted = false;
      void subscriptions.then((results) => {
        for (const result of results) {
          if (result.status === 'fulfilled') result.value();
        }
      });
    };
  }, []);

  const maximizeLabel = maximized ? 'Restore' : 'Maximize';

  return (
    <header className="relative z-10 flex h-[var(--titlebar-height)] w-full shrink-0 select-none items-center bg-window">
      {showSolaceLogo && (
        <div className="px-4">
          <SolaceLockup />
        </div>
      )}
      <div className="h-full min-w-0 flex-1" data-tauri-drag-region onMouseDown={handleDragMouseDown} />
      <span className="pointer-events-none absolute left-1/2 max-w-[45%] -translate-x-1/2 truncate font-sans text-[13px] font-semibold text-secondary">
        {title}
      </span>
      <div className="flex h-full" role="group" aria-label="Window controls">
        <button type="button" className={`${controlStyle} hover:bg-ink/10`} aria-label="Minimize" disabled={!appWindow} onClick={() => void appWindow?.minimize().catch(reportWindowError)}>
          <ControlIcon path="M3 8h10" />
        </button>
        <button
          type="button"
          className={`${controlStyle} hover:bg-ink/10 data-[snap-hovered=true]:bg-ink/10 data-[snap-pressed=true]:brightness-[.8]`}
          aria-label={maximizeLabel}
          data-snap-hovered={snapHovered}
          data-snap-pressed={snapPressed}
          disabled={!appWindow}
          onClick={toggleMaximize}
        >
          <ControlIcon path={maximized ? 'M6 5V3h7v7h-2M3 6h7v7H3z' : 'M3 3h10v10H3z'} />
        </button>
        <button type="button" className={`${controlStyle} hover:bg-danger hover:text-white`} aria-label="Close" disabled={!appWindow} onClick={() => void appWindow?.close().catch(reportWindowError)}>
          <ControlIcon path="m3.5 3.5 9 9m0-9-9 9" />
        </button>
      </div>
    </header>
  );
}

function ControlIcon({ path }: { path: string }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.25" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}
