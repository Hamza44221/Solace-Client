import { invoke, isTauri } from '@tauri-apps/api/core';
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { LoaderCircle } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { AccountAvatar } from '../components/AccountAvatar';
import { clearSavedSession, mergeRestoredSession, readSavedSession, restoreAccountSession } from '../data/account';
import type { AccountSession, SavedAccount } from '../data/account';

type LoginStart = { url: string; verifier: string };
const primaryButton = 'interactive-transition w-full rounded-md border border-transparent bg-accent-emerald px-4 py-3 text-sm font-semibold text-action hover:border-ink/20 hover:bg-accent-emerald-hover';

export type LoginRequest = { message?: string; savedAccount?: SavedAccount };

export function Login({ request, onDismiss, onComplete, savedAccounts }: {
  request: LoginRequest | null;
  onDismiss: () => void;
  onComplete: (account: AccountSession, request: LoginRequest) => void;
  savedAccounts: SavedAccount[];
}) {
  const [state, setState] = useState<'idle' | 'loading'>('idle');
  const [status, setStatus] = useState('Opening Microsoft in your browser...');
  const [error, setError] = useState<string | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const currentRequest = useRef(request);
  const startedRequest = useRef<LoginRequest>(null);
  const inProgress = useRef(false);
  const reduceMotion = useReducedMotion();

  useEffect(() => {
    currentRequest.current = request;
    const element = dialog.current;
    if (request && element && !element.open) {
      if (!inProgress.current) setError(null);
      element.showModal();
    } else if (!request) {
      element?.close();
    }
  }, [request]);

  const startLogin = useCallback(async (savedAccount?: SavedAccount) => {
    if (!request || inProgress.current) return;
    if (!isTauri()) {
      setError('Open the Solace desktop app to sign in.');
      return;
    }

    inProgress.current = true;
    setError(null);
    setStatus(savedAccount ? `Checking the saved sign-in for ${savedAccount.username}…` : 'Opening Microsoft in your browser…');
    setState('loading');

    try {
      if (savedAccount) {
        const stored = readSavedSession(savedAccount.uuid);
        const result = await restoreAccountSession(savedAccount.uuid, stored?.token);
        if (currentRequest.current !== request) return;
        if (result.status === 'ready') {
          onComplete(stored ? mergeRestoredSession(stored, result.session) : result.session, request);
          return;
        }
        if (result.status === 'rejected') clearSavedSession(savedAccount.uuid);
      }
      setStatus('Opening Microsoft in your browser…');
      const { verifier } = await invoke<LoginStart>('start_pkce_login', { selectAccount: Boolean(savedAccount) || savedAccounts.length > 0 });
      setStatus(savedAccount
        ? `Choose the Microsoft account for ${savedAccount.username} in your browser.`
        : 'Waiting for Microsoft sign-in in your browser…');
      const code = await invoke<string>('wait_for_pkce_callback', { verifier });
      setStatus('Retrieving your Minecraft profile…');
      if (currentRequest.current !== request) return;
      const session = await invoke<AccountSession>('exchange_code_for_tokens', { code, verifier, expectedUuid: savedAccount?.uuid });
      onComplete(session, request);
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : failure instanceof Error ? failure.message : 'Could not complete Microsoft sign-in. Please try again.');
    } finally {
      inProgress.current = false;
      setState('idle');
    }
  }, [onComplete, request, savedAccounts.length]);

  useEffect(() => {
    if (request?.savedAccount && startedRequest.current !== request) {
      startedRequest.current = request;
      void startLogin(request.savedAccount);
    }
  }, [request, startLogin]);

  return createPortal(
    <dialog
      ref={dialog}
      aria-labelledby="solace-sign-in"
      aria-describedby={request?.message ? 'solace-sign-in-message' : undefined}
      onCancel={(event) => { event.preventDefault(); onDismiss(); }}
      className="bg-glass glass-sheen content-scroll m-auto max-h-[calc(100vh-2rem)] w-11/12 max-w-[420px] overflow-y-auto overflow-x-hidden rounded-panel p-8 text-center text-primary shadow-overlay backdrop:bg-window/45"
    >
      <img src="/solace-logo.png" alt="" width={56} height={56} className="mx-auto mb-4 size-14" />
      <h2 id="solace-sign-in" className="text-2xl">Sign in with Microsoft</h2>
      {request?.message && <p id="solace-sign-in-message" className="mt-2 text-sm text-secondary">{request.message}</p>}

      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={state}
          className="mt-6 w-full"
          initial={{ opacity: 0, y: reduceMotion ? 0 : 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: reduceMotion ? 0 : -6 }}
          transition={{ duration: reduceMotion ? 0 : 0.2 }}
        >
          {state === 'idle' && (
            <>
              {error && <p role="alert" className="mb-4 text-sm text-danger">{error}</p>}
              <button type="button" className={primaryButton} onClick={() => void startLogin()}>
                Continue with Microsoft
              </button>
              {savedAccounts.length > 0 && (
                <ul aria-label="Saved accounts" className="mt-5 max-h-32 space-y-1 overflow-y-auto">
                  {savedAccounts.map((entry) => (
                    <li key={entry.uuid}>
                      <button type="button" onClick={() => void startLogin(entry)}
                        aria-label={`Sign in as ${entry.username}`}
                        className="interactive-transition flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-ink/10">
                        <AccountAvatar size={32} uuid={entry.uuid} />
                        <span className="truncate">{entry.username}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}

          {state === 'loading' && (
            <div role="status" className="flex items-center justify-center gap-3 py-3 text-sm text-secondary">
              <LoaderCircle size={20} className="shrink-0 text-accent-emerald motion-safe:animate-spin" aria-hidden="true" />
              {status}
            </div>
          )}

        </motion.div>
      </AnimatePresence>

      <button autoFocus type="button" onClick={onDismiss}
        className="interactive-transition mt-5 rounded-md px-3 py-2 text-sm font-semibold text-secondary hover:bg-ink/10 hover:text-primary">
        Back to launcher
      </button>
    </dialog>,
    document.body,
  );
}
