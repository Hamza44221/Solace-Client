import { getVersion } from '@tauri-apps/api/app';
import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Update } from '@tauri-apps/plugin-updater';
import { AnimatePresence, MotionConfig } from 'framer-motion';
import { CheckCircle2 } from 'lucide-react';
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { matchPath, Navigate, Outlet, Route, Routes, useLocation, useNavigate } from 'react-router-dom';
import { Atmosphere } from './components/Atmosphere';
import { PageTransition } from './components/PageTransition';
import { BottomNav } from './components/BottomNav';
import { GameLaunchFeedback } from './components/GameLaunchFeedback';
import { Titlebar } from './components/Titlebar';
import { UpdateModal } from './components/UpdateModal';
import { accountId, clearAccount, clearAllAccounts, clearSavedSession, mergeRestoredSession, readSavedAccount, readSavedAccounts, restoreAccountSession, saveAccount, sessionNeedsRefresh } from './data/account';
import type { AccountProfile, AccountSession, AccountSkin, SavedAccount } from './data/account';
import type { Instance } from './data/instances';
import { NAV, navPath } from './data/nav';
import { formatReleaseVersion } from './data/release';
import { version as packageVersion } from '../package.json';
import { loadSettings } from './data/settings';
import type { Preferences } from './data/settings';
import { TokenPreview } from './dev/TokenPreview';
import { useGameLaunch } from './hooks/useGameLaunch';
import { useUpdater } from './hooks/useUpdater';
import type { UpdateStatus } from './hooks/useUpdater';
import { Home } from './screens/Home';
import { Login } from './screens/Login';
import type { LoginRequest } from './screens/Login';
import { Mods } from './screens/Mods';
import { Settings } from './screens/Settings';
import { UpdateScreen } from './screens/UpdateScreen';

const Cosmetics = lazy(() => import('./screens/Cosmetics'));
const Instances = lazy(() => import('./screens/Instances'));
const Servers = lazy(() => import('./screens/Servers'));
const Wardrobe = lazy(() => import('./screens/Wardrobe'));
const homePath = navPath(NAV[0].id);
const tokensPath = '/dev/tokens';
const discordClientId = import.meta.env.VITE_SOLACE_DISCORD_CLIENT_ID?.trim();

export function App() {
  const navigate = useNavigate();
  const [account, setAccount] = useState(readSavedAccount);
  const [savedAccounts, setSavedAccounts] = useState(() => readSavedAccounts());
  const [loginRequest, setLoginRequest] = useState<LoginRequest | null>(null);
  const [updateOpen, setUpdateOpen] = useState(false);
  const [showUpdateToast, setShowUpdateToast] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState<Update | null>(null);
  const [version, setVersion] = useState(packageVersion);
  const [preferences, setPreferences] = useState(loadSettings);
  const [playingInstance, setPlayingInstance] = useState<Pick<Instance, 'name' | 'version'>>();
  const activeAccount = useRef(account);
  const accountRevision = useRef(0);
  const signingOut = useRef(false);
  const activeLoginRequest = useRef<LoginRequest | null>(null);
  const discordRequest = useRef(Promise.resolve());
  const { status: updateStatus, checkForUpdates } = useUpdater();
  const missingUpdateEndpoint = updateStatus.phase === 'current' && updateStatus.missingEndpoint === true;
  const showUpdate = useCallback(() => {
    setShowUpdateToast(false);
    setUpdateOpen(true);
    void checkForUpdates();
  }, [checkForUpdates]);
  const showSignIn = useCallback((request: LoginRequest | null) => {
    activeLoginRequest.current = request;
    setLoginRequest(request);
  }, []);
  const openSignIn = useCallback((message?: string) => showSignIn({ message }), [showSignIn]);
  const setActiveAccount = useCallback((session: AccountSession | null) => {
    activeAccount.current = session;
    setAccount(session);
  }, []);
  const completeLogin = useCallback((session: AccountSession, request: LoginRequest) => {
    if (signingOut.current || activeLoginRequest.current !== request) return;
    accountRevision.current++;
    try { saveAccount(session, true); } catch { /* This session remains usable in memory. */ }
    setActiveAccount(session);
    showSignIn(null);
    void navigate(homePath);
  }, [navigate, setActiveAccount, showSignIn]);
  const forgetAccounts = async (uuid?: string) => {
    if (signingOut.current) return;
    signingOut.current = true;
    accountRevision.current++;
    showSignIn(null);
    try {
      if (isTauri()) await invoke('forget_minecraft_sessions', { uuid });
      if (uuid) clearAccount(uuid);
      else clearAllAccounts();
      setSavedAccounts(readSavedAccounts());
      setActiveAccount(null);
      setUpdateOpen(false);
      setShowUpdateToast(false);
    } finally {
      signingOut.current = false;
    }
  };
  const logOut = async () => {
    if (activeAccount.current) await forgetAccounts(activeAccount.current.uuid);
  };
  const switchAccount = (savedAccount: SavedAccount) => {
    if (account && accountId(account.uuid) === accountId(savedAccount.uuid)) return;
    showSignIn({ savedAccount });
  };

  const recoverActiveSession = useCallback(async (uuid: string, prompt: boolean, verifyCached = false) => {
    const revision = accountRevision.current;
    const checkAccount = () => {
      const latest = activeAccount.current;
      if (signingOut.current || revision !== accountRevision.current || !latest
        || accountId(latest.uuid) !== accountId(uuid)) {
        throw new Error('The active Minecraft account changed. Try again.');
      }
      return latest;
    };
    const session = checkAccount();
    if (!isTauri() || (!verifyCached && !sessionNeedsRefresh(session))) return session;
    const result = await restoreAccountSession(session.uuid, session.token);
    const latest = checkAccount();
    if (latest.token !== session.token) return latest;
    if (result.status === 'ready') {
      const verified = mergeRestoredSession(latest, result.session);
      if (verified.token !== latest.token || verified.username !== latest.username
        || verified.skinUrl !== latest.skinUrl || verified.skinModel !== latest.skinModel
        || verified.expiresAt !== latest.expiresAt) setActiveAccount(verified);
      return verified;
    }
    const message = result.status === 'rejected'
      ? 'Microsoft rejected this sign-in. Sign in again to continue.'
      : 'Sign in with Microsoft to renew this saved account.';
    if (result.status === 'rejected') {
      clearSavedSession(latest.uuid);
      setActiveAccount(null);
    }
    if (prompt) openSignIn(message);
    throw new Error(message);
  }, [openSignIn, setActiveAccount]);
  const getAuthorizedSession = useCallback((uuid: string, prompt = true) => recoverActiveSession(uuid, prompt), [recoverActiveSession]);

  const updateSkin = useCallback((token: string, skin: AccountSkin) => {
    const current = activeAccount.current;
    if (!current || current.token !== token) return;
    if (skin.avatarUpdatedAt !== undefined) {
      setActiveAccount({ ...current, ...skin, avatarUpdatedAt: Math.max(skin.avatarUpdatedAt, (current.avatarUpdatedAt ?? 0) + 1) });
      return;
    }
    const upload = current.uploadedSkin;
    const skinModel = skin.skinModel ?? (upload || skin.skinUrl === current.skinUrl ? current.skinModel : undefined);
    if (current.skinUrl === skin.skinUrl && current.skinModel === skinModel) return;

    if (upload && Date.now() - (current.avatarUpdatedAt ?? 0) < 5 * 60_000
      && upload.previousUrl === skin.skinUrl && upload.previousModel === skinModel) return;

    setActiveAccount({
      ...current,
      ...skin,
      skinModel,
      uploadedSkin: skinModel === current.skinModel && !current.skinUrl ? upload : undefined,
      avatarUpdatedAt: Date.now(),
    });
  }, [setActiveAccount]);

  useEffect(() => {
    const saved = activeAccount.current;
    if (saved && isTauri()) void recoverActiveSession(saved.uuid, false, true).catch(() => {});
  }, [recoverActiveSession]);

  useEffect(() => {
    if (!account) return;
    try { saveAccount(account); } catch { /* The authenticated account can still be used in this window. */ }
    setSavedAccounts(readSavedAccounts());
  }, [account]);

  useEffect(() => {
    if (!isTauri() || !discordClientId || !/^\d{17,20}$/.test(discordClientId)) return;
    let current = true;
    discordRequest.current = discordRequest.current.then(async () => {
      if (!current) return;
      if (!preferences.discordRichPresence) {
        await invoke('plugin:discordrpc|disconnect');
        return;
      }
      const activity = {
        ...(playingInstance && { details: `Playing ${playingInstance.name}`, state: `Minecraft ${playingInstance.version}` }),
        activityType: 'playing',
        statusDisplayType: playingInstance ? 'details' : 'name',
        assets: { largeImage: 'solace-logo', largeText: 'Solace Client' },
      };
      try {
        await invoke('plugin:discordrpc|set_activity', { activity });
      } catch {
        // The native connection survives a webview reload. Reopen it only when publishing fails.
        if (!current) return;
        await invoke('plugin:discordrpc|disconnect').catch(() => {});
        if (!current) return;
        await invoke('plugin:discordrpc|connect', { clientId: discordClientId });
        if (current) await invoke('plugin:discordrpc|set_activity', { activity });
      }
    }).catch((error: unknown) => console.debug('Discord Rich Presence unavailable', error));
    return () => { current = false; };
  }, [playingInstance, preferences.discordRichPresence]);

  useEffect(() => {
    if (!isTauri()) return;
    void invoke('set_tray_on_close', { enabled: preferences.minimizeToTrayOnClose })
      .catch((error: unknown) => console.error('Could not change the system tray setting', error));
  }, [preferences.minimizeToTrayOnClose]);

  useEffect(() => {
    if (!isTauri()) return;
    void getVersion().then(setVersion).catch((error: unknown) => console.debug('Could not read the Solace version', error));
  }, []);

  useEffect(() => {
    if (preferences.autoCheckForUpdates) void checkForUpdates();
  }, [checkForUpdates, preferences.autoCheckForUpdates]);

  useEffect(() => {
    if (updateOpen && missingUpdateEndpoint) {
      setUpdateOpen(false);
      setShowUpdateToast(true);
    }
  }, [missingUpdateEndpoint, updateOpen]);

  useEffect(() => {
    if (!showUpdateToast) return;
    const timer = window.setTimeout(() => setShowUpdateToast(false), 3000);
    return () => window.clearTimeout(timer);
  }, [showUpdateToast]);

  if (installingUpdate) {
    return <UpdateScreen update={installingUpdate} onBack={() => setInstallingUpdate(null)} />;
  }

  return (
    <MotionConfig reducedMotion="user">
      <Routes>
        <Route element={<AppLayout account={account} savedAccounts={savedAccounts} showSolaceLogo={preferences.showSolaceLogo} updatePhase={updateStatus.phase} onSwitchAccount={switchAccount} onSignIn={openSignIn} onLogOut={logOut} onShowUpdate={showUpdate} />}>
          <Route index element={<Navigate to={homePath} replace />} />
          <Route path="*" element={<AnimatedScreens account={account} getAuthorizedSession={getAuthorizedSession} version={version} preferences={preferences} onSignIn={openSignIn} onSkinChange={updateSkin} onLogOut={logOut} onClearAccounts={forgetAccounts} onShowUpdate={showUpdate} onPreferencesChange={setPreferences} onPlayingChange={setPlayingInstance} />} />
        </Route>
      </Routes>
      <Login request={loginRequest} onDismiss={() => showSignIn(null)} onComplete={completeLogin} savedAccounts={savedAccounts} />
      <UpdateModal open={updateOpen && !missingUpdateEndpoint} currentVersion={version} status={updateStatus}
        onLater={() => setUpdateOpen(false)} onRetry={() => void checkForUpdates()} onUpdate={() => {
          if (updateStatus.phase !== 'available') return;
          setUpdateOpen(false);
          setInstallingUpdate(updateStatus.update);
        }} />
      <div role="status" aria-atomic="true" className="pointer-events-none fixed bottom-[5.5rem] right-6 z-40">
        {showUpdateToast && (
          <p className="flex items-center gap-2 rounded-card border border-ink/10 bg-panel px-4 py-3 text-sm font-semibold text-primary shadow-elevated">
            <CheckCircle2 size={16} className="text-success" aria-hidden="true" />
            You are on the latest version ({formatReleaseVersion(version)})
          </p>
        )}
      </div>
    </MotionConfig>
  );
}

function AppLayout({ account, savedAccounts, showSolaceLogo, updatePhase, onSwitchAccount, onSignIn, onLogOut, onShowUpdate }: {
  account: AccountProfile | null;
  savedAccounts: SavedAccount[];
  showSolaceLogo: boolean;
  updatePhase: UpdateStatus['phase'];
  onSwitchAccount: (account: SavedAccount) => void;
  onSignIn: () => void;
  onLogOut: () => Promise<void>;
  onShowUpdate: () => void;
}) {
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const activeItem = NAV.find(({ id }) => matchPath(navPath(id), pathname));
  const activeId = activeItem?.id;
  const title = activeItem?.label ?? (matchPath(tokensPath, pathname) ? 'Design tokens' : NAV[0].label);

  useEffect(() => {
    function handleShortcut(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing || event.repeat) return;
      if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
      if (document.querySelector('dialog[open]')) return;

      const focused = document.activeElement;
      if (focused && ['INPUT', 'TEXTAREA', 'SELECT'].includes(focused.tagName)) return;
      if (focused instanceof HTMLElement && focused.isContentEditable) return;

      const item = NAV.find(({ shortcut }) => shortcut === event.key);
      if (!item) return;

      event.preventDefault();
      if (item.id !== activeId) void navigate(navPath(item.id));
    }

    window.addEventListener('keydown', handleShortcut);
    return () => window.removeEventListener('keydown', handleShortcut);
  }, [activeId, navigate]);

  return (
    <div className="flex h-screen flex-col overflow-hidden">
      <Titlebar title={title} showSolaceLogo={showSolaceLogo} />
      <div className="relative isolate mb-16 flex min-h-0 flex-1 overflow-hidden">
        <Atmosphere />
        <Outlet />
      </div>
      <BottomNav activeId={activeId} account={account} savedAccounts={savedAccounts} updatePhase={updatePhase} onSwitchAccount={onSwitchAccount} onSignIn={onSignIn} onLogOut={onLogOut} onShowUpdate={onShowUpdate} />
    </div>
  );
}

function AnimatedScreens({ account, getAuthorizedSession, version, preferences, onSignIn, onSkinChange, onLogOut, onClearAccounts, onShowUpdate, onPreferencesChange, onPlayingChange }: {
  account: AccountSession | null;
  getAuthorizedSession: (uuid: string, prompt?: boolean) => Promise<AccountSession>;
  version: string;
  preferences: Preferences;
  onSignIn: (message?: string) => void;
  onSkinChange: (token: string, skin: AccountSkin) => void;
  onLogOut: () => Promise<void>;
  onClearAccounts: () => Promise<void>;
  onShowUpdate: () => void;
  onPreferencesChange: (preferences: Preferences) => void;
  onPlayingChange: (instance?: Pick<Instance, 'name' | 'version'>) => void;
}) {
  const location = useLocation();
  const content = useRef<HTMLDivElement>(null);
  const game = useGameLaunch(account, getAuthorizedSession, onPlayingChange, onSignIn, onPreferencesChange);
  function mayCreateInstance() {
    if (account) return true;
    onSignIn('Sign in to create an instance.');
    return false;
  }

  return (
    <div ref={content} data-compact={preferences.compactMode} style={{ zoom: preferences.uiScale / 100 }}
      className="launcher-content content-scroll relative h-full min-w-0 flex-1 overflow-y-auto overflow-x-hidden">
      <AnimatePresence mode="wait" initial={false} onExitComplete={() => content.current?.scrollTo(0, 0)}>
        <Routes location={location} key={location.pathname}>
          {NAV.map(({ id }) => {
            if (id === 'home') {
              return <Route key={id} path={navPath(id)} element={<PageTransition><Home account={account} game={game} version={version} onSignIn={onSignIn} /></PageTransition>} />;
            }
            if (id === 'instances') {
              return (
                <Route key={id} path={navPath(id)} element={
                  <PageTransition>
                    <Suspense fallback={null}><Instances game={game} mayCreate={mayCreateInstance} /></Suspense>
                  </PageTransition>
                } />
              );
            }
            if (id === 'mods') {
              return (
                <Route key={id} path={navPath(id)} element={
                  <PageTransition>
                    <Mods key={game.selectedInstance?.id} instance={game.selectedInstance} instanceError={game.instanceError} gamePhase={game.progress.phase} />
                  </PageTransition>
                } />
              );
            }
            if (id === 'servers') {
              return (
                <Route key={id} path={navPath(id)} element={
                  <PageTransition><Suspense fallback={null}><Servers game={game} /></Suspense></PageTransition>
                } />
              );
            }
            if (id === 'wardrobe') {
              return (
                <Route key={id} path={navPath(id)} element={
                  <PageTransition><Suspense fallback={null}><Wardrobe account={account} getAuthorizedSession={getAuthorizedSession} onSkinChange={onSkinChange} onSignIn={onSignIn} /></Suspense></PageTransition>
                } />
              );
            }
            if (id === 'cosmetics') {
              return (
                <Route key={id} path={navPath(id)} element={
                  <PageTransition><Suspense fallback={null}><Cosmetics account={account} /></Suspense></PageTransition>
                } />
              );
            }

            return (
              <Route
                key={id}
                path={navPath(id)}
                element={<PageTransition><Settings account={account} version={version} onSignIn={onSignIn} onLogOut={onLogOut} onClearAccounts={onClearAccounts} onShowUpdate={onShowUpdate} onPreferencesChange={onPreferencesChange} /></PageTransition>}
              />
            );
          })}
          <Route path={tokensPath} element={<PageTransition><TokenPreview /></PageTransition>} />
          <Route path="*" element={<Navigate to={homePath} replace />} />
        </Routes>
      </AnimatePresence>
      <GameLaunchFeedback game={game} />
    </div>
  );
}
