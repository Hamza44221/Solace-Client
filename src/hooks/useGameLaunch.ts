import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';
import type { AccountSession } from '../data/account';
import { readSelectedInstance, saveSelectedInstance } from '../data/instances';
import type { Instance, InstanceIcon } from '../data/instances';
import { loadSettings, saveSettings, type Preferences } from '../data/settings';
import { isCatalogVersion } from '../data/versions';

export type LaunchProgress = {
  phase: 'idle' | 'launching' | 'running' | 'error';
  message: string;
  instanceId?: string;
  playtimeSeconds?: number | null;
  crashStartedAt?: number | null;
  log?: string;
};

type JavaFailureCode = 'AUTO_JAVA_FAILED' | 'JAVA_PATH_FAILED';
type LaunchRequest = { instanceId: string; serverAddress?: string };
type LaunchError = LaunchRequest & { message: string; code?: JavaFailureCode; log?: string };
type LaunchOutput = { instanceId: string; text: string };
const idleProgress: LaunchProgress = { phase: 'idle', message: '' };

export function useGameLaunch(account: AccountSession | null, getAuthorizedSession: (uuid: string) => Promise<AccountSession>, onSignIn: (message: string) => void, onPreferencesChange: (settings: Preferences) => void) {
  const [progressByInstance, setProgressByInstance] = useState<Record<string, LaunchProgress>>({});
  const [instances, setInstances] = useState<Instance[] | null>(null);
  const [selectedId, setSelectedId] = useState(() => readSelectedInstance() ?? '');
  const [lastPlayedId, setLastPlayedId] = useState<string | null>();
  const [instanceError, setInstanceError] = useState('');
  const [logInstanceId, setLogInstanceId] = useState<string>();
  const [noticeInstanceId, setNoticeInstanceId] = useState<string>();
  const [logs, setLogs] = useState<Record<string, string>>({});
  const [warnings, setWarnings] = useState<Record<string, string>>({});
  const [errors, setErrors] = useState<LaunchError[]>([]);
  const selectedInstance = instances?.find(({ id }) => id === selectedId) ?? instances?.[0];
  const lastPlayedInstance = instances?.find(({ id }) => id === lastPlayedId);
  const busy = useRef(new Set<string>());
  const refresh = useRef(0);
  const ready = useRef<Promise<boolean> | null>(null);
  const launchError = errors[0];
  const feedbackId = logInstanceId ?? noticeInstanceId;

  function instanceProgress(id?: string) {
    return (id && progressByInstance[id]) || idleProgress;
  }

  function appendLog(id: string, text: string) {
    setLogs(current => ({ ...current, [id]: ((current[id] ?? '') + text).slice(-32_000) }));
  }

  function recordProgress(id: string, payload: LaunchProgress) {
    setProgressByInstance(current => ({ ...current, [id]: { ...payload, instanceId: id } }));
  }

  function dismissLogs() {
    setLogInstanceId(undefined);
  }

  useEffect(() => {
    if (!isTauri()) {
      setInstanceError('Open the Solace desktop app to manage Minecraft instances.');
      return;
    }

    let active = true;
    const observed = new Set<string>();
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
      const { instanceId, playtimeSeconds } = payload;
      if (!active || !instanceId) return;
      observed.add(instanceId);
      if (payload.phase === 'launching' || payload.phase === 'running') busy.current.add(instanceId);
      else busy.current.delete(instanceId);
      if (typeof playtimeSeconds === 'number') {
        setInstances((current) => current?.map((instance) => instance.id === instanceId
          ? { ...instance, playtimeSeconds } : instance) ?? null);
      }
      if (payload.message) appendLog(instanceId, payload.message + '\n');
      recordProgress(instanceId, payload);
      if (payload.phase === 'error') {
        setNoticeInstanceId(instanceId);
        setErrors(current => [...current, { instanceId, message: payload.message, log: payload.log }]);
      }
    });
    const logSubscription = listen<LaunchOutput>('launch-log', ({ payload }) => {
      if (active) appendLog(payload.instanceId, payload.text);
    });
    const warningSubscription = listen<LaunchOutput>('launch-warning', ({ payload }) => {
      if (!active) return;
      setWarnings(current => ({ ...current, [payload.instanceId]: payload.text }));
      setNoticeInstanceId(payload.instanceId);
    });
    const subscriptions = [subscription, logSubscription, warningSubscription];
    ready.current = Promise.all(subscriptions).then(() => true, () => false);
    void ready.current.then(async connected => {
      if (!connected) return;
      try {
        const sessions = await invoke<{ instanceId: string; phase: 'launching' | 'running' }[]>('get_active_launches');
        if (!active) return;
        for (const { instanceId, phase } of sessions) {
          if (observed.has(instanceId) || busy.current.has(instanceId)) continue;
          busy.current.add(instanceId);
          recordProgress(instanceId, { phase, message: '' });
        }
      } catch {
        // Launch events still provide live progress if the initial snapshot is unavailable.
      }
    });
    return () => {
      active = false;
      ready.current = null;
      for (const item of subscriptions) void item.then(unlisten => unlisten(), () => {});
    };
  }, []);

  useEffect(() => {
    if (!instances) return;
    const activeId = selectedInstance?.id ?? '';
    if (activeId !== selectedId) setSelectedId(activeId);
    saveSelectedInstance(activeId);
  }, [instances, selectedId, selectedInstance?.id]);

  function selectInstance(id: string) {
    if (!instances?.some((instance) => instance.id === id)) return;
    setSelectedId(id);
  }

  async function instanceCreated(instance: Instance) {
    const request = ++refresh.current;
    setInstances((current) => [...(current ?? []).filter(({ id }) => id !== instance.id), instance]);
    setSelectedId(instance.id);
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
    if (logInstanceId === id) dismissLogs();
    if (noticeInstanceId === id) setNoticeInstanceId(undefined);
    return warning;
  }

  async function launch(instanceId = selectedInstance?.id, serverAddress?: string, useGlobalJava = false) {
    if (!account) {
      onSignIn('Sign in with Microsoft to play.');
      return;
    }
    const instance = instances?.find(({ id }) => id === instanceId);
    if (!instance || busy.current.has(instance.id)) return;
    if (!isCatalogVersion(instance.version)) {
      const message = 'Choose a Minecraft 1.14 or newer instance to play.';
      recordProgress(instance.id, { phase: 'error', message });
      setErrors(current => [...current, { instanceId: instance.id, message }]);
      return;
    }

    busy.current.add(instance.id);
    const request = { instanceId: instance.id, serverAddress };
    setErrors(current => current.filter(error => error.instanceId !== instance.id));
    setWarnings(current => ({ ...current, [instance.id]: '' }));
    setSelectedId(instance.id);
    recordProgress(instance.id, { phase: 'launching', message: 'Preparing to launch…' });
    try {
      const {
        ramAllocation: ramGb, closeLauncherOnLaunch: closeOnLaunch, javaPath, javaMode, jvmArgs,
        minimizeOnLaunch, fullscreenOnLaunch, showGameLogOnLaunch, windowResolution, vSync, showFpsOnStartup, defaultServerIp,
        hudScale, hudVisible, hudScaleRevision, hudVisibilityRevision, boostFps, fastRenderer,
      } = loadSettings();
      if (showGameLogOnLaunch) setLogInstanceId(instance.id);
      setLogs(current => ({ ...current, [instance.id]: 'Preparing to launch…\n' }));
      if (!(await ready.current)) throw new Error('Could not connect to the launcher. Restart Solace and try again.');
      const { token, uuid, username } = await getAuthorizedSession(account.uuid);
      await invoke('launch_game', {
        token, uuid, username, instanceId: instance.id, ramGb, closeOnLaunch, javaPath, javaMode, useGlobalJava, jvmArgs, minimizeOnLaunch, fullscreenOnLaunch, showGameLogOnLaunch,
        gamePreferences: {
          resolution: windowResolution === 'default' ? null : windowResolution.split('x').map(Number),
          vSync, showFpsOnStartup, defaultServerIp: serverAddress ?? defaultServerIp,
          lowEndPreset: boostFps, fastRenderer,
          hudScale, hudVisible, hudScaleRevision, hudVisibilityRevision,
        },
      });
      setLastPlayedId(instance.id);
    } catch (error) {
      busy.current.delete(instance.id);
      const failure = error && typeof error === 'object' ? error as { message?: string; code?: string } : null;
      const message = typeof error === 'string' ? error : failure?.message ?? 'Could not launch Minecraft.';
      const code = failure?.code === 'AUTO_JAVA_FAILED' || failure?.code === 'JAVA_PATH_FAILED' ? failure.code : undefined;
      appendLog(instance.id, message + '\n');
      recordProgress(instance.id, { phase: 'error', message });
      setNoticeInstanceId(instance.id);
      setErrors(current => [...current, { ...request, message, code }]);
    }
  }

  async function retryLaunch() {
    if (launchError) await launch(launchError.instanceId, launchError.serverAddress);
  }

  async function launchWithJava(javaPath: string) {
    if (!launchError) return;
    const next = { ...loadSettings(), javaPath, javaMode: 'manual' as const };
    saveSettings(next);
    onPreferencesChange(next);
    await launch(launchError.instanceId, launchError.serverAddress, true);
  }

  return {
    launchError, dismissLaunchError: () => setErrors(current => current.slice(1)), retryLaunch, launchWithJava,
    instances, selectedInstance, lastPlayedInstance, instanceError, selectInstance, instanceCreated,
    updateInstance, duplicateInstance, deleteInstance, progress: instanceProgress(selectedInstance?.id),
    instanceProgress, launch, signedIn: account !== null,
    logText: (feedbackId && logs[feedbackId]) || '', logInstanceId, dismissLogs, openLogs: setLogInstanceId,
    logInstances: instances?.filter(instance => Boolean(logs[instance.id])) ?? [],
    feedbackProgress: instanceProgress(feedbackId),
    launchErrorLog: launchError && logs[launchError.instanceId],
    launchWarning: feedbackId && warnings[feedbackId],
    dismissLaunchWarning: () => feedbackId && setWarnings(current => ({ ...current, [feedbackId]: '' })),
  };
}

export type GameLaunch = ReturnType<typeof useGameLaunch>;

