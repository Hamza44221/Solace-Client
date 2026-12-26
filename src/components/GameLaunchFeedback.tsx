import { invoke } from '@tauri-apps/api/core';
import { FileText, FolderOpen, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { GameLaunch } from '../hooks/useGameLaunch';

export function GameLaunchFeedback({ game }: { game: GameLaunch }) {
  const { logText, logsOpen, dismissLogs, progress, launchWarning, dismissLaunchWarning } = game;
  const { instanceId, crashStartedAt } = progress;
  const [dismissedCrash, setDismissedCrash] = useState<number>();
  const showCrash = Boolean(instanceId) && typeof crashStartedAt === 'number' && crashStartedAt !== dismissedCrash;
  const output = useRef<HTMLPreElement>(null);
  const follow = useRef(true);
  const [openError, setOpenError] = useState('');

  useEffect(() => setOpenError(''), [instanceId, crashStartedAt]);

  useEffect(() => {
    const element = output.current;
    if (logsOpen && element && follow.current) element.scrollTop = element.scrollHeight;
  }, [logsOpen, logText]);

  async function openCrash(reveal: boolean) {
    if (!instanceId || typeof crashStartedAt !== 'number') return;
    setOpenError('');
    try {
      await invoke(reveal ? 'reveal_crash_log' : 'open_crash_log', { instanceId, startedAt: crashStartedAt });
    } catch (failure) {
      setOpenError(typeof failure === 'string' ? failure : reveal ? 'Could not reveal the Minecraft log.' : 'Could not open the Minecraft log.');
    }
  }

  if (!logsOpen && !showCrash && !launchWarning) return null;
  const heading = logsOpen ? 'Game Logs' : showCrash ? 'Minecraft closed unexpectedly' : 'Launch notice';

  return createPortal(
    <section aria-label={heading} className="bg-glass fixed bottom-20 right-5 z-30 w-[min(34rem,calc(100vw-2.5rem))] space-y-3 rounded-panel p-4 shadow-overlay">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-base">{heading}</h2>
          {(logsOpen || showCrash) && progress.message && <p role="status" className="break-words text-xs text-secondary">{progress.message}</p>}
        </div>
        <button type="button" aria-label={`Dismiss ${heading.toLowerCase()}`}
          onClick={() => {
            if (logsOpen) {
              follow.current = true;
              dismissLogs();
            } else if (showCrash && typeof crashStartedAt === 'number') {
              setDismissedCrash(crashStartedAt);
            } else {
              dismissLaunchWarning();
            }
          }}
          className="interactive-transition grid size-8 shrink-0 place-items-center rounded-md text-secondary hover:bg-ink/10 hover:text-primary">
          <X size={16} aria-hidden="true" />
        </button>
      </div>
      {launchWarning && <p role="status" className="text-sm text-accent-brass">{launchWarning}</p>}
      {logsOpen && (
        <pre ref={output} tabIndex={0} aria-label="Live launch output"
          onScroll={(event) => {
            const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
            follow.current = scrollHeight - scrollTop - clientHeight < 24;
          }}
          className="content-scroll max-h-[min(38vh,18rem)] min-h-24 overflow-auto whitespace-pre-wrap break-words rounded-md border border-ink/10 bg-window/80 p-3 text-xs text-secondary">
          {logText || 'Waiting for Minecraft output…'}
        </pre>
      )}
      {showCrash && (
        <div className="flex flex-wrap gap-2">
          <button type="button" onClick={() => void openCrash(false)}
            className="interactive-transition inline-flex items-center gap-2 rounded-md border border-accent-emerald/30 bg-accent-emerald/10 px-3 py-2 text-sm font-semibold text-accent-emerald hover:bg-accent-emerald/20">
            <FileText size={15} aria-hidden="true" /> View Crash Log
          </button>
          <button type="button" onClick={() => void openCrash(true)}
            className="interactive-transition inline-flex items-center gap-2 rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold text-primary hover:bg-ink/10">
            <FolderOpen size={15} aria-hidden="true" /> Reveal in Explorer
          </button>
        </div>
      )}
      {openError && <p role="alert" className="text-sm text-danger">{openError}</p>}
    </section>,
    document.body,
  );
}
