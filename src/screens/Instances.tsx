import { invoke, isTauri } from '@tauri-apps/api/core';
import { ClipboardCopy, Copy, FileText, FolderOpen, MoreHorizontal, Pencil, Play, Plus, Search, ShieldCheck, Trash2 } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { createPortal } from 'react-dom';
import { CreateInstanceModal } from '../components/CreateInstanceModal';
import { InstanceIconBadge, InstanceIconSelect } from '../components/InstanceIcon';
import type { Instance, InstanceIcon } from '../data/instances';
import { formatPlaytime } from '../data/instances';
import { chooseJavaExecutable } from '../data/java';
import { isCatalogVersion, loaderLabels } from '../data/versions';
import { loadSettings } from '../data/settings';
import type { GameLaunch } from '../hooks/useGameLaunch';

const primaryButton = 'interactive-transition inline-flex items-center justify-center gap-2 rounded-md bg-accent-emerald px-3 py-2 text-sm font-bold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50';
const quietButton = 'interactive-transition inline-flex items-center justify-center gap-2 rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold text-primary enabled:hover:border-ink/20 enabled:hover:bg-ink/10 disabled:opacity-50';
const menuButton = 'interactive-transition flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm font-semibold enabled:hover:bg-ink/10 disabled:opacity-50';

type Edit = { action: 'edit' | 'delete'; instance: Instance };
type InstanceFolder = 'instance' | 'mods' | 'logs' | 'crash-reports' | 'screenshots' | 'config';
type InstanceAction = InstanceFolder | 'copy-path' | 'copy-id' | 'verify' | 'live-logs';

const folders: { id: InstanceFolder; label: string }[] = [
  { id: 'instance', label: 'Open Instance Folder' },
  { id: 'mods', label: 'Open Mods Folder' },
  { id: 'logs', label: 'Open Logs Folder' },
  { id: 'crash-reports', label: 'Open Crash Reports Folder' },
  { id: 'screenshots', label: 'Open Screenshots Folder' },
  { id: 'config', label: 'Open Config Folder' },
];

export default function Instances({ game, mayCreate }: { game: GameLaunch; mayCreate: () => boolean }) {
  const { instances, selectedInstance, instanceError, progress } = game;
  const [createOpen, setCreateOpen] = useState(false);
  const [edit, setEdit] = useState<Edit | null>(null);
  const [notice, setNotice] = useState('');
  const [duplicateError, setDuplicateError] = useState('');
  const [duplicating, setDuplicating] = useState(false);
  const [query, setQuery] = useState('');
  const [actionError, setActionError] = useState('');
  const [verifying, setVerifying] = useState<string | null>(null);
  const copying = useRef(false);
  const actionPending = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const terms = query.toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
  const visibleInstances = instances?.filter((instance) => {
    const fields = `${instance.name} ${instance.version} ${loaderLabels[instance.loader]}`.toLocaleLowerCase();
    return terms.every((term) => fields.includes(term));
  });

  async function duplicateInstance(instance: Instance) {
    if (copying.current || !mayCreate()) return;
    copying.current = true;
    setDuplicating(true);
    setNotice('');
    setDuplicateError('');
    try {
      const copy = await game.duplicateInstance(instance.id);
      setNotice(`${copy.name} created.`);
    } catch (error) {
      setDuplicateError(typeof error === 'string' ? error : 'Could not duplicate the instance.');
    } finally {
      copying.current = false;
      setDuplicating(false);
    }
  }

  async function saveEdit(name: string, icon: InstanceIcon, javaPath: string) {
    if (!edit) return;
    if (edit.action === 'edit') {
      await game.updateInstance(edit.instance.id, name, icon, javaPath);
      setNotice(`Saved ${name}.`);
    } else {
      const warning = await game.deleteInstance(edit.instance.id);
      setNotice(warning ?? `${edit.instance.name} deleted.`);
      requestAnimationFrame(() => heading.current?.focus());
    }
    setEdit(null);
  }

  async function runInstanceAction(instance: Instance, action: InstanceAction) {
    if (action === 'live-logs') {
      game.openLogs(instance.id);
      return;
    }
    if (actionPending.current) return;
    actionPending.current = true;
    setActionError('');
    setNotice('');
    try {
      if (action === 'copy-path' || action === 'copy-id') {
        const text = action === 'copy-path'
          ? await invoke<string>('get_instance_path', { instanceId: instance.id })
          : instance.id;
        await navigator.clipboard.writeText(text);
        setNotice(action === 'copy-path' ? 'Instance path copied.' : 'Instance ID copied.');
      } else if (action === 'verify') {
        setVerifying(instance.id);
        const { javaMode, javaPath, fastRenderer } = loadSettings();
        setNotice(await invoke<string>('verify_instance_files', { instanceId: instance.id, javaMode, javaPath, fastRenderer }));
      } else {
        await invoke('open_instance_folder', { instanceId: instance.id, folder: action });
      }
    } catch (error) {
      setActionError(typeof error === 'string' ? error : error instanceof Error ? error.message : 'Could not complete the instance action.');
    } finally {
      actionPending.current = false;
      setVerifying(null);
    }
  }

  return (
    <main className="p-8">
      <header className="mb-6 flex items-center justify-between gap-4">
        <h1 ref={heading} tabIndex={-1} className="text-3xl">Instances</h1>
        <button type="button" className={quietButton} disabled={game.signedIn && (!isTauri() || (!instances && !instanceError))}
          onClick={() => { if (mayCreate()) setCreateOpen(true); }}>
          <Plus size={16} aria-hidden="true" /> Create Instance
        </button>
      </header>

      <label className="bg-glass mb-5 flex max-w-lg items-center gap-3 rounded-md px-3 focus-within:border-accent-emerald/60">
        <Search size={17} className="shrink-0 text-secondary" aria-hidden="true" />
        <span className="sr-only">Search instances</span>
        <input type="search" value={query} onChange={(event) => setQuery(event.currentTarget.value)}
          placeholder="Search by name, version, or loader" className="min-w-0 flex-1 bg-transparent py-2.5 text-sm placeholder:text-secondary focus-visible:outline-none" />
      </label>

      {instanceError && <p role="alert" className="mb-4 text-sm text-danger">{instanceError}</p>}
      {notice && <p role="status" className="mb-4 break-words text-sm text-secondary">{notice}</p>}
      {duplicating && <p role="status" className="mb-4 text-sm text-secondary">Copying instance files…</p>}
      {verifying && <p role="status" className="mb-4 break-words text-sm text-secondary">Verifying files for {instances?.find(instance => instance.id === verifying)?.name}…</p>}
      {actionError && <p role="alert" className="mb-4 break-words text-sm text-danger">{actionError}</p>}
      {duplicateError && <p role="alert" className="mb-4 break-words text-sm text-danger">{duplicateError}</p>}
      {progress.message && (
        <p role={progress.phase === 'error' ? 'alert' : 'status'} className={`mb-4 break-words text-sm ${progress.phase === 'error' ? 'text-danger' : 'text-secondary'}`}>
          {progress.message}
        </p>
      )}
      {!instances && !instanceError && <p role="status" className="text-sm text-secondary">Loading instances…</p>}
      {instances?.length === 0 && <p className="bg-glass rounded-panel p-6 text-sm text-secondary">No instances yet. Create an instance to choose a Minecraft version and loader.</p>}
      {Boolean(instances?.length) && visibleInstances?.length === 0 && <p role="status" className="bg-glass rounded-panel p-6 text-sm text-secondary">No instances match your search.</p>}

      {visibleInstances && visibleInstances.length > 0 && (
        <ul className="grid grid-cols-3 gap-6" aria-label="Minecraft instances">
          {visibleInstances.map((instance) => {
            const phase = game.instanceProgress(instance.id).phase;
            return <InstanceCard
              key={instance.id}
              instance={instance}
              active={instance.id === selectedInstance?.id}
              gameBusy={phase === 'launching' || phase === 'running' || verifying === instance.id}
              duplicating={duplicating}
              phase={phase}
              hasLogs={game.logInstances.some(item => item.id === instance.id)}
              onPlay={() => void game.launch(instance.id)}
              onActivate={() => game.selectInstance(instance.id)}
              onEdit={(action) => setEdit({ action, instance })}
              onDuplicate={() => void duplicateInstance(instance)}
              onAction={(action) => void runInstanceAction(instance, action)}
            />;
          })}
        </ul>
      )}

      <CreateInstanceModal
        open={createOpen && game.signedIn}
        mayCreate={mayCreate}
        preferredInstance={selectedInstance}
        onDismiss={() => setCreateOpen(false)}
        onCreated={(instance) => {
          setCreateOpen(false);
          setNotice(`${instance.name} created.`);
          void game.instanceCreated(instance);
        }}
      />
      {edit && <EditInstanceDialog edit={edit} onClose={() => setEdit(null)} onSave={saveEdit} />}
    </main>
  );
}

type CardProps = {
  instance: Instance;
  active: boolean;
  gameBusy: boolean;
  duplicating: boolean;
  phase: GameLaunch['progress']['phase'];
  hasLogs: boolean;
  onPlay: () => void;
  onActivate: () => void;
  onEdit: (action: Edit['action']) => void;
  onDuplicate: () => void;
  onAction: (action: InstanceAction) => void;
};

function InstanceCard({ instance, active, gameBusy, duplicating, phase, hasLogs, onPlay, onActivate, onEdit, onDuplicate, onAction }: CardProps) {
  const menu = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const menuId = useId();
  const [menuOpen, setMenuOpen] = useState(false);
  const playLabel = phase === 'running' ? 'Running…' : phase === 'launching' ? 'Launching…' : 'Play';
  const supported = isCatalogVersion(instance.version);

  function positionMenu() {
    const popover = menu.current;
    const anchor = trigger.current?.getBoundingClientRect();
    if (!popover || !anchor) return;
    const topLimit = 48;
    const bottomLimit = window.innerHeight - 72;
    const below = bottomLimit - anchor.bottom - 6;
    const above = anchor.top - topLimit - 6;
    const showBelow = below >= 470 || below >= above;
    popover.style.left = `${Math.max(8, anchor.right - Math.min(264, window.innerWidth - 16))}px`;
    popover.style.maxHeight = `${Math.max(0, showBelow ? below : above)}px`;
    popover.style.top = showBelow ? `${anchor.bottom + 6}px` : 'auto';
    popover.style.bottom = showBelow ? 'auto' : `${window.innerHeight - anchor.top + 6}px`;
  }

  useEffect(() => {
    if (!menuOpen) return;
    function closeOnPageScroll(event: Event) {
      if (!menu.current?.matches(':popover-open')) return;
      if (event.type === 'scroll' && event.target instanceof Node && menu.current.contains(event.target)) return;
      menu.current.hidePopover();
    }
    window.addEventListener('scroll', closeOnPageScroll, true);
    window.addEventListener('resize', closeOnPageScroll);
    return () => {
      window.removeEventListener('scroll', closeOnPageScroll, true);
      window.removeEventListener('resize', closeOnPageScroll);
    };
  }, [menuOpen]);

  function chooseAction(action: () => void) {
    menu.current?.hidePopover();
    trigger.current?.focus();
    action();
  }

  return (
    <li className="min-w-0">
      <article className={`bg-glass interactive-transition flex h-full min-w-0 flex-col gap-4 rounded-panel p-4 shadow-card ${active ? 'border-selected' : ''}`}>
        <div className="flex items-start justify-between gap-3">
          <InstanceIconBadge icon={instance.icon} />
          <button ref={trigger} type="button" popoverTarget={menuId} onClick={positionMenu} aria-expanded={menuOpen}
            aria-label={`Actions for ${instance.name}`} className="interactive-transition grid size-8 place-items-center rounded-md border border-transparent text-secondary hover:border-ink/10 hover:bg-ink/10 hover:text-primary">
            <MoreHorizontal size={19} aria-hidden="true" />
          </button>
          <div ref={menu} id={menuId} popover="auto" onToggle={(event) => setMenuOpen(event.currentTarget.matches(':popover-open'))}
            aria-label={`Actions for ${instance.name}`}
            className="content-scroll fixed inset-auto m-0 w-[min(264px,calc(100vw-16px))] overflow-y-auto overscroll-contain rounded-md border border-neutral bg-panel p-1 text-primary shadow-elevated">
            <button type="button" className={menuButton} disabled={gameBusy || duplicating || !supported} onClick={() => chooseAction(onPlay)}><Play size={14} aria-hidden="true" /> Play</button>
            {hasLogs && <button type="button" className={menuButton} onClick={() => chooseAction(() => onAction('live-logs'))}><FileText size={14} aria-hidden="true" /> View Game Logs</button>}
            <button type="button" className={menuButton} onClick={() => chooseAction(() => onEdit('edit'))}><Pencil size={14} aria-hidden="true" /> Edit Instance</button>
            <button type="button" className={menuButton} disabled={gameBusy || duplicating} onClick={() => chooseAction(onDuplicate)}><Copy size={14} aria-hidden="true" /> Duplicate Instance</button>
            <div className="my-1 border-t border-neutral/60" />
            {folders.map(({ id, label }) => (
              <button key={id} type="button" className={menuButton} onClick={() => chooseAction(() => onAction(id))}>
                <FolderOpen size={14} aria-hidden="true" /> {label}
              </button>
            ))}
            <div className="my-1 border-t border-neutral/60" />
            <button type="button" className={menuButton} onClick={() => chooseAction(() => onAction('copy-path'))}><ClipboardCopy size={14} aria-hidden="true" /> Copy Instance Path</button>
            <button type="button" className={menuButton} onClick={() => chooseAction(() => onAction('copy-id'))}><ClipboardCopy size={14} aria-hidden="true" /> Copy Instance ID</button>
            <button type="button" className={menuButton} disabled={gameBusy || duplicating || !supported} onClick={() => chooseAction(() => onAction('verify'))}><ShieldCheck size={14} aria-hidden="true" /> Verify / Repair Instance Files</button>
            <div className="my-1 border-t border-neutral/60" />
            <button type="button" className={`${menuButton} text-danger`} disabled={gameBusy || duplicating} onClick={() => chooseAction(() => onEdit('delete'))}><Trash2 size={14} aria-hidden="true" /> Delete Instance</button>
          </div>
        </div>

        <div className="flex-1">
          <h2 className="line-clamp-2 break-words text-xl leading-tight" title={instance.name}>{instance.name}</h2>
          <p className="mt-1 text-sm text-secondary">{instance.version} • {loaderLabels[instance.loader]}</p>
          {!supported && <p className="mt-1 text-xs text-accent-brass">Playing requires Minecraft 1.14 or newer.</p>}
          <p className="mt-1 text-xs text-secondary">{formatPlaytime(instance.playtimeSeconds)}</p>
          {instance.javaPath && <p className="mt-1 truncate text-xs text-secondary" title={instance.javaPath}>Custom Java · {instance.javaPath}</p>}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <button type="button" className={primaryButton} aria-label={`${playLabel} ${instance.name}`} onClick={onPlay} disabled={gameBusy || duplicating || !supported}>
            <Play size={15} aria-hidden="true" /> {playLabel}
          </button>
          {active ? (
            <span className="rounded-pill bg-accent-emerald/10 px-2.5 py-1 text-xs font-semibold text-accent-emerald">Active</span>
          ) : (
            <button type="button" className={`${quietButton} py-1 text-xs`} aria-label={`Set ${instance.name} as active`} onClick={onActivate}>Set active</button>
          )}
        </div>
      </article>
    </li>
  );
}

function EditInstanceDialog({ edit, onClose, onSave }: { edit: Edit; onClose: () => void; onSave: (name: string, icon: InstanceIcon, javaPath: string) => Promise<void> }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const submitting = useRef(false);
  const [name, setName] = useState(edit.instance.name);
  const [icon, setIcon] = useState<InstanceIcon>(edit.instance.icon ?? 'default');
  const [javaPath, setJavaPath] = useState(edit.instance.javaPath ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const isDelete = edit.action === 'delete';

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || (!isDelete && !name.trim())) return;
    submitting.current = true;
    setBusy(true);
    setError('');
    try {
      await onSave(name.trim(), icon, javaPath);
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : 'Could not save the instance change.');
      submitting.current = false;
      setBusy(false);
    }
  }

  return createPortal(
    <dialog
      ref={dialog}
      aria-labelledby="edit-instance-heading"
      aria-describedby={isDelete ? 'delete-instance-description' : undefined}
      onCancel={(event) => {
        event.preventDefault();
        if (!submitting.current) onClose();
      }}
      className="bg-glass m-auto w-11/12 max-w-[440px] rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75 backdrop:backdrop-blur-sm"
    >
      <form className="grid gap-4" onSubmit={(event) => void submit(event)}>
        <h2 id="edit-instance-heading" className="text-2xl">{isDelete ? 'Delete instance?' : 'Edit instance'}</h2>
        {isDelete ? (
          <p id="delete-instance-description" className="break-words text-sm text-secondary">Permanently delete <strong className="text-primary">{edit.instance.name}</strong> and its local worlds, mods, and settings?</p>
        ) : (
          <>
            <label className="grid gap-1.5 text-sm font-semibold">
              Instance name
              <input autoFocus required value={name} disabled={busy} onChange={(event) => setName(event.target.value)} className="interactive-transition w-full rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-primary hover:border-ink/20" />
            </label>
            <InstanceIconSelect icon={icon} onChange={setIcon} disabled={busy} />
            <div className="grid min-w-0 gap-2 text-sm">
              <p className="font-semibold">Java override</p>
              <p className="break-all text-xs text-secondary">{javaPath || 'Use global Java settings'}</p>
              <div className="flex gap-2">
                <button type="button" className={quietButton} disabled={busy} onClick={() => {
                  setError('');
                  void chooseJavaExecutable().then(path => { if (path) setJavaPath(path); })
                    .catch(failure => setError(typeof failure === 'string' ? failure : failure instanceof Error ? failure.message : 'Could not open the Java file picker.'));
                }}>Browse…</button>
                {javaPath && <button type="button" className={quietButton} disabled={busy} onClick={() => setJavaPath('')}>Use global</button>}
              </div>
            </div>
          </>
        )}
        {error && <p role="alert" className="break-words text-sm text-danger">{error}</p>}
        <div className="flex justify-end gap-2">
          <button autoFocus={isDelete} type="button" className={quietButton} disabled={busy} onClick={onClose}>Cancel</button>
          <button
            type="submit"
            disabled={busy || (!isDelete && !name.trim())}
            className={isDelete ? 'interactive-transition rounded-md bg-red-600 px-3 py-2 text-sm font-semibold text-white enabled:hover:bg-red-500 disabled:opacity-50' : primaryButton}
          >
            {isDelete ? (busy ? 'Deleting…' : 'Delete instance') : (busy ? 'Saving…' : 'Save changes')}
          </button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}
