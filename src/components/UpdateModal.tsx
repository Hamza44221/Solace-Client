import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { AlertCircle, Check, Download, RefreshCw } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { formatReleaseVersion } from '../data/release';
import type { UpdateStatus } from '../hooks/useUpdater';

type UpdateModalProps = {
  open: boolean;
  currentVersion: string;
  status: UpdateStatus;
  onLater: () => void;
  onUpdate: () => void;
  onRetry: () => void;
};

export function UpdateModal({ open, ...props }: UpdateModalProps) {
  return createPortal(
    <AnimatePresence>
      {open && <UpdateDialog {...props} />}
    </AnimatePresence>,
    document.body,
  );
}

function UpdateDialog({ currentVersion, status, onLater, onUpdate, onRetry }: Omit<UpdateModalProps, 'open'>) {
  const dialog = useRef<HTMLDialogElement>(null);
  const reduceMotion = useReducedMotion();
  const checking = status.phase === 'checking' || status.phase === 'idle';
  const update = status.phase === 'available' ? status.update : null;
  const title = update ? 'Solace Update Available' : 'Solace Updates';

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  return (
    <motion.dialog
      ref={dialog}
      aria-labelledby="update-title"
      aria-describedby="update-description"
      onCancel={(event) => { event.preventDefault(); onLater(); }}
      initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      transition={{ duration: reduceMotion ? 0 : 0.2, ease: 'easeOut' }}
      className="bg-glass m-auto w-11/12 max-w-[440px] rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75"
    >
      <div className="mb-4 flex items-center gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-md border border-accent-emerald/20 bg-accent-emerald/10 text-accent-emerald">
          {update ? <Download size={20} aria-hidden="true" /> : checking ? (
            <RefreshCw size={20} aria-hidden="true" className="motion-safe:animate-spin" />
          ) : status.phase === 'error' ? <AlertCircle size={20} aria-hidden="true" className="text-danger" />
            : <Check size={20} aria-hidden="true" className="text-success" />}
        </span>
        <div>
          <h2 id="update-title" className="text-2xl">{title}</h2>
          {update && <p className="text-sm font-semibold text-accent-emerald">Version {formatReleaseVersion(update.version)}</p>}
        </div>
      </div>
      <p id="update-description" aria-live="polite" className="text-sm text-secondary">
        {update ? 'A new update is ready to install. Solace will restart to apply it.'
          : checking ? 'Checking for updates…'
            : status.phase === 'error' ? status.message : `You are on the latest version (${formatReleaseVersion(currentVersion)}).`}
      </p>
      {update?.body && <p className="content-scroll mt-3 max-h-40 overflow-auto whitespace-pre-line break-words text-sm text-secondary">{update.body}</p>}
      <div className="mt-6 flex justify-end gap-2">
        <button autoFocus type="button" onClick={onLater} className="interactive-transition rounded-md border border-ink/10 bg-ink/5 px-4 py-2 text-sm font-semibold hover:bg-ink/10">{update ? 'Later' : 'Close'}</button>
        {update && <button type="button" onClick={onUpdate} className="interactive-transition rounded-md bg-accent-emerald px-4 py-2 text-sm font-bold text-action hover:bg-accent-emerald-hover">Update Now</button>}
        {status.phase === 'error' && <button type="button" onClick={onRetry} className="interactive-transition rounded-md bg-accent-emerald px-4 py-2 text-sm font-bold text-action hover:bg-accent-emerald-hover">Try Again</button>}
      </div>
    </motion.dialog>
  );
}
