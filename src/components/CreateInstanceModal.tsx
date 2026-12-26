import { invoke } from '@tauri-apps/api/core';
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { Instance, InstanceIcon } from '../data/instances';
import { loadSettings } from '../data/settings';
import { loaderLabels } from '../data/versions';
import type { Loader, MinecraftVersion } from '../data/versions';
import { InstanceIconSelect } from './InstanceIcon';

type Props = {
  open: boolean;
  mayCreate: () => boolean;
  preferredInstance?: Instance;
  onDismiss: () => void;
  onCreated: (instance: Instance) => void;
};

const loaderOrder: Loader[] = ['vanilla', 'fabric', 'forge', 'neoforge'];
const fieldStyle = 'interactive-transition w-full rounded-md border border-ink/10 bg-ink/5 px-3 py-2.5 text-sm text-primary hover:border-ink/20 [&_option]:bg-panel';

export function CreateInstanceModal({ open, ...props }: Props) {
  return createPortal(
    <AnimatePresence>
      {open && <InstanceDialog key="create-instance" {...props} />}
    </AnimatePresence>,
    document.body,
  );
}

function InstanceDialog({ preferredInstance, mayCreate, onDismiss, onCreated }: Omit<Props, 'open'>) {
  const dialog = useRef<HTMLDialogElement>(null);
  const submitting = useRef(false);
  const reduceMotion = useReducedMotion() ?? false;
  const [name, setName] = useState('');
  const [icon, setIcon] = useState<InstanceIcon>('default');
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [version, setVersion] = useState('');
  const [loader, setLoader] = useState<Loader>('vanilla');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const compatible = versions.find(({ id }) => id === version)?.loaders ?? [];

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  useEffect(() => {
    let active = true;
    void invoke<MinecraftVersion[]>('get_available_versions').then((entries) => {
      if (!active) return;
      setVersions(entries);
      const initial = entries.find(({ id }) => id === preferredInstance?.version)
        ?? entries.find(({ id }) => id === '1.21.1') ?? entries[0];
      if (!initial) {
        setError('No Minecraft releases are available.');
        return;
      }
      setVersion(initial.id);
      if (preferredInstance && initial.loaders.includes(preferredInstance.loader)) {
        setLoader(preferredInstance.loader);
      } else {
        setLoader(initial.loaders.includes('fabric') ? 'fabric' : 'vanilla');
      }
    }).catch((failure) => {
      if (active) setError(typeof failure === 'string' ? failure : 'Could not load Minecraft releases.');
    });
    return () => { active = false; };
  }, [preferredInstance?.loader, preferredInstance?.version]);

  function changeVersion(next: string) {
    setVersion(next);
    if (!versions.find(({ id }) => id === next)?.loaders.includes(loader)) setLoader('vanilla');
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || !compatible.includes(loader)) return;
    if (!mayCreate()) {
      onDismiss();
      return;
    }
    submitting.current = true;
    setBusy(true);
    setError('');
    try {
      onCreated(await invoke<Instance>('create_instance', { name, version, loader, icon, fastRenderer: loadSettings().fastRenderer }));
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : 'Could not create the Minecraft instance.');
      submitting.current = false;
      setBusy(false);
    }
  }

  return (
    <motion.dialog
      ref={dialog}
      aria-labelledby="create-instance-heading"
      onCancel={(event) => {
        event.preventDefault();
        if (!submitting.current) onDismiss();
      }}
      initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: reduceMotion ? 0 : 6 }}
      transition={{ duration: 0.2, ease: 'easeOut' }}
      className="bg-glass m-auto max-h-[calc(100vh-2rem)] w-11/12 max-w-[460px] overflow-y-auto rounded-panel p-6 text-primary shadow-overlay backdrop:bg-window/75"
    >
      <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <h2 id="create-instance-heading" className="mb-1 text-2xl">Create Instance</h2>
        <label className="grid gap-1.5 text-sm font-semibold" htmlFor="instance-name">
          Name
          <input id="instance-name" className={fieldStyle} placeholder="Leave blank for default" value={name} disabled={busy} onChange={(event) => setName(event.target.value)} />
        </label>
        <label className="grid gap-1.5 text-sm font-semibold" htmlFor="instance-game-version">
          Game Version
          <select id="instance-game-version" className={fieldStyle} value={version} disabled={busy || !version} onChange={(event) => changeVersion(event.target.value)}>
            {!version && <option value="">{error ? 'Unavailable' : 'Loading releases…'}</option>}
            {versions.map(({ id }) => <option key={id} value={id}>{id}</option>)}
          </select>
        </label>
        <label className="grid gap-1.5 text-sm font-semibold" htmlFor="instance-mod-loader">
          Mod Loader
          <select id="instance-mod-loader" className={fieldStyle} value={loader} disabled={busy || !version} onChange={(event) => setLoader(event.target.value as Loader)}>
            {loaderOrder.map((id) => <option key={id} value={id} disabled={!compatible.includes(id)}>{loaderLabels[id]}</option>)}
          </select>
        </label>
        <InstanceIconSelect icon={icon} onChange={setIcon} disabled={busy} />
        {error && <p role="alert" className="text-sm text-danger">{error}</p>}
        <div className="mt-2 flex justify-end gap-3">
          <button type="button" disabled={busy} onClick={onDismiss} className="interactive-transition rounded-md border border-ink/10 bg-ink/5 px-4 py-2 text-sm font-semibold enabled:hover:border-ink/20 enabled:hover:bg-ink/10 disabled:opacity-50">Cancel</button>
          <button type="submit" disabled={busy || !compatible.includes(loader)} className="interactive-transition rounded-md border border-accent-emerald/30 bg-accent-emerald/15 px-4 py-2 text-sm font-semibold text-accent-emerald enabled:hover:border-accent-emerald/60 enabled:hover:bg-accent-emerald/25 disabled:opacity-50">{busy ? 'Creating…' : 'Create Instance'}</button>
        </div>
      </form>
    </motion.dialog>
  );
}
