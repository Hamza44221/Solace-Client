import { isTauri } from '@tauri-apps/api/core';
import { check } from '@tauri-apps/plugin-updater';
import type { Update } from '@tauri-apps/plugin-updater';
import { useCallback, useRef, useState } from 'react';

export type UpdateStatus =
  | { phase: 'idle' | 'checking' }
  | { phase: 'current'; missingEndpoint?: boolean }
  | { phase: 'available'; update: Update }
  | { phase: 'error'; message: string };

export function useUpdater() {
  const [status, setStatus] = useState<UpdateStatus>({ phase: 'idle' });
  const checking = useRef(false);
  const previous = useRef<Update | null>(null);

  const checkForUpdates = useCallback(async () => {
    if (checking.current) return;
    if (!isTauri()) {
      setStatus({ phase: 'error', message: 'Open the Solace desktop app to check for updates.' });
      return;
    }

    checking.current = true;
    setStatus({ phase: 'checking' });
    try {
      await previous.current?.close().catch(() => {});
      previous.current = null;
      const update = await check({ timeout: 15_000 });
      previous.current = update;
      setStatus(update ? { phase: 'available', update } : { phase: 'current' });
    } catch (failure) {
      const detail = failure instanceof Error ? failure.message : String(failure);
      if (/\b(?:does not have any|no) endpoints (?:are )?(?:set|configured)\b/i.test(detail)) {
        setStatus({ phase: 'current', missingEndpoint: true });
      } else {
        setStatus({ phase: 'error', message: `Could not check for updates. ${detail}` });
      }
    } finally {
      checking.current = false;
    }
  }, []);

  return { status, checkForUpdates };
}
