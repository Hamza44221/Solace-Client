import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';
import type { AccountSession } from '../data/account';
import { readSelectedInstance, saveSelectedInstance } from '../data/instances';
import type { Instance, InstanceIcon } from '../data/instances';
import { loadSettings } from '../data/settings';
import { isCatalogVersion } from '../data/versions';

export type LaunchProgress = {
  phase: 'idle' | 'launching' | 'running' | 'error';
  message: string;
  code?: 'MULTIPLE_INSTANCES';
  instanceId?: string;
  playtimeSeconds?: number | null;
  crashStartedAt?: number | null;
};

export function useGameLaunch(account: AccountSession | null, getAuthorizedSession: (uuid: string) => Promise<AccountSession>, onPlayingChange: (instance?: Pick<Instance, 'name' | 'version'>) => void, onSignIn: (message: string) => void) {
  const [progress, setProgress] = useState<LaunchProgress>({ phase: 'idle', message: '' });
  const [instances, setInstances] = useState<Instance[] | null>(null);
  const [selectedId, setSelectedId] = useState(() => readSelectedInstance() ?? '');
  const [lastPlayedId, setLastPlayedId] = useState<string | null>();
  const [instanceError, setInstanceError] = useState('');
  const [logsOpen, setLogsOpen] = useState(false);
  const [logText, setLogText] = useState('');
  const [launchWarning, setLaunchWarning] = useState('');
  const selectedInstance = instances?.find(({ id }) => id === selectedId) ?? instances?.[0];
  const lastPlayedInstance = instances?.find(({ id }) => id === lastPlayedId);
  const busy = useRef(false);
  const refresh = useRef(0);
  const ready = useRef<Promise<boolean> | null>(null);
  const captureLogs = useRef(false);

  function dismissLogs() {
    captureLogs.current = false;
    setLogsOpen(false);
  }

  useEffect(() => {
    if (!isTauri()) {
      setInstanceError('Open the Solace desktop app to manage Minecraft instances.');
      return;
    }

    let active = true;
    void invoke<Instance[]>('get_instances').then((entries) => {
      if (!active) return;
      setInstances(entries);
    }).catch((error) => {
      if (active) setInstanceError(typeof error === 'string' ? error : 'Could not load Minecraft instances.');
    });
    void invoke<string | null>('get_last_played_instance').then((id) => {
      if (active) setLastPlayedId((current) => current === undefined ? id : current);
    }).catch(() => {
      if (active) setLastPlayedId((current) => current === undefined ? null : current);
    });

    const subscription = listen<LaunchProgress>('launch-progress', ({ payload }) => {
      if (!active) return;
      busy.current = payload.phase === 'launching' || payload.phase === 'running';
      if (!busy.current) onPlayingChange();
      const { instanceId, playtimeSeconds } = payload;
      if (instanceId && typeof playtimeSeconds === 'number') {
        setInstances((current) => current?.map((instance) => instance.id === instanceId
          ? { ...instance, playtimeSeconds } : instance) ?? null);
      }
      if (captureLogs.current && payload.message) {
        setLogText((current) => (current + payload.message + '\n').slice(-32_000));
      }
      setProgress(payload);
    });
    const logs = listen<string>('launch-log', ({ payload }) => {
      if (active && captureLogs.current) setLogText((current) => (current + payload).slice(-32_000));
    });
    const logCleanup = logs.catch(() => undefined);
    const warnings = listen<string>('launch-warning', ({ payload }) => {
      if (active) setLaunchWarning(payload);
    });
    const warningCleanup = warnings.catch(() => undefined);
    ready.current = Promise.all([subscription, warnings]).then(() => true, () => false);
    return () => {
      active = false;
      ready.current = null;
      void subscription.then((unlisten) => unlisten(), () => {});
      void logCleanup.then((unlisten) => unlisten?.());
      void warningCleanup.then((unlisten) => unlisten?.());
    };
  }, [onPlayingChange]);

  useEffect(() => {
    if (!instances) return;
    const activeId = selectedInstance?.id ?? '';
    if (activeId !== selectedId) setSelectedId(activeId);
    saveSelectedInstance(activeId);
  }, [instances, selectedId, selectedInstance?.id]);

  function selectInstance(id: string) {
    if (busy.current || !instances?.some((instance) => instance.id === id)) return;
    setSelectedId(id);
    setProgress({ phase: 'idle', message: '' });
  }

  async function instanceCreated(instance: Instance) {
    const request = ++refresh.current;
    setInstances((current) => [...(current ?? []).filter(({ id }) => id !== instance.id), instance]);
    setSelectedId(instance.id);
    setProgress({ phase: 'idle', message: '' });
    try {
      const entries = await invoke<Instance[]>('get_instances');
      if (request === refresh.current) {
        setInstances(entries);
        setInstanceError('');
      }
    } catch {
      if (request === refresh.current) setInstanceError('The instance was created, but the list could not be refreshed.');
    }
  }

  async function updateInstance(id: string, newName: string, icon: InstanceIcon, javaPath: string) {
    const updated = await invoke<Instance>('update_instance', { id, newName, icon, javaPath });
    refresh.current++;
    setInstances((current) => current?.map((instance) => instance.id === id ? updated : instance) ?? null);
    setInstanceError('');
  }

  async function duplicateInstance(id: string) {
    const copy = await invoke<Instance>('duplicate_instance', { id });
    await instanceCreated(copy);
    return copy;
  }

  async function deleteInstance(id: string) {
    const warning = await invoke<string | null>('delete_instance', { id });
    refresh.current++;
    setInstances((current) => current?.filter((instance) => instance.id !== id) ?? null);
    setLastPlayedId((current) => current === id ? null : current);
    setInstanceError('');
    if (selectedInstance?.id === id) setProgress({ phase: 'idle', message: '' });
    return warning;
  }

  async function launch(instanceId = selectedInstance?.id, serverAddress?: string) {
    if (!account) {
      onSignIn('Sign in with Microsoft to play.');
      return;
    }
    const instance = instances?.find(({ id }) => id === instanceId);
    if (busy.current || !instance) return;
    if (!isCatalogVersion(instance.version)) {
      setProgress({ phase: 'error', message: 'Choose a Minecraft 1.14 or newer instance to play.' });
      return;
    }

    busy.current = true;
    setLaunchWarning('');
    setSelectedId(instance.id);
    onPlayingChange(instance);
    setProgress({ phase: 'launching', message: 'Preparing to launch…' });
    try {
      const {
        ramAllocation: ramGb, closeLauncherOnLaunch: closeOnLaunch, javaPath, javaMode, jvmArgs,
        minimizeOnLaunch, fullscreenOnLaunch, showGameLogOnLaunch, windowResolution, vSync, showFpsOnStartup, defaultServerIp,
        hudScale, hudVisible, hudScaleRevision, hudVisibilityRevision, boostFps, fastRenderer,
      } = loadSettings();
      captureLogs.current = showGameLogOnLaunch;
      setLogsOpen(showGameLogOnLaunch);
      setLogText(showGameLogOnLaunch ? 'Preparing to launch…\n' : '');
      if (!(await ready.current)) throw new Error('Could not connect to the launcher. Restart Solace and try again.');
      const { token, uuid, username } = await getAuthorizedSession(account.uuid);
      await invoke('launch_game', {
        token, uuid, username, instanceId: instance.id, ramGb, closeOnLaunch, javaPath, javaMode, jvmArgs, minimizeOnLaunch, fullscreenOnLaunch, showGameLogOnLaunch,
        gamePreferences: {
          resolution: windowResolution === 'default' ? null : windowResolution.split('x').map(Number),
          vSync, showFpsOnStartup, defaultServerIp: serverAddress ?? defaultServerIp,
          lowEndPreset: boostFps, fastRenderer,
          hudScale, hudVisible, hudScaleRevision, hudVisibilityRevision,
        },
      });
      setLastPlayedId(instance.id);
    } catch (error) {
      busy.current = false;
      onPlayingChange();
      const message = typeof error === 'string' ? error : error instanceof Error ? error.message : 'Could not launch Minecraft.';
      if (captureLogs.current) setLogText((current) => (current + message + '\n').slice(-32_000));
      setProgress(message === 'MULTIPLE_INSTANCES'
        ? { phase: 'error', code: message, message: 'Close the running Java app before launching Minecraft.' }
        : { phase: 'error', message });
    }
  }

  return {
    instances, selectedInstance, lastPlayedInstance, instanceError, selectInstance, instanceCreated,
    updateInstance, duplicateInstance, deleteInstance, progress, launch, signedIn: account !== null,
    logText, logsOpen, dismissLogs, launchWarning, dismissLaunchWarning: () => setLaunchWarning(''),
  };
}

export type GameLaunch = ReturnType<typeof useGameLaunch>;

