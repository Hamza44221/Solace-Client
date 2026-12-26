export const loaderLabels = {
  vanilla: 'Vanilla',
  fabric: 'Fabric',
  neoforge: 'NeoForge',
  forge: 'Forge',
} as const;

export type Loader = keyof typeof loaderLabels;
export type MinecraftVersion = { id: string; type: string; loaders: Loader[] };

export function isCatalogVersion(version: string) {
  if (!/^\d+\.\d+(?:\.\d+)?$/.test(version)) return false;
  const [major, minor] = version.split('.').map(Number);
  return major > 1 || (major === 1 && minor >= 14);
}
