import type { AccountProfile } from './account';

const notchUuid = '069a79f4-44e9-4726-a5be-fca90e38aaf5';
const uuidPattern = /^[0-9a-f]{32}$/i;
const hosts = ['textures.minecraft.net', 'mc-heads.net'];

export type CosmeticSkin = { image: HTMLImageElement; username: string; model?: AccountProfile['skinModel']; fallback: boolean };

export function minecraftTextureUrl(value?: string) {
  if (!value) return;
  try {
    const url = new URL(value);
    if (hosts.includes(url.hostname) && !url.username && !url.password && !url.port && ['http:', 'https:'].includes(url.protocol)) {
      url.protocol = 'https:';
      return url.href;
    }
  } catch {
    // Older sessions can look up the texture by profile ID.
  }
}

export async function loadCosmeticImage(url: string) {
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.src = url;
  let timeout = 0;
  try {
    await Promise.race([
      image.decode(),
      new Promise<never>((_, reject) => {
        timeout = window.setTimeout(() => reject(new Error('Texture request timed out.')), 5500);
      }),
    ]);
    return image;
  } finally {
    window.clearTimeout(timeout);
  }
}

export async function drawUploadedSkin(png: string) {
  const source = `data:image/png;base64,${png}`;
  const image = new Image();
  image.src = source;
  await image.decode();

  // Re-encode only the 64-pixel texture so metadata from the input PNG is not stored.
  const texture = document.createElement('canvas');
  texture.width = image.naturalWidth;
  texture.height = image.naturalHeight;
  const textureContext = texture.getContext('2d');
  textureContext?.drawImage(image, 0, 0);

  const face = document.createElement('canvas');
  face.width = face.height = 8;
  const context = face.getContext('2d');
  context?.drawImage(image, 8, 8, 8, 8, 0, 0, 8, 8);
  context?.drawImage(image, 40, 8, 8, 8, 0, 0, 8, 8);
  return { image: textureContext ? texture.toDataURL('image/png') : source, avatar: context ? face.toDataURL('image/png') : undefined };
}

async function load(account: AccountProfile): Promise<CosmeticSkin> {
  const uuid = account.uuid.replaceAll('-', '');
  const remote = [minecraftTextureUrl(account.skinUrl), uuidPattern.test(uuid) ? `https://mc-heads.net/skin/${uuid}` : undefined]
    .map((value) => {
      if (!value || !account.avatarUpdatedAt) return value;
      const url = new URL(value);
      url.searchParams.set('t', String(account.avatarUpdatedAt));
      return url.href;
    });
  const sources = [account.uploadedSkin?.image, ...remote];
  for (const url of new Set(sources)) {
    if (!url) continue;
    try {
      return { image: await loadCosmeticImage(url), username: account.username, model: account.skinModel, fallback: false };
    } catch {
      // Try the next source before falling back to Notch.
    }
  }
  return { image: await loadCosmeticImage(`https://mc-heads.net/skin/${notchUuid}`), username: 'Notch', fallback: true };
}

let cached: { key: string; skin: Promise<CosmeticSkin> } | undefined;

export function cosmeticProfileKey(account: AccountProfile) {
  return JSON.stringify([account.uuid, account.username, account.skinUrl, account.skinModel, account.avatarUpdatedAt]);
}

export function loadCosmeticSkin(account: AccountProfile) {
  const key = cosmeticProfileKey(account);
  if (cached?.key === key) return cached.skin;
  const skin = load(account);
  cached = { key, skin };
  void skin.then((loaded) => {
    if (loaded.fallback && cached?.skin === skin) cached = undefined;
  }, () => {
    if (cached?.skin === skin) cached = undefined;
  });
  return skin;
}
