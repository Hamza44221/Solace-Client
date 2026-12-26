import { invoke } from '@tauri-apps/api/core';
import { readStoredValue, removeStoredValue, type SolaceStorageKey } from './storage';

const legacySessionKey = 'solace.accountSession';
const accountsKey = 'solace.accounts';
const activeKey = 'solace.activeAccount';
const sessionsKey = 'solace.accountSessions';

export type UploadedSkinPreview = {
  image: string;
  avatar?: string;
  previousUrl?: string;
  previousModel?: 'slim' | 'default';
};
export type AccountProfile = {
  uuid: string;
  username: string;
  email?: string;
  skinUrl?: string;
  skinModel?: 'slim' | 'default';
  avatarUpdatedAt?: number;
  uploadedSkin?: UploadedSkinPreview;
};
export type AccountSession = AccountProfile & { token: string; expiresAt?: number };
export type AccountSkin = Pick<AccountProfile, 'skinUrl' | 'skinModel' | 'avatarUpdatedAt' | 'uploadedSkin'>;
export type SavedAccount = Pick<AccountProfile, 'uuid' | 'username' | 'skinUrl'> & { lastUsed: number };

export function accountId(uuid: string) {
  return uuid.replaceAll('-', '').toLowerCase();
}

function readStorage(key: SolaceStorageKey): unknown {
  try {
    return JSON.parse(readStoredValue(key) ?? 'null');
  } catch {
    return null;
  }
}

function readProfile(value: unknown) {
  if (typeof value !== 'object' || value === null) return;
  const { uuid, username, skinUrl } = value as Partial<AccountProfile>;
  if (typeof uuid !== 'string' || !uuid.trim() || typeof username !== 'string' || !username.trim()) return;
  return { uuid, username, skinUrl: typeof skinUrl === 'string' ? skinUrl : undefined };
}

export function readSavedAccounts(): SavedAccount[] {
  const entries = readStorage(accountsKey);
  if (!Array.isArray(entries)) return [];
  const accounts = new Map<string, SavedAccount>();
  for (const entry of entries) {
    const profile = readProfile(entry);
    if (!profile) continue;
    const lastUsed = typeof entry.lastUsed === 'number' && Number.isFinite(entry.lastUsed) ? entry.lastUsed : 0;
    const id = accountId(profile.uuid);
    if ((accounts.get(id)?.lastUsed ?? -Infinity) < lastUsed) accounts.set(id, { ...profile, lastUsed });
  }
  return [...accounts.values()];
}

function readSession(value: unknown): AccountSession | undefined {
  const profile = readProfile(value);
  if (!profile) return;
  const account = value as Partial<AccountSession>;
  if (typeof account.token !== 'string' || !account.token.trim()) return;
  return {
    ...profile,
    token: account.token,
    expiresAt: typeof account.expiresAt === 'number' && Number.isFinite(account.expiresAt) ? account.expiresAt : undefined,
    email: typeof account.email === 'string' ? account.email : undefined,
    skinModel: account.skinModel === 'slim' || account.skinModel === 'default' ? account.skinModel : undefined,
    avatarUpdatedAt: typeof account.avatarUpdatedAt === 'number' ? account.avatarUpdatedAt : undefined,
    uploadedSkin: readUploadedSkin(account.uploadedSkin),
  };
}

function readUploadedSkin(preview?: UploadedSkinPreview): UploadedSkinPreview | undefined {
  const image = (value?: string) => typeof value === 'string' && value.length <= 64 * 1024
    && /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(value) ? value : undefined;
  const skin = image(preview?.image);
  if (!skin) return;
  return {
    image: skin,
    avatar: image(preview?.avatar),
    previousUrl: typeof preview?.previousUrl === 'string' ? preview.previousUrl : undefined,
    previousModel: preview?.previousModel === 'slim' || preview?.previousModel === 'default' ? preview.previousModel : undefined,
  };
}

function readSessions() {
  const stored = readStorage(sessionsKey);
  return Array.isArray(stored) ? stored.map(readSession).filter((session) => session !== undefined) : [];
}

export function sessionNeedsRefresh(session: AccountSession) {
  const early = Date.now() + 60_000;
  if (session.expiresAt !== undefined) return session.expiresAt <= early;
  const body = session.token.split('.')[1];
  if (!body) return true;
  try {
    const expiry: unknown = JSON.parse(atob(body.replaceAll('-', '+').replaceAll('_', '/'))).exp;
    return typeof expiry !== 'number' || expiry * 1000 <= early;
  } catch {
    return true;
  }
}

export function readSavedSession(uuid: string): AccountSession | null {
  const id = accountId(uuid);
  if (!readSavedAccounts().some((entry) => accountId(entry.uuid) === id)) return null;
  return readSessions().find((entry) => accountId(entry.uuid) === id) ?? null;
}

export function readSavedAccount(): AccountSession | null {
  const active = readProfile(readStorage(activeKey));
  if (!active) {
    return readSession(readStorage(legacySessionKey)) ?? null;
  }
  return readSessions().find((entry) => accountId(entry.uuid) === accountId(active.uuid)) ?? { ...active, token: '' };
}

function writeList(key: string, entries: unknown[]) {
  localStorage.setItem(key, JSON.stringify(entries));
}

export function saveAccount(account: AccountSession, touch = false) {
  const accounts = readSavedAccounts();
  const id = accountId(account.uuid);
  const index = accounts.findIndex(({ uuid }) => accountId(uuid) === id);
  const profile: SavedAccount = {
    uuid: account.uuid, username: account.username, skinUrl: account.skinUrl,
    lastUsed: touch ? Date.now() : accounts[index]?.lastUsed ?? Date.now(),
  };
  if (index < 0) accounts.push(profile);
  else accounts[index] = profile;
  const session = { ...account, uploadedSkin: readUploadedSkin(account.uploadedSkin) };
  writeList(sessionsKey, [...readSessions().filter(({ uuid }) => accountId(uuid) !== id), session]);
  writeList(accountsKey, accounts);
  localStorage.setItem(activeKey, JSON.stringify(profile));
  removeStoredValue(legacySessionKey);
}

export function deactivateAccount() {
  removeStoredValue(legacySessionKey);
  removeStoredValue(activeKey);
}

export function clearAccount(uuid: string) {
  writeList(accountsKey, readSavedAccounts().filter((entry) => accountId(entry.uuid) !== accountId(uuid)));
  clearSavedSession(uuid);
}

export function clearSavedSession(uuid: string) {
  const active = readSavedAccount();
  if (active && accountId(active.uuid) === accountId(uuid)) deactivateAccount();
  writeList(sessionsKey, readSessions().filter((entry) => accountId(entry.uuid) !== accountId(uuid)));
}

export function clearAllAccounts() {
  deactivateAccount();
  removeStoredValue(accountsKey);
  removeStoredValue(sessionsKey);
}

type SessionRestore = { status: 'ready'; session: AccountSession } | { status: 'needsSignIn' } | { status: 'rejected' };
const restoring = new Map<string, { token: string; request: Promise<SessionRestore> }>();

export function restoreAccountSession(uuid: string, token = '') {
  const id = accountId(uuid);
  const pending = restoring.get(id);
  if (pending?.token === token) return pending.request;
  const request = invoke<SessionRestore>('restore_minecraft_session', { uuid, token }).finally(() => {
    if (restoring.get(id)?.request === request) restoring.delete(id);
  });
  restoring.set(id, { token, request });
  return request;
}

export function mergeRestoredSession(previous: AccountSession, fresh: AccountSession): AccountSession {
  return {
    ...previous,
    ...fresh,
    expiresAt: fresh.expiresAt ?? (fresh.token === previous.token ? previous.expiresAt : undefined),
    ...(previous.uploadedSkin && { skinUrl: previous.skinUrl, skinModel: previous.skinModel }),
  };
}
