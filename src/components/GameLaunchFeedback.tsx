import { invoke } from '@tauri-apps/api/core';
import { FileText, FolderOpen, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { chooseJavaExecutable } from '../data/java';
import type { GameLaunch } from '../hooks/useGameLaunch';

export function GameLaunchFeedback({ game }: { game: GameLaunch }) {
  return (
    <>
      <LaunchOutput game={game} />
      {game.launchError && createPortal(<LaunchErrorDialog game={game} />, document.body)}
    </>
  );
}

function LaunchOutput({ game }: { game: GameLaunch }) {
  const { logText, logInstanceId, dismissLogs, feedbackProgress: progress, launchWarning, dismissLaunchWarning } = game;
  const logsOpen = Boolean(logInstanceId);
  const { instanceId, crashStartedAt } = progress;
  const crashId = instanceId && typeof crashStartedAt === 'number' ? `${instanceId}:${crashStartedAt}` : undefined;
  const [dismissedCrash, setDismissedCrash] = useState<string>();
  const showCrash = Boolean(crashId && crashId !== dismissedCrash);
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
            } else if (showCrash) {
              setDismissedCrash(crashId);
            } else {
              dismissLaunchWarning();
            }
          }}
          className="interactive-transition grid size-8 shrink-0 place-items-center rounded-md text-secondary hover:bg-ink/10 hover:text-primary">
          <X size={16} aria-hidden="true" />
        </button>
      </div>
      {launchWarning && <p role="status" className="text-sm text-accent-brass">{launchWarning}</p>}
      {logsOpen && game.logInstances.length > 0 && (
        <select aria-label="Game log instance" value={logInstanceId}
          onChange={event => { follow.current = true; game.openLogs(event.target.value); }}
          className="w-full rounded-md border border-ink/10 bg-window px-2 py-1 text-sm text-primary">
          {game.logInstances.map(instance => <option key={instance.id} value={instance.id}>{instance.name}</option>)}
        </select>
      )}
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

const failureButton = 'interactive-transition rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold enabled:hover:bg-ink/10 disabled:opacity-50';

function LaunchErrorDialog({ game }: { game: GameLaunch }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const failure = game.launchError;

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  if (!failure) return null;
  const { message, code } = failure;
  const details = failure.log?.trim() || game.launchErrorLog?.trim();
  const javaFailure = code === 'AUTO_JAVA_FAILED' || code === 'JAVA_PATH_FAILED';

  async function browseJava(directory = false) {
    setBusy(true);
    setNotice('');
    try {
      const path = await chooseJavaExecutable(directory);
      if (path) await game.launchWithJava(path);
    } catch (error) {
      setNotice(typeof error === 'string' ? error : error instanceof Error ? error.message : 'Could not save the selected Java installation.');
    } finally {
      setBusy(false);
    }
  }

  async function copyLog() {
    try {
      await navigator.clipboard.writeText(details && details !== message ? message + '\n\n' + details : message);
      setNotice('Launch log copied.');
    } catch {
      setNotice('Could not copy the launch log.');
    }
  }

  return (
    <dialog
      ref={dialog}
      aria-labelledby="launch-error-heading"
      aria-describedby="launch-error-message"
      onCancel={(event) => { event.preventDefault(); if (!busy) game.dismissLaunchError(); }}
      className="bg-glass m-auto max-h-[calc(100vh-2rem)] w-[min(92vw,580px)] overflow-y-auto rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75"
    >
      <h2 id="launch-error-heading" className="text-2xl">Minecraft could not launch</h2>
      <p id="launch-error-message" className="mt-3 break-words text-sm text-primary">{message}</p>
      {code === 'AUTO_JAVA_FAILED' && (
        <p className="mt-2 text-sm text-secondary">Retry Auto Java or select an installed Java runtime to save and use for this launch.</p>
      )}
      {details && details !== message && (
        <pre tabIndex={0} aria-label="Launch log" className="content-scroll mt-4 max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-md border border-ink/10 bg-window/80 p-3 text-xs text-secondary">
          {details}
        </pre>
      )}
      <div className="mt-5 flex flex-wrap gap-2">
        {code === 'AUTO_JAVA_FAILED' && (
          <button type="button" className={failureButton} disabled={busy} onClick={() => void game.retryLaunch()}>Retry Auto Java download</button>
        )}
        {javaFailure && (
          <>
            <button type="button" className={failureButton} disabled={busy} onClick={() => void browseJava()}>Browse Java</button>
            <button type="button" className={failureButton} disabled={busy} onClick={() => void browseJava(true)}>Choose Java folder</button>
          </>
        )}
        <button type="button" className={failureButton} onClick={() => void copyLog()}>Copy log</button>
        <button type="button" className={failureButton} disabled={busy} onClick={game.dismissLaunchError}>Close</button>
      </div>
      {notice && <p role="status" className="mt-3 text-sm text-secondary">{notice}</p>}
    </dialog>
  );
}
