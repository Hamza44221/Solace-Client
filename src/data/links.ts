import { isTauri } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { MouseEvent } from 'react';

function aboutUrl(configured: string | undefined, fallback: string) {
  const url = configured?.trim();
  return url?.startsWith('https://') ? url : fallback;
}

export const discordInviteUrl = 'https://discord.gg/z94SN8YgHC';
export const discordUrl = aboutUrl(import.meta.env.VITE_SOLACE_DISCORD_URL, discordInviteUrl);
export const solaceWebsiteUrl = 'https://solacelauncher.xyz/';

export function openExternalLink(event: MouseEvent<HTMLAnchorElement>, onError: () => void) {
  if (!isTauri()) return;
  event.preventDefault();
  void openUrl(event.currentTarget.href).catch(onError);
}

export const aboutLinks = [
  { label: 'Official website', url: solaceWebsiteUrl },
  { label: 'Discord', url: discordInviteUrl },
  { label: 'GitHub', url: aboutUrl(import.meta.env.VITE_SOLACE_GITHUB_URL, 'https://github.com/Hamza44221/Solace-Client') },
  { label: 'Terms of Service', url: aboutUrl(import.meta.env.VITE_SOLACE_TERMS_URL, 'https://www.minecraft.net/en-us/eula') },
];
