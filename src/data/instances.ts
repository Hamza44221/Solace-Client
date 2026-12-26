import { readStoredValue, removeStoredValue } from './storage';
import type { Loader } from './versions';

export const instanceIcons = ['default', 'grass', 'diamond', 'sword', 'creeper'] as const;
export type InstanceIcon = (typeof instanceIcons)[number];

export type Instance = {
  id: string;
  name: string;
  version: string;
  loader: Loader;
  icon?: InstanceIcon;
  playtimeSeconds?: number;
  javaPath?: string;
};

export function formatPlaytime(seconds = 0) {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  return `Played ${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

const selectionKey = 'solace.selectedInstance';

export function readSelectedInstance() {
  try {
    return readStoredValue(selectionKey);
  } catch {
    return null;
  }
}

export function saveSelectedInstance(id: string) {
  try {
    if (id) window.localStorage.setItem(selectionKey, id);
    else removeStoredValue(selectionKey);
  } catch {
    // The selected instance is still available in the current window.
  }
}
