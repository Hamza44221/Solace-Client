import { invoke, isTauri } from '@tauri-apps/api/core';
import { Play, Plus, RefreshCw, Server, Trash2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { navPath } from '../data/nav';
import type { GameLaunch } from '../hooks/useGameLaunch';

type SavedServer = { name: string; address: string };
type ServerStatus = { motd: string; onlinePlayers: number | null; maxPlayers: number | null; latencyMs: number };
type ServerEntry = SavedServer & { initialStatus?: ServerStatus | null };

const storageKey = 'solace.servers';
const numberFormat = new Intl.NumberFormat();
const inputStyle = 'interactive-transition w-full min-w-0 rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm text-primary hover:border-ink/20';
const primaryButton = 'interactive-transition inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-md bg-accent-emerald px-3.5 py-2 text-sm font-bold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50';
const iconButton = 'interactive-transition grid size-9 shrink-0 place-items-center rounded-md text-secondary enabled:hover:bg-ink/10 enabled:hover:text-primary disabled:opacity-50';

function readServers(): SavedServer[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(storageKey) ?? '[]');
    return Array.isArray(value)
      ? value.filter((entry): entry is SavedServer => typeof entry?.name === 'string' && typeof entry?.address === 'string' && !!entry.address.trim())
      : [];
  } catch {
    return [];
  }
}

function saveServers(servers: SavedServer[]) {
  localStorage.setItem(storageKey, JSON.stringify(servers.map(({ name, address }) => ({ name, address }))));
}

function ping(address: string) {
  return invoke<ServerStatus | null>('ping_server', { ip: address });
}

export default function Servers({ game }: { game: GameLaunch }) {
  const [servers, setServers] = useState<ServerEntry[]>(readServers);
  const [name, setName] = useState('');
  const [address, setAddress] = useState('');
  const [error, setError] = useState('');
  const [adding, setAdding] = useState(false);
  const submitting = useRef(false);
  const { selectedInstance, progress } = game;
  const gameBusy = progress.phase === 'launching' || progress.phase === 'running';

  async function addServer(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current) return;
    const entry = { name: name.trim(), address: address.trim() };
    if (!entry.name || !entry.address) {
      setError('Enter a server name and address.');
      return;
    }
    if (servers.some((server) => server.address.toLowerCase() === entry.address.toLowerCase())) {
      setError('This server is already saved.');
      return;
    }
    submitting.current = true;
    setAdding(true);
    setError('');
    try {
      const initialStatus = await ping(entry.address);
      saveServers([...readServers(), entry]);
      setServers((current) => [...current, { ...entry, initialStatus }]);
      setName('');
      setAddress('');
    } catch (failure) {
      setError(typeof failure === 'string' ? failure : 'Could not save this server.');
    } finally {
      submitting.current = false;
      setAdding(false);
    }
  }

  function removeServer(addressToRemove: string) {
    setError('');
    const remaining = servers.filter((server) => server.address !== addressToRemove);
    try {
      saveServers(remaining);
      setServers(remaining);
    } catch {
      setError('Could not remove this server.');
    }
  }

  return (
    <main className="p-8">
      <h1 className="mb-5 text-3xl">Servers</h1>
      <form onSubmit={(event) => void addServer(event)} className="bg-glass grid grid-cols-[1fr_1.2fr_auto] items-end gap-3 rounded-panel p-4 shadow-card">
        <label className="grid min-w-0 gap-1.5 text-sm font-semibold">
          Server name
          <input className={inputStyle} required maxLength={70} value={name} disabled={adding}
            onChange={(event) => setName(event.target.value)} placeholder="My server" />
        </label>
        <label className="grid min-w-0 gap-1.5 text-sm font-semibold">
          Server address
          <input className={inputStyle} required maxLength={260} value={address} disabled={adding} autoCapitalize="none" spellCheck={false}
            onChange={(event) => setAddress(event.target.value)} placeholder="play.example.com" />
        </label>
        <button type="submit" disabled={adding || !isTauri()} className={primaryButton}>
          <Plus size={16} aria-hidden="true" /> {adding ? 'Checking…' : 'Add Server'}
        </button>
      </form>
      {error && <p className="mt-3 text-sm text-danger" role="alert">{error}</p>}
      <div className="mb-3 mt-6 flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-xl">Saved servers</h2>
        <p className="text-sm text-secondary">
          {selectedInstance
            ? <>Quick Join uses <span className="font-semibold text-primary">{selectedInstance.name}</span></>
            : <Link to={navPath('instances')} className="text-accent-emerald hover:underline">Choose an instance to join a server</Link>}
        </p>
      </div>
      {progress.message && <p role={progress.phase === 'error' ? 'alert' : 'status'}
        className={`mb-3 text-sm ${progress.phase === 'error' ? 'text-danger' : 'text-secondary'}`}>{progress.message}</p>}
      {servers.length > 0 ? (
        <ul className="grid gap-3" aria-label="Saved servers">
          {servers.map((server) => (
            <ServerRow key={server.address} server={server} disabled={gameBusy || (game.signedIn && !selectedInstance)}
              onJoin={() => void game.launch(selectedInstance?.id, server.address)} onRemove={() => removeServer(server.address)} />
          ))}
        </ul>
      ) : <p className="bg-glass rounded-panel p-5 text-sm text-secondary">Add a Java Edition server to check its status and join it.</p>}
    </main>
  );
}

function ServerRow({ server, disabled, onJoin, onRemove }: { server: ServerEntry; disabled: boolean; onJoin: () => void; onRemove: () => void }) {
  const [status, setStatus] = useState<ServerStatus | null | undefined>(server.initialStatus);
  const [request, setRequest] = useState(0);
  const checking = status === undefined;

  useEffect(() => {
    if (request === 0 && server.initialStatus !== undefined) return;
    let active = true;
    void ping(server.address).then(
      (result) => { if (active) setStatus(result); },
      () => { if (active) setStatus(null); },
    );
    return () => { active = false; };
  }, [request, server.address, server.initialStatus]);

  return (
    <li className="bg-glass flex min-w-0 items-start gap-3 rounded-card p-4 shadow-card">
      <span className="grid size-10 shrink-0 place-items-center rounded-md bg-accent-emerald/10 text-accent-emerald">
        <Server size={19} aria-hidden="true" />
      </span>
      <div className="min-w-0 flex-1">
        <h3 className="break-words text-lg leading-tight">{server.name}</h3>
        <p className="break-all text-sm text-secondary">{server.address}</p>
        <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs font-semibold text-secondary" aria-live="polite">
          <span className={`size-2 rounded-full ${checking ? 'bg-secondary' : status ? 'bg-success' : 'bg-red-500'}`} aria-hidden="true" />
          {checking ? 'Checking…' : status ? 'Online' : 'Offline'}
          {status && (
            <>
              {status.onlinePlayers !== null && status.maxPlayers !== null && (
                <span>{numberFormat.format(status.onlinePlayers)} / {numberFormat.format(status.maxPlayers)} players</span>
              )}
              <span>{numberFormat.format(status.latencyMs)} ms</span>
            </>
          )}
        </p>
        {status?.motd && <p className="mt-2 whitespace-pre-line break-words text-sm text-secondary">{status.motd}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-1">
        <button type="button" className={primaryButton} disabled={disabled} onClick={onJoin}>
          <Play size={15} aria-hidden="true" /> Quick Join
        </button>
        <button type="button" className={iconButton} title="Refresh status" aria-label={`Refresh ${server.name}`} disabled={checking}
          onClick={() => { setStatus(undefined); setRequest((current) => current + 1); }}>
          <RefreshCw size={16} aria-hidden="true" className={checking ? 'motion-safe:animate-spin' : undefined} />
        </button>
        <button type="button" className={iconButton} title="Remove server" aria-label={`Remove ${server.name}`} onClick={onRemove}>
          <Trash2 size={16} aria-hidden="true" />
        </button>
      </div>
    </li>
  );
}
