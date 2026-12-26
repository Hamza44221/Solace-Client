import { isTauri } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { MouseEvent } from 'react';

function aboutUrl(configured: string | undefined, fallback: string) {
  return configured?.startsWith('https://') ? configured : fallback;
}

export const discordUrl = aboutUrl(import.meta.env.VITE_ASTRA_DISCORD_URL, 'https://discord.com/');
export const discordInviteUrl = 'https://discord.gg/your-invite-link';
export const solaceWebsiteUrl = 'https://solacelauncher.xyz/';

export function openExternalLink(event: MouseEvent<HTMLAnchorElement>, onError: () => void) {
  if (!isTauri()) return;
  event.preventDefault();
  void openUrl(event.currentTarget.href).catch(onError);
}

export const aboutLinks = [
  { label: 'Official website', url: solaceWebsiteUrl },
  { label: 'Discord', url: discordUrl },
  { label: 'GitHub', url: aboutUrl(import.meta.env.VITE_ASTRA_GITHUB_URL, 'https://github.com/') },
  { label: 'Terms of Service', url: aboutUrl(import.meta.env.VITE_ASTRA_TERMS_URL, 'https://www.minecraft.net/en-us/eula') },
];

