import { Home, Layers, Package, Server, Settings, Shirt, Sparkles } from 'lucide-react';

export const NAV = [
  { id: 'home', label: 'Home', icon: Home, shortcut: '1' },
  { id: 'instances', label: 'Instances', icon: Layers, shortcut: '2' },
  { id: 'wardrobe', label: 'Wardrobe', icon: Shirt, shortcut: '3' },
  { id: 'cosmetics', label: 'Cosmetics', icon: Sparkles, shortcut: '4', badgeSlot: true },
  { id: 'mods', label: 'Mods', icon: Package, shortcut: '5' },
  { id: 'servers', label: 'Servers', icon: Server, shortcut: '7' },
  { id: 'settings', label: 'Settings', icon: Settings, shortcut: '6' },
] as const;

export function navPath(id: (typeof NAV)[number]['id']) {
  return `/${id}`;
}
