import { invoke } from '@tauri-apps/api/core';
import { LoaderCircle } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { Instance } from '../data/instances';
import { loaderLabels } from '../data/versions';
import type { ModrinthProject, ProjectType } from './ModrinthStore';

type Props = {
  project: ModrinthProject;
  projectType: ProjectType;
  preferredInstanceId?: string;
  gameBusy: boolean;
  onClose: () => void;
  onInstalled: (message: string, instance: Instance) => void;
};

export function InstallModModal({ project, projectType, preferredInstanceId, gameBusy, onClose, onInstalled }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const submitting = useRef(false);
  const [instances, setInstances] = useState<Instance[] | null>(null);
  const [instanceId, setInstanceId] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const instance = instances?.find(({ id }) => id === instanceId);
  const needsModLoader = projectType === 'mod' && instance?.loader === 'vanilla';

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  useEffect(() => {
    let active = true;
    void invoke<Instance[]>('get_instances').then((entries) => {
      if (!active) return;
      setInstances(entries);
      const defaultInstance = entries.find(({ id }) => id === preferredInstanceId) ?? entries[0];
      setInstanceId(defaultInstance?.id ?? '');
    }).catch((failure) => {
      if (!active) return;
      setInstances([]);
      setError(typeof failure === 'string' ? failure : 'Could not load Minecraft instances.');
    });
    return () => { active = false; };
  }, [preferredInstanceId]);

  async function install(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || gameBusy || !instance || needsModLoader) return;

    submitting.current = true;
    setBusy(true);
    setError('');
    try {
      const message = await invoke<string>('install_modrinth_project', { projectId: project.id, instanceId: instance.id, projectType });
      onInstalled(message, instance);
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : 'Could not install this Modrinth project.');
      submitting.current = false;
      setBusy(false);
    }
  }

  return createPortal(
    <dialog
      ref={dialog}
      aria-labelledby="install-project-heading"
      onCancel={(event) => {
        event.preventDefault();
        if (!submitting.current) onClose();
      }}
      className="bg-glass m-auto max-h-[calc(100vh-2rem)] w-11/12 max-w-[440px] overflow-y-auto rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75 backdrop:backdrop-blur-sm"
    >
      <form onSubmit={(event) => void install(event)} className="grid gap-4">
        <h2 id="install-project-heading" className="break-words text-2xl">Install {project.title}</h2>
        <div>
          <label className="grid gap-1.5 text-sm font-semibold">
            Target instance
            <select
              value={instanceId}
              aria-describedby={instance ? 'install-instance-details' : undefined}
              disabled={busy || !instances?.length}
              onChange={(event) => {
                setInstanceId(event.target.value);
                setError('');
              }}
              className="interactive-transition w-full rounded-md border border-ink/10 bg-ink/5 px-3 py-2.5 text-primary enabled:hover:border-ink/20 disabled:opacity-60 [&_option]:bg-panel"
            >
              {!instances?.length && <option value="">{instances ? 'No instances available' : 'Loading instances…'}</option>}
              {instances?.map((entry) => (
                <option key={entry.id} value={entry.id}>
                  {instances.some((other) => other.id !== entry.id && other.name === entry.name) ? `${entry.name} (${entry.id})` : entry.name}
                </option>
              ))}
            </select>
          </label>
          {instance && <p id="install-instance-details" className="mt-2 text-sm text-secondary">Minecraft {instance.version} · {loaderLabels[instance.loader]}</p>}
        </div>
        {needsModLoader && <p className="text-sm text-secondary">Choose an instance with a mod loader to install this mod.</p>}
        {gameBusy && <p className="text-sm text-secondary">Close Minecraft before installing a project.</p>}
        {error && <p role="alert" className="break-words text-sm text-danger">{error}</p>}
        <div className="flex justify-end gap-2">
          <button type="button" disabled={busy} onClick={onClose} className="interactive-transition rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold enabled:hover:bg-ink/10 disabled:opacity-50">Cancel</button>
          <button type="submit" disabled={busy || gameBusy || !instance || needsModLoader} aria-busy={busy} className="interactive-transition inline-flex items-center gap-2 rounded-md bg-accent-emerald px-3 py-2 text-sm font-bold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50">
            {busy && <LoaderCircle size={16} aria-hidden="true" className="motion-safe:animate-spin" />}
            {busy ? 'Installing…' : 'Install'}
          </button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}
