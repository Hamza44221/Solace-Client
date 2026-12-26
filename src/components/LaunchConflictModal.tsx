import { invoke } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { AlertTriangle, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { discordUrl } from '../data/links';

export function LaunchConflictModal({ open, onDismiss }: { open: boolean; onDismiss: () => void }) {
  return createPortal(
    <AnimatePresence>{open && <LaunchConflictDialog onDismiss={onDismiss} />}</AnimatePresence>,
    document.body,
  );
}

function LaunchConflictDialog({ onDismiss }: { onDismiss: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const reduceMotion = useReducedMotion();
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  useEffect(() => {
    if (!saved) return;
    const timer = window.setTimeout(() => setSaved(false), 3000);
    return () => window.clearTimeout(timer);
  }, [saved]);

  async function saveLog() {
    setSaving(true);
    setSaved(false);
    setError('');
    try {
      await invoke('write_crash_log', {
        errorMessage: 'Solace detected a running Java process. Launching another Minecraft instance is blocked while Java is running.',
      });
      setSaved(true);
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : 'Could not save the log to Desktop.');
    } finally {
      setSaving(false);
    }
  }

  async function contactSupport() {
    setError('');
    try {
      await openUrl(discordUrl);
    } catch {
      setError('Could not open Discord in your browser.');
    }
  }

  return (
    <motion.dialog
      ref={dialog}
      aria-labelledby="launch-conflict-title"
      aria-describedby="launch-conflict-message"
      onCancel={(event) => { event.preventDefault(); onDismiss(); }}
      initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      transition={{ duration: reduceMotion ? 0 : 0.2, ease: 'easeOut' }}
      className="bg-glass m-auto max-h-[calc(100vh-2rem)] w-[min(92vw,460px)] overflow-y-auto rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75"
    >
      <div className="flex items-start justify-between gap-3">
        <AlertTriangle size={23} aria-hidden="true" className="mt-1 shrink-0 text-amber-700 dark:text-amber-300" />
        <h2 id="launch-conflict-title" className="mr-auto text-2xl">Cannot Run Multiple Instances</h2>
        <button autoFocus type="button" aria-label="Close" onClick={onDismiss} className="interactive-transition rounded-md p-1 text-secondary hover:bg-ink/10 hover:text-primary">
          <X size={18} aria-hidden="true" />
        </button>
      </div>
      <p id="launch-conflict-message" className="mt-3 text-sm text-secondary">Solace detected another Minecraft instance currently running.</p>
      <div className="mt-6 flex flex-wrap justify-end gap-2">
        <button type="button" onClick={() => void contactSupport()} className="interactive-transition rounded-md border border-ink/10 bg-ink/5 px-3.5 py-2 text-sm font-semibold hover:bg-ink/10">
          Contact Support
        </button>
        <button type="button" disabled={saving} onClick={() => void saveLog()} className="interactive-transition rounded-md bg-accent-emerald px-3.5 py-2 text-sm font-semibold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50">
          {saving ? 'Saving…' : 'More Info'}
        </button>
      </div>
      {error && <p role="alert" className="mt-3 text-sm text-danger">{error}</p>}
      <AnimatePresence initial={false}>
        {saved && (
          <motion.p role="status" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}
            transition={{ duration: reduceMotion ? 0 : 0.16 }}
            className="mt-3 rounded-md border border-ink/10 bg-window/80 px-3 py-2 text-sm font-semibold text-success">
            Log saved to Desktop
          </motion.p>
        )}
      </AnimatePresence>
    </motion.dialog>
  );
}
