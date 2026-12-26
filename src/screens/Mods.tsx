import { invoke } from '@tauri-apps/api/core';
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { FolderOpen, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { InstallModModal } from '../components/InstallModModal';
import { ModrinthStore, projectLabels } from '../components/ModrinthStore';
import type { ModrinthProject, ProjectType } from '../components/ModrinthStore';
import { SettingToggle } from '../components/settings/SettingToggle';
import { loaderLabels } from '../data/versions';
import type { Instance } from '../data/instances';
import type { LaunchProgress } from '../hooks/useGameLaunch';

type InstalledMod = { filename: string; size: number; enabled: boolean; system: boolean; system_name: string | null };
type ModCommand = 'toggle_mod_status' | 'delete_mod' | 'open_mods_folder';
type Tab = 'installed' | ProjectType;
const tabs: Tab[] = ['installed', 'mod', 'resourcepack', 'shader'];

function formatSize(bytes: number) {
  return bytes >= 1024 * 1024 ? `${(bytes / (1024 * 1024)).toFixed(1)} MiB` : `${Math.ceil(bytes / 1024)} KiB`;
}

export function Mods({ instance, instanceError, gamePhase }: {
  instance?: Instance;
  instanceError: string;
  gamePhase: LaunchProgress['phase'];
}) {
  const [tab, setTab] = useState<Tab>('installed');
  const [mods, setMods] = useState<InstalledMod[] | null>(null);
  const [loadError, setLoadError] = useState('');
  const [actionError, setActionError] = useState('');
  const [updating, setUpdating] = useState(false);
  const [installedRevision, setInstalledRevision] = useState(0);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const [install, setInstall] = useState<{ project: ModrinthProject; projectType: ProjectType } | null>(null);
  const [toast, setToast] = useState<{ message: string } | null>(null);
  const reduceMotion = useReducedMotion();
  const request = useRef(0);
  const actionPending = useRef(false);
  const gameBusy = gamePhase === 'launching' || gamePhase === 'running';
  const instanceId = instance?.id;
  const canManage = Boolean(instance && instance.loader !== 'vanilla');

  const loadMods = useCallback(async () => {
    const id = ++request.current;
    try {
      const files = await invoke<InstalledMod[]>('get_installed_mods', { instanceId });
      if (id === request.current) {
        setMods(files);
        setLoadError('');
      }
    } catch (error) {
      if (id === request.current) setLoadError(typeof error === 'string' ? error : 'Could not load installed mods.');
    }
  }, [instanceId]);

  useEffect(() => {
    if (!canManage || tab !== 'installed') return;
    void loadMods();
    window.addEventListener('focus', loadMods);
    return () => {
      request.current += 1;
      window.removeEventListener('focus', loadMods);
    };
  }, [canManage, gamePhase, installedRevision, loadMods, tab]);

  useEffect(() => {
    if (!toast) return;
    const timeout = window.setTimeout(() => setToast(null), 3000);
    return () => window.clearTimeout(timeout);
  }, [toast]);

  async function runAction(command: ModCommand, filename?: string) {
    if (!canManage || actionPending.current || (filename && gameBusy)) return;
    actionPending.current = true;
    setUpdating(true);
    setActionError('');
    try {
      await invoke(command, filename ? { instanceId, filename } : { instanceId });
      if (command === 'delete_mod') setConfirmDelete(null);
    } catch (error) {
      setActionError(typeof error === 'string' ? error : 'Could not complete the mod action.');
    } finally {
      await loadMods();
      actionPending.current = false;
      setUpdating(false);
    }
  }

  function onInstalled(message: string, target: Instance) {
    setToast({ message });
    if (install?.projectType === 'mod' && target.id === instanceId) {
      setMods(null);
      setTab('installed');
      setInstalledRevision((revision) => revision + 1);
    }
    setInstall(null);
  }

  return (
    <main className="p-8">
      <header className="flex flex-wrap items-center justify-between gap-4">
        <h1 className="text-3xl">Mods Manager</h1>
        {tab === 'installed' && <button
          type="button"
          disabled={!canManage || updating}
          onClick={() => void runAction('open_mods_folder')}
          className="interactive-transition inline-flex items-center gap-2 rounded-md border border-accent-emerald/40 bg-accent-emerald/10 px-4 py-2 text-sm font-semibold text-accent-emerald enabled:hover:border-accent-emerald/70 enabled:hover:bg-accent-emerald/20 disabled:opacity-50"
        >
          <FolderOpen size={17} aria-hidden="true" />
          Open Mods Folder
        </button>}
      </header>

      {instance && <p className="mt-2 text-sm text-secondary">Managing instance: {instance.name} · {instance.version} {loaderLabels[instance.loader]}</p>}
      <nav aria-label="Mods Manager views" className="mt-5 flex flex-wrap gap-2 border-b border-ink/10 pb-3">
        {tabs.map((item) => (
          <button
            type="button"
            key={item}
            aria-pressed={tab === item}
            disabled={updating || (item !== 'installed' && !instance)}
            onClick={() => setTab(item)}
            className={`interactive-transition rounded-md border border-transparent px-4 py-2 text-sm font-semibold enabled:hover:border-ink/10 disabled:opacity-50 ${tab === item ? 'bg-accent-emerald/15 text-accent-emerald' : 'text-secondary enabled:hover:bg-ink/10 enabled:hover:text-primary'}`}
          >
            {item === 'installed' ? 'Installed' : projectLabels[item]}
          </button>
        ))}
      </nav>
      {instanceError && <p role="alert" className="mt-4 text-sm text-danger">{instanceError}</p>}
      {!instance && !instanceError && <p className="mt-6 text-sm text-secondary">Set an active instance on the Instances tab to view its mods.</p>}

      {tab !== 'installed' && instance && (
        <ModrinthStore
          key={tab}
          instance={instance}
          projectType={tab}
          gameBusy={gameBusy}
          onDownload={(project) => setInstall({ project, projectType: tab })}
        />
      )}
      {install && (
        <InstallModModal
          {...install}
          preferredInstanceId={instanceId}
          gameBusy={gameBusy}
          onClose={() => setInstall(null)}
          onInstalled={onInstalled}
        />
      )}

      {tab === 'installed' && <>
      {instance?.loader === 'vanilla' && <p className="mt-6 text-sm text-secondary">Set a modded instance as active on the Instances tab to manage its mods.</p>}
      {canManage && gameBusy && <p className="mt-3 text-sm text-secondary">Close Minecraft to change installed mods.</p>}
      {loadError && <p role="alert" className="mt-4 text-sm text-danger">{loadError}</p>}
      {actionError && <p role="alert" className="mt-4 text-sm text-danger">{actionError}</p>}
      {!mods && canManage && !loadError && <p role="status" className="mt-6 text-sm text-secondary">Loading installed mods…</p>}
      {mods?.length === 0 && !loadError && <p className="mt-6 text-sm text-secondary">No mods are installed for this instance yet.</p>}

      {Boolean(mods?.length) && (
        <ul className="bg-glass mt-6 divide-y divide-ink/5 overflow-hidden rounded-panel shadow-card">
          {mods?.map(({ filename, size, enabled, system, system_name: systemName }, index) => {
            const name = filename;
            const disabled = gameBusy || updating;

            return (
              <li key={filename} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 px-5 py-4">
                <div className={`min-w-0 flex-1 basis-48 ${enabled ? '' : 'opacity-50'}`}>
                  <p className="truncate font-semibold text-primary" title={filename}>{name}</p>
                  <p className="mt-0.5 truncate text-xs text-secondary">{systemName ? `${systemName} (System) · ` : ''}{formatSize(size)}</p>
                </div>
                {!system && confirmDelete === filename ? (
                  <div role="group" aria-label={`Confirm deletion of ${name}`} className="flex items-center gap-2 text-sm">
                    <span className="text-secondary">Delete this file?</span>
                    <button type="button" className="interactive-transition rounded-md px-2 py-1 text-primary hover:bg-ink/10" onClick={() => setConfirmDelete(null)}>Cancel</button>
                    <button type="button" disabled={disabled} onClick={() => void runAction('delete_mod', filename)} className="interactive-transition rounded-md bg-red-500/15 px-2 py-1 font-semibold text-red-300 enabled:hover:bg-red-500/25 disabled:opacity-50">Delete</button>
                  </div>
                ) : (
                  <div className="flex shrink-0 items-center gap-4">
                    <SettingToggle
                      id={`mod-toggle-${index}`}
                      aria-label={`Enable ${name}`}
                      checked={enabled}
                      disabled={disabled}
                      onChange={() => void runAction('toggle_mod_status', filename)}
                    />
                    <button
                      type="button"
                      aria-label={`Delete ${name}`}
                      title={system ? `${systemName} is managed by the launcher` : `Delete ${name}`}
                      disabled={disabled || system}
                      onClick={() => setConfirmDelete(filename)}
                      className="interactive-transition grid size-9 place-items-center rounded-md border border-transparent text-secondary enabled:hover:border-ink/10 enabled:hover:bg-ink/10 enabled:hover:text-red-300 disabled:opacity-50"
                    >
                      <Trash2 size={17} aria-hidden="true" />
                    </button>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
      </>}
      {createPortal(
        <div role="status" aria-atomic="true" className="pointer-events-none fixed bottom-[5.5rem] right-6 z-20">
          <AnimatePresence initial={false}>
            {toast && (
              <motion.p
                key="modrinth-toast"
                className="rounded-card border border-ink/10 bg-panel px-4 py-3 text-sm font-semibold text-primary shadow-elevated"
                initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
                transition={{ duration: reduceMotion ? 0 : 0.2 }}
              >
                {toast.message}
              </motion.p>
            )}
          </AnimatePresence>
        </div>,
        document.body,
      )}
    </main>
  );
}
