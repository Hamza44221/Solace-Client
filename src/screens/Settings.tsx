import { invoke, isTauri } from '@tauri-apps/api/core';
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { ExternalLink } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import { createPortal } from 'react-dom';
import { useSearchParams } from 'react-router-dom';
import { AccountAvatar } from '../components/AccountAvatar';
import { SolaceLockup } from '../components/SolaceLockup';
import { SettingRow } from '../components/settings/SettingRow';
import { SettingSelect } from '../components/settings/SettingSelect';
import { SettingSlider } from '../components/settings/SettingSlider';
import { SettingToggle } from '../components/settings/SettingToggle';
import type { AccountProfile } from '../data/account';
import { chooseJavaExecutable } from '../data/java';
import type { JavaInstallation } from '../data/java';
import { aboutLinks, discordInviteUrl, openExternalLink, solaceWebsiteUrl } from '../data/links';
import { formatReleaseVersion } from '../data/release';
import { hudScales, isHudScale, isWindowResolution, loadSettings, maxRam, minRam, saveSettings, windowResolutions } from '../data/settings';
import type { Preferences } from '../data/settings';
import { useTheme } from '../theme/ThemeProvider';

const sections = ['Account', 'Game', 'Java', 'Performance', 'Appearance', 'Launcher', 'About'] as const;
const themeOptions = [
  { value: 'dark', label: 'Dark' },
  { value: 'light', label: 'Light' },
];

const secondaryButton = 'interactive-transition rounded-md border border-ink/10 bg-ink/5 px-3.5 py-2 text-sm font-semibold hover:bg-ink/10';

export function Settings({ account, version, onSignIn, onLogOut, onClearAccounts, onShowUpdate, onPreferencesChange }: {
  account: AccountProfile | null;
  version: string;
  onSignIn: () => void;
  onLogOut: () => Promise<void>;
  onClearAccounts: () => Promise<void>;
  onShowUpdate: () => void;
  onPreferencesChange: (preferences: Preferences) => void;
}) {
  const { mode, toggleTheme } = useTheme();
  const [search, setSearch] = useSearchParams();
  const section = sections.find((item) => item.toLowerCase() === search.get('section')) ?? 'Game';
  const [settings, setSettings] = useState(loadSettings);
  const [toast, setToast] = useState<string | null>(null);
  const [logoutError, setLogoutError] = useState('');
  const [linkError, setLinkError] = useState('');
  const [javaError, setJavaError] = useState('');
  const [installations, setInstallations] = useState<JavaInstallation[] | null>(null);
  const [scanError, setScanError] = useState('');
  const [confirmClear, setConfirmClear] = useState(false);
  const lastApplied = useRef(settings);
  const reduceMotion = useReducedMotion();

  useEffect(() => {
    if (lastApplied.current === settings) return;
    lastApplied.current = settings;

    try {
      saveSettings(settings);
      onPreferencesChange(settings);
      setToast('Settings saved');
    } catch {
      setToast('Settings could not be saved');
    }

    const timeout = window.setTimeout(() => setToast(null), 2000);
    return () => window.clearTimeout(timeout);
  }, [onPreferencesChange, settings]);

  function updateSetting<K extends keyof Preferences>(key: K, value: Preferences[K]) {
    setSettings((current) => {
      if (current[key] === value) return current;
      const next = { ...current, [key]: value };
      if (key === 'hudScale') next.hudScaleRevision = Math.max(Date.now(), current.hudScaleRevision + 1);
      if (key === 'hudVisible') next.hudVisibilityRevision = Math.max(Date.now(), current.hudVisibilityRevision + 1);
      return next;
    });
  }

  async function scanJava() {
    setInstallations(null);
    setScanError('');
    try {
      setInstallations(await invoke<JavaInstallation[]>('get_java_installations'));
    } catch (failure) {
      setInstallations([]);
      setScanError(typeof failure === 'string' ? failure : 'Could not check installed Java versions.');
    }
  }

  useEffect(() => {
    if (section === 'Java' && isTauri()) void scanJava();
  }, [section]);

  async function endSession(action: () => Promise<void>) {
    try {
      await action();
      setConfirmClear(false);
      setLogoutError('');
    } catch {
      setLogoutError('Could not clear your saved session.');
    }
  }

  function openSettingsLink(event: MouseEvent<HTMLAnchorElement>) {
    setLinkError('');
    openExternalLink(event, () => setLinkError('Could not open the link in your browser.'));
  }

  async function selectJava(directory = false) {
    setJavaError('');
    try {
      const path = await chooseJavaExecutable(directory);
      if (path) setSettings(current => ({ ...current, javaPath: path, javaMode: 'manual' }));
    } catch (error) {
      setJavaError(typeof error === 'string' ? error : error instanceof Error ? error.message : 'Could not open the Java picker.');
    }
  }

  return (
    <main className="flex h-full gap-8 p-8">
      <nav aria-label="Settings sections" className="flex w-48 shrink-0 flex-col gap-1">
        {sections.map((item) => (
          <button
            key={item}
            type="button"
            aria-current={section === item ? 'true' : undefined}
            aria-controls="settings-content"
            onClick={() => { setSearch({ section: item.toLowerCase() }, { replace: true }); setLinkError(''); }}
            className={`interactive-transition rounded-md border border-transparent px-4 py-2 text-left text-sm font-semibold hover:border-ink/10 ${
              section === item ? 'bg-ink/10 text-accent-emerald' : 'text-secondary hover:bg-ink/5 hover:text-primary'
            }`}
          >
            {item}
          </button>
        ))}
      </nav>

      <section id="settings-content" aria-labelledby="settings-heading" className="glass-edge content-scroll min-w-0 flex-1 overflow-y-auto rounded-panel border border-ink/5 bg-panel/40 p-8 shadow-card">
        <h1 id="settings-heading" className="mb-3 text-2xl">{section}</h1>
        {linkError && <p role="alert" className="mb-3 text-sm text-danger">{linkError}</p>}

        {section === 'Account' && (
          <>
            {account ? <>
            <div className="mt-5 flex items-center gap-3">
              <AccountAvatar size={40} uuid={account.uuid} refreshKey={account.avatarUpdatedAt} uploadedAvatar={account.uploadedSkin?.avatar} />
              <p className="min-w-0 truncate font-heading text-lg text-primary">{account.username}</p>
            </div>
            <dl className="mt-5 rounded-card border border-ink/10 bg-ink/5 px-4 py-3">
              <dt className="text-xs font-semibold text-secondary">Minecraft UUID</dt>
              <dd className="mt-1 break-all font-mono text-sm text-primary">{account.uuid}</dd>
              {settings.showEmailAddress && (
                <>
                  <dt className="mt-3 text-xs font-semibold text-secondary">Email Address</dt>
                  <dd className="mt-1 break-all text-sm text-primary">{account.email ?? 'Email unavailable for this account'}</dd>
                </>
              )}
            </dl>
            <SettingRow htmlFor="show-email" label="Show Email Address" description="Display the email address when it is available in your signed-in profile.">
              <SettingToggle id="show-email" aria-describedby="show-email-description" checked={settings.showEmailAddress} onChange={(value) => updateSetting('showEmailAddress', value)} />
            </SettingRow>
            </> : (
              <div className="mt-5 flex items-center gap-3">
                <AccountAvatar size={40} />
                <p className="text-sm text-secondary">Not signed in</p>
                <button type="button" className={secondaryButton} aria-haspopup="dialog" onClick={() => onSignIn()}>Sign in</button>
              </div>
            )}
            <div className="mt-5 flex flex-wrap gap-3">
              {account && <button type="button" onClick={() => endSession(onLogOut)} className={secondaryButton}>Log Out</button>}
              <button type="button" onClick={() => setConfirmClear(true)} className={`${secondaryButton} text-danger`}>Clear Saved Accounts</button>
            </div>
            {confirmClear && (
              <div className="mt-3 rounded-card border border-ink/10 bg-ink/5 p-4">
                <p className="mb-3 text-sm text-secondary">Clear your saved Microsoft accounts and sign out?</p>
                <div className="flex flex-wrap gap-2">
                  <button type="button" onClick={() => setConfirmClear(false)} className={secondaryButton}>Cancel</button>
                  <button type="button" onClick={() => endSession(onClearAccounts)} className={`${secondaryButton} text-danger`}>Clear and Sign Out</button>
                </div>
              </div>
            )}
            {logoutError && <p role="alert" className="mt-3 text-sm text-danger">{logoutError}</p>}
          </>
        )}

        {section === 'Appearance' && (
          <div>
            <SettingRow htmlFor="theme" label="Theme" description="Choose how Solace looks.">
              <SettingSelect
                id="theme"
                aria-describedby="theme-description"
                value={mode}
                options={themeOptions}
                onChange={(value) => { if (value !== mode) toggleTheme(); }}
              />
            </SettingRow>
            <SettingRow htmlFor="show-solace-logo" label="Show Solace logo" description="Display the Solace logo and wordmark in the launcher title bar.">
              <SettingToggle
                id="show-solace-logo"
                aria-describedby="show-solace-logo-description"
                checked={settings.showSolaceLogo}
                onChange={(value) => updateSetting('showSolaceLogo', value)}
              />
            </SettingRow>
            <SettingRow htmlFor="interface-sounds" label="Interface Sounds" description="Play audio cues when using the launcher.">
              <SettingToggle
                id="interface-sounds"
                aria-describedby="interface-sounds-description"
                checked={settings.interfaceSounds}
                onChange={(value) => updateSetting('interfaceSounds', value)}
              />
            </SettingRow>
            <SettingRow htmlFor="ui-scale" label="UI Scale" description="Resize the content in Solace’s pages.">
              <SettingSlider id="ui-scale" aria-describedby="ui-scale-description" min={85} max={115} step={5}
                value={settings.uiScale} valueLabel={`${settings.uiScale}%`} onChange={(value) => updateSetting('uiScale', value)} />
            </SettingRow>
            <SettingRow htmlFor="compact-mode" label="Compact Mode" description="Reduce spacing around launcher panels.">
              <SettingToggle id="compact-mode" aria-describedby="compact-mode-description" checked={settings.compactMode} onChange={(value) => updateSetting('compactMode', value)} />
            </SettingRow>
            <ComingSoon label="Custom Menus" onClick={openSettingsLink} />
            <ComingSoon label="Custom Crosshairs" onClick={openSettingsLink} />
          </div>
        )}

        {section === 'Performance' && (
          <div>
            <SettingRow htmlFor="ram-allocation" label="RAM Allocation" description="Set how much memory Minecraft can use.">
              <SettingSlider
                id="ram-allocation"
                aria-describedby="ram-allocation-description"
                min={minRam}
                max={maxRam}
                step={1}
                value={settings.ramAllocation}
                valueLabel={`${settings.ramAllocation} GB`}
                onChange={(value) => updateSetting('ramAllocation', value)}
              />
            </SettingRow>
            <SettingRow htmlFor="boost-fps" label="Low-End Performance Mode" description="Apply lighter video settings to the instance on launch, including 8-chunk render distance and VSync off.">
              <SettingToggle
                id="boost-fps"
                aria-describedby="boost-fps-description"
                checked={settings.boostFps}
                onChange={(value) => updateSetting('boostFps', value)}
              />
            </SettingRow>
            <SettingRow htmlFor="fast-renderer" label="Fast Renderer (VulkanMod)"
              description="Install VulkanMod at launch on compatible Fabric instances. Requires Vulkan drivers and disables Solace HUD while active. Turn off conflicting mods such as Sodium in Mods → Installed.">
              <SettingToggle id="fast-renderer" aria-describedby="fast-renderer-description"
                checked={settings.fastRenderer} onChange={value => updateSetting('fastRenderer', value)} />
            </SettingRow>
            <SettingRow htmlFor="discord-presence" label="Enable Discord Rich Presence" description="Share your Solace activity with the Discord desktop app.">
              <div className="flex items-center gap-3">
                <DiscordUpdatesLink feature="Discord Rich Presence" onClick={openSettingsLink} />
                <SettingToggle id="discord-presence" aria-describedby="discord-presence-description" checked={settings.discordRichPresence} onChange={(value) => updateSetting('discordRichPresence', value)} />
              </div>
            </SettingRow>
            <SettingRow htmlFor="show-fps-on-startup" label="Show FPS on Startup" description="Show the FPS counter in the Solace HUD when a supported instance starts.">
              <SettingToggle id="show-fps-on-startup" aria-describedby="show-fps-on-startup-description" checked={settings.showFpsOnStartup} onChange={(value) => updateSetting('showFpsOnStartup', value)} />
            </SettingRow>
          </div>
        )}

        {section === 'Game' && (
          <div>
            <SettingRow htmlFor="default-server-ip" label="Default Server IP" description="Join this Minecraft server on launch. Leave blank to start at the main menu.">
              <input id="default-server-ip" aria-describedby="default-server-ip-description" type="text" spellCheck={false}
                autoCapitalize="none" maxLength={253} placeholder="play.example.com"
                value={settings.defaultServerIp} onChange={(event) => updateSetting('defaultServerIp', event.target.value)}
                className="w-[min(30vw,19rem)] rounded-md border border-ink/10 bg-ink/5 px-3 py-1.5 text-sm" />
            </SettingRow>
            <section aria-labelledby="hud-settings-heading">
              <h2 id="hud-settings-heading" className="mt-5 text-lg">In-game HUD</h2>
              <SettingRow htmlFor="hud-scale" label="HUD Scale" description="Apply a scale to Fabric instances. Changes you make in the HUD Editor are preserved until you change this setting again.">
                <SettingSelect id="hud-scale" value={settings.hudScale} options={hudScales} onChange={value => { if (isHudScale(value)) updateSetting('hudScale', value); }} />
              </SettingRow>
              <SettingRow htmlFor="hud-visible" label="Show HUD in Minecraft" description="Set HUD visibility for Fabric instances. You can also toggle it in-game with F6.">
                <SettingToggle id="hud-visible" checked={settings.hudVisible} onChange={value => updateSetting('hudVisible', value)} />
              </SettingRow>
            </section>
            <section aria-labelledby="launcher-settings-heading">
              <h2 id="launcher-settings-heading" className="mt-7 text-lg">Launcher Settings</h2>
              <SettingRow htmlFor="close-on-launch" label="Close Launcher on Launch" description="Close Solace after Minecraft starts.">
                <SettingToggle id="close-on-launch" aria-describedby="close-on-launch-description" checked={settings.closeLauncherOnLaunch} onChange={(value) => updateSetting('closeLauncherOnLaunch', value)} />
              </SettingRow>
              <SettingRow htmlFor="minimize-on-launch" label="Minimize on Launch" description={settings.closeLauncherOnLaunch ? 'Turn off Close Launcher on Launch to minimize Solace.' : 'Minimize Solace after Minecraft starts.'}>
                <div className="flex items-center gap-3">
                  {settings.closeLauncherOnLaunch && <DiscordUpdatesLink feature="Minimize on Launch" onClick={openSettingsLink} />}
                  <SettingToggle id="minimize-on-launch" aria-describedby="minimize-on-launch-description" checked={settings.minimizeOnLaunch} disabled={settings.closeLauncherOnLaunch} onChange={(value) => updateSetting('minimizeOnLaunch', value)} />
                </div>
              </SettingRow>
              <SettingRow htmlFor="fullscreen-on-launch" label="Fullscreen on Launch" description="Start Minecraft in fullscreen.">
                <SettingToggle id="fullscreen-on-launch" aria-describedby="fullscreen-on-launch-description" checked={settings.fullscreenOnLaunch} onChange={(value) => updateSetting('fullscreenOnLaunch', value)} />
              </SettingRow>
              <SettingRow htmlFor="window-resolution" label="Window Resolution" description="Set Minecraft’s starting size in windowed mode.">
                <SettingSelect id="window-resolution" aria-describedby="window-resolution-description" value={settings.windowResolution}
                  options={windowResolutions} onChange={(value) => { if (isWindowResolution(value)) updateSetting('windowResolution', value); }} />
              </SettingRow>
              <SettingRow htmlFor="vsync" label="V-Sync" description="Sync Minecraft’s frame output to your display after changing this setting.">
                <SettingToggle id="vsync" aria-describedby="vsync-description" checked={settings.vSync ?? false} onChange={(value) => updateSetting('vSync', value)} />
              </SettingRow>
              <SettingRow htmlFor="show-game-log" label="Show Game Logs on Launch" description="Show download progress and live Minecraft output in a dismissible panel.">
                <SettingToggle id="show-game-log" aria-describedby="show-game-log-description" checked={settings.showGameLogOnLaunch} onChange={(value) => updateSetting('showGameLogOnLaunch', value)} />
              </SettingRow>
              <ComingSoon label="Keep Launcher Open" onClick={openSettingsLink} />
              <ComingSoon label="In-Game Overlay (Shift+Tab)" onClick={openSettingsLink} />
            </section>
          </div>
        )}

        {section === 'Java' && (
          <div>
            <SettingRow htmlFor="java-mode" label="Java Mode" description="Automatic uses the Java version required by the instance and downloads Temurin if needed. An instance override takes priority.">
              <SettingSelect id="java-mode" value={settings.javaMode}
                options={[{ value: 'automatic', label: 'Automatic' }, { value: 'manual', label: 'Manual' }]}
                onChange={value => updateSetting('javaMode', value === 'manual' ? 'manual' : 'automatic')} />
            </SettingRow>
            <SettingRow htmlFor="choose-java" label="Global Java override" description="Choose java.exe, javaw.exe, or the Java installation folder for Manual mode.">
              <div className="flex flex-wrap justify-end gap-2">
                <button id="choose-java" type="button" className={secondaryButton} onClick={() => void selectJava()}>Browse Java</button>
                <button type="button" className={secondaryButton} onClick={() => void selectJava(true)}>Choose Java folder</button>
              </div>
            </SettingRow>
            <p className="my-2 break-all text-xs text-secondary">{settings.javaPath || 'No global override selected'}</p>
            {javaError && <p role="alert" className="mt-2 text-sm text-danger">{javaError}</p>}
            <SettingRow htmlFor="jvm-args" label="Custom JVM Arguments" description="Additional flags passed to Java when Minecraft starts.">
              <input id="jvm-args" aria-describedby="jvm-args-description" type="text" spellCheck={false}
                value={settings.jvmArgs} onChange={event => updateSetting('jvmArgs', event.target.value)}
                className="w-[min(30vw,22rem)] rounded-md border border-ink/10 bg-ink/5 px-3 py-1.5 font-mono text-sm" />
            </SettingRow>
            <div className="mb-2 mt-5 flex items-center justify-between gap-3">
              <h2 className="text-lg">Detected Java installations</h2>
              <button type="button" className={secondaryButton} disabled={!isTauri() || installations === null} onClick={() => void scanJava()}>Rescan</button>
            </div>
            {!isTauri() ? <p className="text-sm text-secondary">Java detection is available in the desktop launcher.</p> :
              installations === null ? <p role="status" className="text-sm text-secondary">Checking installed Java versions…</p> :
              scanError ? <p role="alert" className="text-sm text-danger">{scanError}</p> :
              installations.length === 0 ? <p className="text-sm text-secondary">No Java installations detected.</p> : (
              <ul className="divide-y divide-ink/10 rounded-md border border-ink/10">
                {installations.map(({ major, path }) => (
                  <li key={path} className="flex items-center justify-between gap-3 p-3">
                    <div className="min-w-0">
                      <p className="text-sm font-semibold">Java {major}</p>
                      <p className="break-all text-xs text-secondary">{path}</p>
                    </div>
                    <button type="button" className={secondaryButton} onClick={() => setSettings(current => ({ ...current, javaMode: 'manual', javaPath: path }))}>Use</button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}


        {section === 'Launcher' && (
          <div>
            <SettingRow htmlFor="tray-on-close" label="Minimize to System Tray on Close" description="Keep Solace in the notification area when you close its window.">
              <SettingToggle id="tray-on-close" aria-describedby="tray-on-close-description" checked={settings.minimizeToTrayOnClose} onChange={(value) => updateSetting('minimizeToTrayOnClose', value)} />
            </SettingRow>
            <SettingRow htmlFor="auto-check-updates" label="Check for Updates Automatically" description="Check for updates when Solace starts. You can also check manually from About.">
              <SettingToggle id="auto-check-updates" aria-describedby="auto-check-updates-description" checked={settings.autoCheckForUpdates} onChange={(value) => updateSetting('autoCheckForUpdates', value)} />
            </SettingRow>
          </div>
        )}

        {section === 'About' && (
          <>
            <div className="mt-5 flex items-center justify-between gap-4 rounded-card border border-ink/10 bg-ink/5 px-4 py-3">
              <SolaceLockup />
              <p className="text-sm font-semibold text-secondary">Version {formatReleaseVersion(version)}</p>
            </div>
            <div className="mt-4 flex flex-wrap gap-3">
              <button type="button" className={secondaryButton} onClick={onShowUpdate}>Check for Updates</button>
              <a href={discordInviteUrl} target="_blank" rel="noreferrer" className={`inline-flex items-center gap-2 ${secondaryButton}`} onClick={openSettingsLink}>
                Join Discord <ExternalLink size={14} aria-hidden="true" />
              </a>
            </div>
            <ul className="mt-4 divide-y divide-ink/5">
              {aboutLinks.filter(({ label }) => label !== 'Discord').map(({ label, url }) => (
                <li key={label}>
                  <a href={url} target="_blank" rel="noreferrer" onClick={openSettingsLink} className="interactive-transition flex items-center justify-between gap-3 rounded-md px-3 py-3 text-sm font-semibold text-secondary hover:bg-ink/5 hover:text-primary">
                    {label}<ExternalLink size={15} aria-hidden="true" />
                  </a>
                </li>
              ))}
            </ul>
            <details className="mt-5 rounded-card border border-neutral px-4 py-3 text-sm">
              <summary className="cursor-pointer font-semibold text-primary">Is Solace safe?</summary>
              <div className="mt-3 space-y-2 text-secondary">
                <p>Sign-in happens on Microsoft’s site in your browser using OAuth with PKCE. Solace never sees your password. Your Minecraft session is stored on this PC.</p>
                <p>Windows may warn about the installer because it has no Windows publisher signature. Get installers from the Solace website or the official releases.</p>
                <p>Instances, mods, settings and downloaded Java runtimes live in <bdi>%APPDATA%\Solace</bdi>.</p>
                <div className="flex flex-wrap gap-x-4 gap-y-2">
                  <a href={`${solaceWebsiteUrl}#faq`} target="_blank" rel="noreferrer" onClick={openSettingsLink} className="inline-flex items-center gap-1 text-accent-emerald hover:underline">
                    Safety FAQ <ExternalLink size={13} aria-hidden="true" />
                  </a>
                  <a href="https://github.com/Hamza44221/Solace-Client/releases" target="_blank" rel="noreferrer" onClick={openSettingsLink} className="inline-flex items-center gap-1 text-accent-emerald hover:underline">
                    Official Solace releases <ExternalLink size={13} aria-hidden="true" />
                  </a>
                </div>
              </div>
            </details>
          </>
        )}
      </section>

      {createPortal(
        <div role="status" aria-atomic="true" className="pointer-events-none fixed bottom-[5.5rem] right-6 z-20">
          <AnimatePresence initial={false}>
            {toast && (
              <motion.p
                key="settings-toast"
                className="rounded-card border border-ink/10 bg-panel px-4 py-3 text-sm font-semibold text-primary shadow-elevated"
                initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
                transition={{ duration: reduceMotion ? 0 : 0.15 }}
              >
                {toast}
              </motion.p>
            )}
          </AnimatePresence>
        </div>,
        document.body,
      )}
    </main>
  );
}

type LinkClick = (event: MouseEvent<HTMLAnchorElement>) => void;

function DiscordUpdatesLink({ feature, onClick }: { feature: string; onClick: LinkClick }) {
  return (
    <a href={discordInviteUrl} target="_blank" rel="noreferrer" onClick={onClick}
      aria-label={`Join Discord for updates on ${feature}`}
      className="text-xs font-semibold text-accent-emerald underline-offset-2 hover:underline">
      Join Discord for updates
    </a>
  );
}

function ComingSoon({ label, onClick }: { label: string; onClick: LinkClick }) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-ink/5 py-4 last:border-0">
      <span className="text-sm font-semibold text-secondary">{label}</span>
      <div className="flex items-center gap-3">
        <DiscordUpdatesLink feature={label} onClick={onClick} />
        <span className="shrink-0 rounded-pill border border-ink/10 bg-ink/5 px-2 py-1 text-xs text-secondary">Coming Soon</span>
      </div>
    </div>
  );
}
