export type SolaceStorageKey = `solace.${string}`;

function legacyStorageKey(key: SolaceStorageKey) {
  return 'astra.' + key.slice('solace.'.length);
}

export function readStoredValue(key: SolaceStorageKey): string | null {
  const storage = window.localStorage;
  const current = storage.getItem(key);
  if (current !== null) return current;

  const legacyKey = legacyStorageKey(key);
  const legacyValue = storage.getItem(legacyKey);
  if (legacyValue !== null) {
    try {
      storage.setItem(key, legacyValue);
      storage.removeItem(legacyKey);
    } catch {
      // A failed write must leave the old value available for another attempt.
    }
  }
  return legacyValue;
}

export function removeStoredValue(key: SolaceStorageKey) {
  const storage = window.localStorage;
  storage.removeItem(legacyStorageKey(key));
  storage.removeItem(key);
}
