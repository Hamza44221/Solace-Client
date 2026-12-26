import { relaunch } from '@tauri-apps/plugin-process';
import type { Update } from '@tauri-apps/plugin-updater';
import { useEffect, useState } from 'react';
import { formatReleaseVersion } from '../data/release';

const simulation = import.meta.env.DEV && import.meta.env.MODE === 'updater-demo';

type Progress =
  | { phase: 'download'; percent?: number; bytes: number }
  | { phase: 'install' | 'restart' }
  | { phase: 'error'; message: string };

export function UpdateScreen({ update, onBack }: { update: Update; onBack: () => void }) {
  const [progress, setProgress] = useState<Progress>({ phase: 'download', percent: simulation ? 0 : undefined, bytes: 0 });

  useEffect(() => {
    let active = true;
    let interval: number | undefined;
    let restart: number | undefined;

    function failed(error: unknown) {
      if (!active) return;
      const detail = error instanceof Error ? error.message : String(error);
      setProgress({ phase: 'error', message: detail });
    }

    // Defer the side effect so React's development Strict Mode can discard its first setup.
    const start = window.setTimeout(() => {
      if (simulation) {
        const startedAt = performance.now();
        interval = window.setInterval(() => {
          const percent = Math.min(100, Math.floor((performance.now() - startedAt) / 50));
          if (percent < 100) {
            setProgress({ phase: 'download', percent, bytes: 0 });
            return;
          }
          window.clearInterval(interval);
          setProgress({ phase: 'restart' });
          restart = window.setTimeout(() => void relaunch().catch(failed), 1_000);
        }, 50);
        return;
      }

      let total: number | undefined;
      let bytes = 0;
      void update.downloadAndInstall((event) => {
        if (!active) return;
        switch (event.event) {
          case 'Started':
            total = event.data.contentLength;
            setProgress({ phase: 'download', percent: total ? 0 : undefined, bytes });
            break;
          case 'Progress':
            bytes += event.data.chunkLength;
            setProgress({ phase: 'download', percent: total ? Math.min(100, Math.floor(bytes / total * 100)) : undefined, bytes });
            break;
          case 'Finished':
            setProgress({ phase: 'install' });
            break;
        }
      }).then(async () => {
        // On Windows the plugin exits after starting the installer, which restarts Solace.
        if (!active) return;
        setProgress({ phase: 'restart' });
        await relaunch();
      }).catch(failed);
    }, 0);

    return () => {
      active = false;
      window.clearTimeout(start);
      window.clearInterval(interval);
      window.clearTimeout(restart);
    };
  }, [update]);

  const percent = progress.phase === 'download' ? progress.percent : 100;
  const message = progress.phase === 'download' ? 'Downloading update… Do not close this window.'
    : progress.phase === 'install' ? 'Verifying and installing the update…'
      : progress.phase === 'restart' ? 'Restarting Solace…' : 'The update could not finish.';

  return (
    <main className="relative isolate grid h-screen place-items-center overflow-hidden bg-window p-8 text-center">
      <div className="bg-atmosphere -z-10 !top-0" aria-hidden="true" />
      <section aria-labelledby="update-screen-title" className="w-full max-w-md">
        <img src="/solace-logo.png" alt="" width={72} height={72} className="mx-auto mb-5 block size-[72px]" />
        <h1 id="update-screen-title" className="text-2xl">Updating Solace to {formatReleaseVersion(update.version)}</h1>
        {simulation && <p className="mt-2 text-sm font-semibold text-accent-emerald">Demo update · installed version stays the same</p>}
        {progress.phase !== 'error' && (
          <>
            <p className="my-5 font-heading text-5xl tabular-nums">{percent === undefined ? '…' : `${percent}%`}</p>
            <progress aria-label="Update progress" value={percent} max={100} className="update-progress h-2 w-full overflow-hidden rounded-pill" />
            {progress.phase === 'download' && percent === undefined && progress.bytes > 0 && (
              <p className="mt-2 text-xs text-secondary">{(progress.bytes / 1_048_576).toFixed(1)} MiB downloaded</p>
            )}
          </>
        )}
        <p role="status" className="mt-4 text-sm text-secondary">{message}</p>
        {progress.phase === 'error' && (
          <>
            <p role="alert" className="mt-2 break-words text-sm text-danger">{progress.message}</p>
            <button type="button" onClick={onBack} className="interactive-transition mt-6 rounded-md bg-accent-emerald px-4 py-2 text-sm font-bold text-action hover:bg-accent-emerald-hover">Back to Solace</button>
          </>
        )}
      </section>
    </main>
  );
}
