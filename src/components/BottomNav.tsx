import { motion, useReducedMotion } from 'framer-motion';
import { LogOut, Plus, RefreshCw } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link, NavLink } from 'react-router-dom';
import { accountId } from '../data/account';
import type { AccountProfile, SavedAccount } from '../data/account';
import { NAV, navPath } from '../data/nav';
import type { UpdateStatus } from '../hooks/useUpdater';
import { AccountAvatar } from './AccountAvatar';
import { SolaceLockup } from './SolaceLockup';

type NavId = (typeof NAV)[number]['id'];

export function BottomNav({ activeId, account, savedAccounts, updatePhase, onSwitchAccount, onSignIn, onLogOut, onShowUpdate }: {
  activeId?: NavId;
  account: AccountProfile | null;
  savedAccounts: SavedAccount[];
  updatePhase: UpdateStatus['phase'];
  onSwitchAccount: (account: SavedAccount) => void;
  onSignIn: () => void;
  onLogOut: () => Promise<void>;
  onShowUpdate: () => void;
}) {
  const reduceMotion = useReducedMotion();
  const [switchError, setSwitchError] = useState(false);
  const [isAccountMenuOpen, setAccountMenuOpen] = useState(false);
  const profileButton = useRef<HTMLButtonElement>(null);
  const accountMenu = useRef<HTMLDivElement>(null);
  const updateLabel = {
    idle: 'Check for Updates',
    checking: 'Checking for Updates',
    current: 'Up-To-Date',
    available: 'Update Available',
    error: 'Update Check Failed',
  }[updatePhase];

  useEffect(() => {
    if (isAccountMenuOpen) accountMenu.current?.focus();
  }, [isAccountMenuOpen]);

  async function accountAction(action: () => void | Promise<void>) {
    try {
      await action();
    } catch {
      setSwitchError(true);
    }
  }

  return (
    <footer className="glass-edge fixed inset-x-0 bottom-0 z-20 grid h-16 grid-cols-[1fr_auto_1fr] items-center gap-3 border-t border-neutral/60 bg-panel/90 px-5">
      <SolaceLockup />
      <nav aria-label="Main navigation" className="h-full">
        <ul className="flex h-full items-center gap-1">
          {NAV.map((item) => (
            <li key={item.id} className="relative flex h-full items-center">
              <NavLink
                to={navPath(item.id)}
                end
                aria-keyshortcuts={item.shortcut}
                className={({ isActive }) => [
                  'interactive-transition relative flex h-10 items-center gap-2 whitespace-nowrap rounded-md border border-transparent px-2 text-sm font-semibold hover:border-ink/10 focus-visible:-outline-offset-2',
                  isActive ? 'border-accent-emerald/35 bg-accent-emerald/10 text-accent-emerald' : 'text-secondary hover:bg-ink/5 hover:text-primary',
                ].join(' ')}
              >
                <item.icon size={18} aria-hidden="true" />
                {item.label}
                {/* Reveal this slot when Cosmetics has an unread update. */}
                {'badgeSlot' in item && <span className="absolute right-1.5 top-1.5 hidden size-1.5 rounded-full bg-accent-brass" aria-hidden="true" />}
              </NavLink>
              {activeId === item.id && (
                <motion.span
                  className="pointer-events-none absolute inset-x-2 top-0 h-[3px] rounded-b-full bg-accent-emerald"
                  layoutId={reduceMotion ? undefined : 'bottom-nav-active-accent'}
                  transition={{ duration: 0.2, ease: 'easeOut' }}
                  aria-hidden="true"
                />
              )}
            </li>
          ))}
        </ul>
      </nav>

      <div
        className="relative w-full min-w-0 max-w-[12rem] justify-self-end"
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget)) setAccountMenuOpen(false);
        }}
      >
        <div className="flex min-w-0 items-center gap-1 rounded-card border border-ink/10 bg-ink/5 px-1.5 py-1">
          <button
            type="button"
            ref={profileButton}
            aria-label={account ? `${account.username} profile` : 'Sign in'}
            aria-haspopup={account ? undefined : 'dialog'}
            aria-expanded={account ? isAccountMenuOpen : undefined}
            aria-controls={account && isAccountMenuOpen ? 'solace-account-menu' : undefined}
            onClick={() => {
              if (!account) {
                onSignIn();
                return;
              }
              setSwitchError(false);
              setAccountMenuOpen((current) => !current);
            }}
            onContextMenu={account ? (event) => { event.preventDefault(); setAccountMenuOpen(true); } : undefined}
            onKeyDown={(event) => {
              if (account && (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))) {
                event.preventDefault();
                setAccountMenuOpen(true);
              }
            }}
            className="interactive-transition flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-0.5 text-left enabled:hover:bg-ink/10"
          >
            <AccountAvatar size={32} uuid={account?.uuid} refreshKey={account?.avatarUpdatedAt} uploadedAvatar={account?.uploadedSkin?.avatar} />
            <span className="min-w-0 flex-1">
              <span className={`block truncate text-[13px] font-semibold ${account ? 'text-primary' : 'text-accent-emerald'}`}>{account?.username ?? 'Sign in'}</span>
              <span className="block truncate text-[11px] font-normal text-secondary">{account ? 'Microsoft Account' : 'Not signed in'}</span>
            </span>
          </button>
          <button type="button" title={updateLabel} aria-label={updateLabel} aria-haspopup="dialog"
            onClick={() => { setAccountMenuOpen(false); onShowUpdate(); }}
            className="interactive-transition grid size-7 shrink-0 place-items-center rounded-md text-secondary hover:bg-ink/10">
            <RefreshCw size={16} aria-hidden="true" className={updatePhase === 'checking' ? 'motion-safe:animate-spin' : undefined} />
            {(updatePhase === 'available' || updatePhase === 'current') && <span title={updateLabel} className={`absolute right-1 top-1 size-2 rounded-full ${updatePhase === 'available' ? 'bg-accent-brass' : 'bg-success'}`} aria-hidden="true" />}
          </button>
        </div>
        {account && isAccountMenuOpen && (
          <div
            ref={accountMenu}
            id="solace-account-menu"
            aria-label="Saved accounts"
            tabIndex={-1}
            className="absolute bottom-full right-0 z-30 mb-2 w-72 rounded-card border border-ink/10 bg-panel p-2 shadow-elevated"
            onKeyDown={(event) => {
              if (event.key !== 'Escape') return;
              event.preventDefault();
              setAccountMenuOpen(false);
              profileButton.current?.focus();
            }}
          >
            <ul className="content-scroll max-h-[min(42vh,280px)] space-y-1 overflow-y-auto">
              {savedAccounts.map((entry) => {
                const isActive = accountId(entry.uuid) === accountId(account.uuid);
                return (
                  <li key={entry.uuid} className="flex items-center gap-1">
                    <button type="button" aria-current={isActive ? 'true' : undefined} onClick={() => {
                      setAccountMenuOpen(false);
                      onSwitchAccount(entry);
                    }}
                      className="interactive-transition flex min-w-0 flex-1 items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-ink/10">
                      <AccountAvatar size={32} uuid={entry.uuid} refreshKey={isActive ? account.avatarUpdatedAt : undefined} uploadedAvatar={isActive ? account.uploadedSkin?.avatar : undefined} />
                      <span className="truncate text-sm font-semibold">{entry.username}</span>
                    </button>
                    {isActive && <button type="button" onClick={() => void accountAction(async () => { await onLogOut(); setAccountMenuOpen(false); })}
                      className="interactive-transition shrink-0 rounded-md px-2 py-1.5 text-xs font-semibold text-danger hover:bg-ink/10">
                      <LogOut className="mr-1 inline" size={13} aria-hidden="true" /> Log Out
                    </button>}
                  </li>
                );
              })}
            </ul>
            <Link to={`${navPath('settings')}?section=account`} onClick={() => setAccountMenuOpen(false)}
              className="interactive-transition mt-1 block rounded-md px-2 py-2 text-sm font-semibold text-secondary hover:bg-ink/10 hover:text-primary">
              Manage account
            </Link>
            <button type="button" onClick={() => { setAccountMenuOpen(false); onSignIn(); }}
              className="interactive-transition mt-1 flex w-full items-center justify-between rounded-md border-t border-ink/10 px-2 py-2 text-left text-sm font-semibold text-secondary hover:bg-ink/10 hover:text-primary">
              Add Account <Plus size={16} aria-hidden="true" />
            </button>
            {switchError && <p role="alert" className="px-2 py-1 text-sm text-danger">Could not update saved accounts.</p>}
          </div>
        )}
      </div>
    </footer>
  );
}
