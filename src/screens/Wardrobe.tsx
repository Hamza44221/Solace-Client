import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Check, LoaderCircle, Shirt, Upload } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { FormEvent, KeyboardEvent, ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { AccountAvatar } from '../components/AccountAvatar';
import { WardrobePreview } from '../components/WardrobePreview';
import type { AccountSession, AccountSkin } from '../data/account';
import { drawUploadedSkin, minecraftTextureUrl } from '../data/cosmeticSkin';

const tabs = ['Skins', 'Official Capes'] as const;
const quietButton = 'interactive-transition shrink-0 rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold enabled:hover:border-ink/20 enabled:hover:bg-ink/10 disabled:opacity-50';
const primaryButton = 'interactive-transition inline-flex items-center justify-center gap-2 rounded-md bg-accent-emerald px-3.5 py-2 text-sm font-bold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50';

type Tab = (typeof tabs)[number];
type SkinVariant = 'classic' | 'slim';
type MojangSkin = { state: string; url: string; variant?: string };
type MojangCape = { id: string; state: string; url: string; alias: string };
type MojangProfile = { skins: MojangSkin[]; capes: MojangCape[] };
type SkinUpload = { message: string; profile: MojangProfile | null; skin_png: string; accepted_variant: SkinVariant };
type Props = {
  account: AccountSession;
  getAuthorizedSession: (uuid: string, prompt?: boolean) => Promise<AccountSession>;
  onSkinChange: (token: string, skin: AccountSkin) => void;
};

function skinVariant(skin?: MojangSkin): SkinVariant | undefined {
  const variant = skin?.variant?.toLowerCase();
  return variant === 'classic' || variant === 'slim' ? variant : undefined;
}

function activeSkin(profile?: MojangProfile | null) {
  return profile?.skins.find(({ state }) => state.toLowerCase() === 'active');
}

export default function Wardrobe({ account, getAuthorizedSession, onSkinChange, onSignIn }: {
  account: AccountSession | null;
  getAuthorizedSession: Props['getAuthorizedSession'];
  onSkinChange: Props['onSkinChange'];
  onSignIn: () => void;
}) {
  if (account) return <AccountWardrobe key={account.uuid} account={account} getAuthorizedSession={getAuthorizedSession} onSkinChange={onSkinChange} />;

  return (
    <main className="p-8">
      <h1 className="mb-6 text-3xl">Wardrobe</h1>
      <section className="bg-glass rounded-panel p-6 shadow-card">
        <p className="mb-4 text-sm text-secondary">Sign in to manage your Minecraft skins and preview your official capes.</p>
        <button type="button" className={primaryButton} aria-haspopup="dialog" onClick={() => onSignIn()}>Sign in</button>
      </section>
    </main>
  );
}

function AccountWardrobe({ account, getAuthorizedSession, onSkinChange }: Props) {
  const { uuid, token } = account;
  const [tab, setTab] = useState<Tab>('Skins');
  const [profile, setProfile] = useState<MojangProfile>();
  const [loadingProfile, setLoadingProfile] = useState(true);
  const [profileError, setProfileError] = useState('');
  const [officialPreviewId, setOfficialPreviewId] = useState<string>();
  const [path, setPath] = useState<string>();
  const [variant, setVariant] = useState<SkinVariant>();
  const [picking, setPicking] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [skinError, setSkinError] = useState('');
  const [toast, setToast] = useState<{ message: string }>();
  const profileRequest = useRef(0);
  const mounted = useRef(false);
  const skinAction = useRef(false);

  const official = profile?.capes ?? [];
  const officialEquipped = official.find((cape) => cape.state === 'ACTIVE');
  const visibleCape = official.find(({ id }) => id === officialPreviewId) ?? officialEquipped;
  const profileVariant = skinVariant(activeSkin(profile));
  const currentVariant = (account.skinModel === 'default' ? 'classic' : account.skinModel) ?? profileVariant;
  const selectedVariant = variant ?? currentVariant ?? 'classic';

  const refreshProfile = useCallback(async () => {
    const request = ++profileRequest.current;
    setLoadingProfile(true);
    setProfileError('');
    try {
      const session = await getAuthorizedSession(uuid, false);
      if (request !== profileRequest.current) return;
      const fresh = await invoke<MojangProfile>('get_mojang_profile', { token: session.token });
      if (request !== profileRequest.current) return;
      setProfile(fresh);
      const active = activeSkin(fresh);
      const url = minecraftTextureUrl(active?.url);
      const model = skinVariant(active);
      if (url) onSkinChange(session.token, { skinUrl: url, skinModel: model === 'classic' ? 'default' : model });
    } catch (failure) {
      if (request === profileRequest.current) setProfileError(typeof failure === 'string' ? failure : failure instanceof Error ? failure.message : 'Could not load the Minecraft profile.');
    } finally {
      if (request === profileRequest.current) setLoadingProfile(false);
    }
  }, [uuid, token, getAuthorizedSession, onSkinChange]);

  useEffect(() => {
    mounted.current = true;
    void refreshProfile();
    return () => {
      mounted.current = false;
      profileRequest.current++;
    };
  }, [refreshProfile]);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(undefined), 3000);
    return () => window.clearTimeout(timer);
  }, [toast]);

  async function chooseSkin() {
    if (skinAction.current) return;
    skinAction.current = true;
    setPicking(true);
    setSkinError('');
    try {
      const file = await open({ title: 'Choose a Minecraft skin', multiple: false, directory: false, filters: [{ name: 'PNG skin', extensions: ['png'] }] });
      if (mounted.current && file) setPath(file);
    } catch (failure) {
      if (mounted.current) setSkinError(typeof failure === 'string' ? failure : 'Could not open the skin file picker.');
    } finally {
      skinAction.current = false;
      if (mounted.current) setPicking(false);
    }
  }

  async function uploadSkin(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!path || skinAction.current) return;
    skinAction.current = true;
    setUploading(true);
    setSkinError('');
    const submittedVariant = selectedVariant;
    try {
      const { token } = await getAuthorizedSession(uuid);
      const { message, profile: updated, skin_png: png, accepted_variant: model } = await invoke<SkinUpload>('upload_minecraft_skin', { token, filePath: path, variant: submittedVariant });
      if (model !== submittedVariant) {
        if (mounted.current) {
          setSkinError(`Minecraft Services reported the ${model === 'classic' ? 'Classic' : 'Slim'} model. Check the selection and try again.`);
          void refreshProfile();
        }
        return;
      }
      profileRequest.current++;
      const active = activeSkin(updated);
      const confirmedUrl = minecraftTextureUrl(active?.url);
      const refreshKey = Date.now();
      const preview = png ? await drawUploadedSkin(png).catch(() => undefined) : undefined;
      onSkinChange(token, {
        skinUrl: confirmedUrl ?? (preview ? undefined : account.skinUrl),
        skinModel: model === 'classic' ? 'default' : model,
        avatarUpdatedAt: refreshKey,
        uploadedSkin: preview && {
          ...preview,
          previousUrl: account.skinUrl ?? account.uploadedSkin?.previousUrl,
          previousModel: account.skinUrl ? account.skinModel : account.uploadedSkin?.previousModel ?? account.skinModel,
        },
      });
      if (!mounted.current) return;
      setLoadingProfile(false);
      setProfileError('');
      if (updated) setProfile(updated);
      setToast({ message });
      setPath(undefined);
      setVariant(model);
      if (!confirmedUrl) void refreshProfile();
    } catch (failure) {
      if (mounted.current) setSkinError(typeof failure === 'string' ? failure : failure instanceof Error ? failure.message : 'Could not upload the skin.');
    } finally {
      skinAction.current = false;
      if (mounted.current) setUploading(false);
    }
  }

  function navigateTabs(event: KeyboardEvent<HTMLDivElement>) {
    const index = tabs.indexOf(tab);
    let next: number;
    switch (event.key) {
      case 'ArrowLeft': next = (index + tabs.length - 1) % tabs.length; break;
      case 'ArrowRight': next = (index + 1) % tabs.length; break;
      case 'Home': next = 0; break;
      case 'End': next = tabs.length - 1; break;
      default: return;
    }
    event.preventDefault();
    setTab(tabs[next]);
    event.currentTarget.querySelectorAll('button')[next]?.focus();
  }

  return (
    <main className="p-8">
      <header className="mb-6 flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-3xl">Wardrobe</h1>
        <button type="button" className={quietButton} disabled={loadingProfile || uploading} onClick={() => void refreshProfile()}>Refresh profile</button>
      </header>
      <div className="grid grid-cols-2 items-start gap-6">
        <WardrobePreview
          account={account}
          previewModel={tab === 'Skins' && variant ? variant === 'classic' ? 'default' : 'slim' : undefined}
          officialCape={visibleCape && { name: visibleCape.alias, url: minecraftTextureUrl(visibleCape.url) }}
          showBack={visibleCape !== undefined && visibleCape.id === officialPreviewId}
        />
        <section className="bg-glass min-w-0 rounded-panel p-4 shadow-card" aria-label="Wardrobe options">
          <div role="tablist" aria-label="Wardrobe categories" className="flex flex-wrap gap-1 border-b border-ink/10 pb-3" onKeyDown={navigateTabs}>
            {tabs.map((label, index) => (
              <button type="button" key={label} id={`wardrobe-tab-${index}`} role="tab" aria-selected={tab === label}
                aria-controls="wardrobe-panel" tabIndex={tab === label ? 0 : -1} onClick={() => setTab(label)}
                className={`interactive-transition rounded-md px-3 py-2 text-sm font-semibold ${tab === label ? 'bg-accent-emerald/15 text-accent-emerald' : 'text-secondary hover:bg-ink/10 hover:text-primary'}`}>
                {label}
              </button>
            ))}
          </div>

          <div id="wardrobe-panel" role="tabpanel" aria-labelledby={`wardrobe-tab-${tabs.indexOf(tab)}`} className="pt-4">
            {profileError && <p role="alert" className="mb-4 text-sm text-danger">{profileError}</p>}
            {tab === 'Skins' && (
              <div className="space-y-5">
                <div className="flex items-center justify-between gap-3 rounded-card border border-ink/10 bg-ink/5 px-4 py-3">
                  <div className="flex min-w-0 items-center gap-3">
                    <AccountAvatar size={32} uuid={account.uuid} refreshKey={account.avatarUpdatedAt} uploadedAvatar={account.uploadedSkin?.avatar} />
                    <div className="min-w-0">
                      <h2 className="text-lg">Current skin</h2>
                      <p className="truncate text-sm text-secondary">{account.username}</p>
                    </div>
                  </div>
                  {currentVariant && <span className="rounded-pill bg-accent-emerald/15 px-3 py-1 text-xs font-semibold capitalize text-accent-emerald">{currentVariant}</span>}
                </div>
                <form className="grid gap-3" onSubmit={(event) => void uploadSkin(event)}>
                  <label className="grid gap-1.5 text-sm font-semibold">
                    Variant
                    <select value={selectedVariant} disabled={uploading} onChange={(event) => setVariant(event.target.value as SkinVariant)} className="interactive-transition w-full rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm hover:border-ink/20 [&_option]:bg-panel">
                      <option value="classic">Classic</option>
                      <option value="slim">Slim</option>
                    </select>
                  </label>
                  <div className="flex flex-wrap items-center gap-3">
                    <button type="button" className={quietButton} disabled={picking || uploading} onClick={() => void chooseSkin()}>
                      <span className="inline-flex items-center gap-2"><Upload size={16} aria-hidden="true" />{path ? 'Change file' : 'Upload Skin'}</span>
                    </button>
                    {path && (
                      <button type="submit" className={primaryButton} disabled={picking || uploading}>
                        {uploading && <LoaderCircle size={16} className="motion-safe:animate-spin" aria-hidden="true" />}
                        {uploading ? 'Uploading…' : 'Upload'}
                      </button>
                    )}
                  </div>
                  {path && <p title={path.split(/[\\/]/).pop()} className="truncate text-sm text-secondary">{path.split(/[\\/]/).pop()}</p>}
                  {skinError && <p role="alert" className="break-words text-sm text-danger">{skinError}</p>}
                </form>
              </div>
            )}
            {tab === 'Official Capes' && (
              <>
                <p className="mb-4 text-sm text-secondary">Try on the official capes from your Minecraft account here.</p>
                {loadingProfile && !profile && <p role="status" className="text-sm text-secondary">Loading official capes…</p>}
                {profile && official.length === 0 && <p className="text-sm text-secondary">This Minecraft profile has no official capes.</p>}
                <ul className="space-y-2">
                  {official.map((cape) => {
                    const tryingOn = officialPreviewId === cape.id;
                    const texture = minecraftTextureUrl(cape.url);
                    return (
                      <CapeCard key={cape.id} name={cape.alias} detail={cape.state === 'ACTIVE' ? 'Active on Minecraft' : undefined}
                        action={tryingOn ? 'Previewing' : 'Preview'} disabled={tryingOn}
                        onSelect={() => setOfficialPreviewId(cape.id)}>
                        {texture && <img src={texture} alt="" loading="lazy" onError={(event) => { event.currentTarget.hidden = true; }} className="absolute -left-[10%] -top-[6.25%] h-[200%] w-[640%] max-w-none [image-rendering:pixelated]" />}
                      </CapeCard>
                    );
                  })}
                </ul>
              </>
            )}
          </div>
        </section>
      </div>
      {createPortal(
        <div role="status" aria-atomic="true" className="pointer-events-none fixed bottom-[5.5rem] right-6 z-20">
          {toast && <p className="flex items-center gap-2 rounded-card border border-ink/10 bg-panel px-4 py-3 text-sm font-semibold text-primary shadow-elevated"><Check size={16} className="text-success" aria-hidden="true" />{toast.message}</p>}
        </div>,
        document.body,
      )}
    </main>
  );
}

function CapeCard({ name, detail, action, disabled, onSelect, children }: {
  name: string; detail?: string; action: string; disabled: boolean; onSelect: () => void; children?: ReactNode;
}) {
  return (
    <li className="flex items-center gap-3 rounded-card border border-ink/10 bg-ink/5 p-3">
      <div className="relative grid aspect-[5/8] w-9 shrink-0 place-items-center overflow-hidden rounded-md bg-window text-secondary" aria-hidden="true">
        <Shirt size={17} />{children}
      </div>
      <div className="min-w-0 flex-1">
        <h3 className="break-words text-base leading-tight">{name}</h3>
        {detail && <p className="mt-1 text-xs text-secondary">{detail}</p>}
      </div>
      <button type="button" onClick={onSelect} disabled={disabled} className={quietButton} aria-label={`${action} ${name}`}>{action}</button>
    </li>
  );
}
