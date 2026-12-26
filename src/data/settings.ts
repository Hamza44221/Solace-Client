import type { JavaMode } from './java';
import { readStoredValue } from './storage';

const storageKey = 'solace.settings';
const ramKey = 'solace.ram';
const closeOnLaunchKey = 'solace.closeOnLaunch';

export const minRam = 2;
export const maxRam = 16;
export const windowResolutions = [
  { value: 'default', label: 'Game default' },
  { value: '1280x720', label: '1280 × 720' },
  { value: '1600x900', label: '1600 × 900' },
  { value: '1920x1080', label: '1920 × 1080' },
] as const;

type WindowResolution = typeof windowResolutions[number]['value'];
export const hudScales = [
  { value: 'small', label: 'Small' }, { value: 'normal', label: 'Normal' }, { value: 'large', label: 'Large' },
] as const;
type HudScale = typeof hudScales[number]['value'];
export function isHudScale(value: string): value is HudScale {
  return hudScales.some(option => option.value === value);
}

export function isWindowResolution(value: unknown): value is WindowResolution {
  return windowResolutions.some((option) => option.value === value);
}

export type Preferences = {
  interfaceSounds: boolean;
  ramAllocation: number;
  closeLauncherOnLaunch: boolean;
  boostFps: boolean;
  fastRenderer: boolean;
  javaPath: string;
  javaMode: JavaMode;
  hudScale: HudScale;
  hudVisible: boolean;
  hudScaleRevision: number;
  hudVisibilityRevision: number;
  jvmArgs: string;
  minimizeOnLaunch: boolean;
  fullscreenOnLaunch: boolean;
  showGameLogOnLaunch: boolean;
  showEmailAddress: boolean;
  windowResolution: WindowResolution;
  vSync?: boolean;
  uiScale: number;
  showSolaceLogo: boolean;
  compactMode: boolean;
  discordRichPresence: boolean;
  showFpsOnStartup: boolean;
  defaultServerIp: string;
  minimizeToTrayOnClose: boolean;
  autoCheckForUpdates: boolean;
};

const defaults: Preferences = {
  interfaceSounds: true,
  ramAllocation: 4,
  closeLauncherOnLaunch: false,
  boostFps: false,
  fastRenderer: false,
  javaPath: '',
  javaMode: 'automatic',
  hudScale: 'normal',
  hudVisible: true,
  hudScaleRevision: 0,
  hudVisibilityRevision: 0,
  jvmArgs: '-XX:+UseG1GC',
  minimizeOnLaunch: false,
  fullscreenOnLaunch: false,
  showGameLogOnLaunch: false,
  showEmailAddress: false,
  windowResolution: 'default',
  uiScale: 100,
  showSolaceLogo: true,
  compactMode: false,
  discordRichPresence: true,
  showFpsOnStartup: true,
  defaultServerIp: '',
  minimizeToTrayOnClose: false,
  autoCheckForUpdates: true,
};

function isInRange(value: unknown, min: number, max: number): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max;
}

export function loadSettings(): Preferences {
  let ram: number | undefined;
  let closeOnLaunch: string | null = null;
  let saved: Partial<Preferences> | null = null;
  try {
    const rawRam = readStoredValue(ramKey);
    ram = rawRam === null ? undefined : Number(rawRam);
    closeOnLaunch = readStoredValue(closeOnLaunchKey);
    saved = JSON.parse(readStoredValue(storageKey) ?? 'null');
  } catch {
    // The launch keys can still be used if the older settings record cannot be read.
  }

  const legacyRam = saved?.ramAllocation;
  const legacyClose = saved?.closeLauncherOnLaunch;
  return {
    interfaceSounds: typeof saved?.interfaceSounds === 'boolean' ? saved.interfaceSounds : defaults.interfaceSounds,
    boostFps: typeof saved?.boostFps === 'boolean' ? saved.boostFps : defaults.boostFps,
    fastRenderer: saved?.fastRenderer === true,
    javaPath: typeof saved?.javaPath === 'string' ? saved.javaPath : defaults.javaPath,
    javaMode: saved?.javaMode === 'manual' || (saved?.javaMode == null && typeof saved?.javaPath === 'string' && saved.javaPath.trim()) ? 'manual' : 'automatic',
    hudScale: typeof saved?.hudScale === 'string' && isHudScale(saved.hudScale) ? saved.hudScale : defaults.hudScale,
    hudVisible: typeof saved?.hudVisible === 'boolean' ? saved.hudVisible : defaults.hudVisible,
    hudScaleRevision: isInRange(saved?.hudScaleRevision, 0, Number.MAX_SAFE_INTEGER) ? saved.hudScaleRevision : 0,
    hudVisibilityRevision: isInRange(saved?.hudVisibilityRevision, 0, Number.MAX_SAFE_INTEGER) ? saved.hudVisibilityRevision : 0,
    jvmArgs: typeof saved?.jvmArgs === 'string' ? saved.jvmArgs : defaults.jvmArgs,
    minimizeOnLaunch: typeof saved?.minimizeOnLaunch === 'boolean' ? saved.minimizeOnLaunch : defaults.minimizeOnLaunch,
    fullscreenOnLaunch: typeof saved?.fullscreenOnLaunch === 'boolean' ? saved.fullscreenOnLaunch : defaults.fullscreenOnLaunch,
    showGameLogOnLaunch: typeof saved?.showGameLogOnLaunch === 'boolean' ? saved.showGameLogOnLaunch : defaults.showGameLogOnLaunch,
    showEmailAddress: saved?.showEmailAddress === true,
    windowResolution: isWindowResolution(saved?.windowResolution) ? saved.windowResolution : defaults.windowResolution,
    vSync: typeof saved?.vSync === 'boolean' ? saved.vSync : undefined,
    uiScale: isInRange(saved?.uiScale, 85, 115) ? saved.uiScale : defaults.uiScale,
    showSolaceLogo: typeof saved?.showSolaceLogo === 'boolean' ? saved.showSolaceLogo : defaults.showSolaceLogo,
    compactMode: saved?.compactMode === true,
    discordRichPresence: typeof saved?.discordRichPresence === 'boolean' ? saved.discordRichPresence : defaults.discordRichPresence,
    showFpsOnStartup: typeof saved?.showFpsOnStartup === 'boolean' ? saved.showFpsOnStartup : defaults.showFpsOnStartup,
    defaultServerIp: typeof saved?.defaultServerIp === 'string' ? saved.defaultServerIp : defaults.defaultServerIp,
    minimizeToTrayOnClose: saved?.minimizeToTrayOnClose === true,
    autoCheckForUpdates: typeof saved?.autoCheckForUpdates === 'boolean' ? saved.autoCheckForUpdates : defaults.autoCheckForUpdates,
    ramAllocation: isInRange(ram, minRam, maxRam) ? ram : isInRange(legacyRam, minRam, maxRam) ? legacyRam : defaults.ramAllocation,
    closeLauncherOnLaunch: closeOnLaunch === 'true' || closeOnLaunch === 'false'
      ? closeOnLaunch === 'true'
      : typeof legacyClose === 'boolean' ? legacyClose : defaults.closeLauncherOnLaunch,
  };
}

export function saveSettings(settings: Preferences) {
  const storage = window.localStorage;
  storage.setItem(ramKey, String(settings.ramAllocation));
  storage.setItem(closeOnLaunchKey, String(settings.closeLauncherOnLaunch));
  storage.setItem(storageKey, JSON.stringify(settings));
}
