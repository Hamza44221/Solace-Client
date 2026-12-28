import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';

type ServerStatus = {
  displayName: string | null;
  motd: string | null;
  onlinePlayers: number | null;
  maxPlayers: number | null;
  smallImage: string | null;
};
type ActiveServer = { address: string; displayName: string | null };
const clientId = import.meta.env.VITE_SOLACE_DISCORD_CLIENT_ID?.trim();
const canUseDiscord = Boolean(clientId && /^\d{17,20}$/.test(clientId));
const playerNumber = new Intl.NumberFormat('en-US');
const refreshMs = 45_000;
const ipcRetryMs = 15_000;

function assetKeys() {
  const keys = new Map<string, string>();
  try {
    const custom: unknown = JSON.parse(import.meta.env.VITE_SOLACE_DISCORD_SERVER_ASSETS || '{}');
    if (custom && typeof custom === 'object' && !Array.isArray(custom)) {
      for (const [address, key] of Object.entries(custom)) {
        if (typeof key === 'string' && /^[a-z0-9_-]{1,64}$/.test(key)) keys.set(address.trim().toLowerCase(), key);
      }
    }
  } catch {
    // An invalid optional override does not prevent Discord presence.
  }
  return keys;
}

const serverAssets = assetKeys();
const limit = (text: string) => Array.from(text).slice(0, 128).join('');

function assetKey(address: string) {
  const value = address.toLowerCase();
  const host = value.replace(/:\d+$/, '');
  let suffix = host;
  if (serverAssets.has(value)) return serverAssets.get(value);
  while (suffix) {
    if (serverAssets.has(suffix)) return serverAssets.get(suffix);
    const dot = suffix.indexOf('.');
    if (dot === -1) break;
    suffix = suffix.slice(dot + 1);
  }
  return undefined;
}

function serverName(server: ActiveServer, status?: ServerStatus) {
  const host = server.address.match(/^\[([^\]]+)\]/)?.[1] ?? server.address.replace(/:\d+$/, '');
  const connectedHost = new RegExp(`(?<![\\w-])${host.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\w-])`, 'gi');
  const line = status?.motd?.replace(/§[0-9a-fk-orx]/gi, '').split(/\r?\n/)
    .map(line => line.replace(/[\p{Cc}\p{Cf}]/gu, '')
      .replace(connectedHost, '')
      .replace(/https?:\/\/\S+/gi, '')
      .replace(/\b(?:[\da-z_-]+\.)+[a-z]{2,}(?::\d+)?\b/gi, '')
      .replace(/\b(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?\b/g, '')
      .replace(/\[?(?:[\da-f]{0,4}:){2,}[\da-f:.]+\]?(?::\d+)?/gi, '')
      .replace(/\s+/g, ' ').trim())
    .find(line => /[\p{L}\p{N}]/u.test(line));
  return limit(server.displayName || status?.displayName || line || 'Minecraft server');
}

function getStatus(ip: string) {
  return invoke<ServerStatus>('discord_server_status', { ip, clientId, assetKey: assetKey(ip) });
}

function trace(event: string, data: Record<string, unknown>) {
  void invoke('discord_rpc_trace', { event, data }).catch(() => {});
}

function traceError(operation: string, error: unknown) {
  trace('ipc-error', { operation, error: error instanceof Error ? error.message : String(error) });
}

export function useDiscordPresence(enabled: boolean) {
  const request = useRef(Promise.resolve());
  const connected = useRef(false);
  const rejectedIcon = useRef<string | undefined>(undefined);
  const [server, setServer] = useState<ActiveServer | null>(null);
  const address = server?.address;
  const [lastStatus, setLastStatus] = useState<{ address: string; status: ServerStatus }>();

  useEffect(() => {
    if (!isTauri() || !canUseDiscord || !enabled) return;
    let active = true;
    let revision = 0;
    async function refresh() {
      const current = ++revision;
      try {
        const result = await invoke<ActiveServer | null>('get_active_server');
        if (active && current === revision) setServer(result);
      } catch (error) {
        if (active && current === revision) {
          setServer(null);
          trace('detection-error', { operation: 'get_active_server', error: String(error) });
        }
      }
    }
    const subscription = listen('game-server-changed', () => void refresh());
    void subscription.then(refresh, (error: unknown) => {
      trace('detection-error', { operation: 'listen', error: String(error) });
      void refresh();
    });
    const timer = window.setInterval(() => void refresh(), 2000);
    return () => {
      active = false;
      void subscription.then(unlisten => unlisten(), () => {});
      window.clearInterval(timer);
      setServer(null);
      setLastStatus(undefined);
    };
  }, [enabled]);

  useEffect(() => {
    if (!enabled || !address) return;
    const target = address;
    let active = true;
    let refreshing = false;
    async function update() {
      if (refreshing) return;
      refreshing = true;
      try {
        const status = await getStatus(target);
        if (active) setLastStatus({ address: target, status });
      } catch (error) {
        if (active) trace('detection-error', { operation: 'discord_server_status', error: String(error) });
      } finally {
        refreshing = false;
      }
    }
    void update();
    const timer = window.setInterval(() => void update(), refreshMs);
    return () => { active = false; window.clearInterval(timer); };
  }, [address, enabled]);

  const status = address && lastStatus?.address === address ? lastStatus.status : undefined;
  const smallImage = status?.smallImage || undefined;
  const details = server ? serverName(server, status) : undefined;
  const players = status?.onlinePlayers;
  const max = status?.maxPlayers;
  let state: string | undefined;
  if (players != null) {
    const count = playerNumber.format(players);
    state = limit(max && max >= players
      ? `${count} / ${playerNumber.format(max)} players`
      : `${count} ${players === 1 ? 'player' : 'players'}`);
  }

  useEffect(() => {
    if (!isTauri() || !canUseDiscord) return;
    let current = true;
    let pending = false;
    async function publish(image?: string) {
      await invoke('plugin:discordrpc|set_activity', {
        activity: {
          details, state, activityType: 'playing', statusDisplayType: details ? 'details' : 'name',
          assets: {
            largeImage: 'solace-logo', largeText: 'Solace Client',
            ...(image && { smallImage: image, smallText: details }),
          },
        },
      });
      trace('payload-sent', {
        type: 0, details, state,
        assets: {
          large_image: 'solace-logo', large_text: 'Solace Client',
          ...(image && { small_image: image, small_text: details }),
        },
      });
    }
    async function disconnect() {
      connected.current = false;
      rejectedIcon.current = undefined;
      await invoke('plugin:discordrpc|disconnect').catch(error => traceError('disconnect', error));
    }
    function send() {
      if (!current || pending) return;
      pending = true;
      request.current = request.current.then(async () => {
        if (!current) return;
        if (!enabled) return disconnect();
        if (!connected.current) {
          try {
            await invoke('plugin:discordrpc|connect', { clientId });
            connected.current = true;
            trace('ipc-connected', {});
          } catch (error) {
            traceError('connect', error);
            return;
          }
        }
        if (!current) return;
        const image = rejectedIcon.current === smallImage ? undefined : smallImage;
        try {
          await publish(image);
        } catch (error) {
          traceError('set_activity', error);
          if (image && current) {
            try {
              await publish();
              rejectedIcon.current = image;
              return;
            } catch (fallbackError) {
              traceError('set_activity_without_icon', fallbackError);
            }
          }
          await disconnect();
        }
      }).finally(() => { pending = false; });
    }
    send();
    const timer = enabled ? window.setInterval(send, ipcRetryMs) : undefined;
    return () => { current = false; window.clearInterval(timer); };
  }, [enabled, address, details, state, smallImage]);
}
