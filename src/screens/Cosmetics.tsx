import { Sparkles } from 'lucide-react';
import { lazy, Suspense, useState } from 'react';
import type { AccountProfile } from '../data/account';
import { discordInviteUrl, openExternalLink } from '../data/links';

const BetaStore = lazy(() => import('./BetaCosmeticsStore'));

export default function Cosmetics({ account }: { account: AccountProfile | null }) {
  return import.meta.env.VITE_SOLACE_COSMETICS_BETA === '1'
    ? <Suspense fallback={<p role="status" className="p-8 text-sm text-secondary">Loading the cosmetics catalog…</p>}><BetaStore account={account} /></Suspense>
    : <LockedCosmetics />;
}

function LockedCosmetics() {
  const [linkError, setLinkError] = useState(false);

  return (
    <main className="relative isolate grid min-h-full place-items-center overflow-hidden px-6 py-12">
      <section aria-labelledby="cosmetics-title" className="bg-glass relative w-full max-w-xl overflow-hidden rounded-panel px-8 py-12 text-center shadow-overlay sm:p-14">
        <span aria-hidden="true" className="mx-auto mb-4 grid size-12 place-items-center rounded-card border border-neutral bg-panel-elevated text-accent-brass">
          <Sparkles size={24} strokeWidth={1.5} />
        </span>
        <h1 id="cosmetics-title" className="text-balance font-heading text-3xl leading-tight tracking-tight">Cosmetics</h1>
        <p className="mx-auto mt-4 max-w-sm text-pretty text-base leading-relaxed text-secondary">
          The store is closed while I’m working on capes, wings, and auras.
        </p>
        <a
          href={discordInviteUrl}
          target="_blank"
          rel="noreferrer"
          onClick={(event) => {
            setLinkError(false);
            openExternalLink(event, () => setLinkError(true));
          }}
          className="interactive-transition mt-6 inline-flex items-center justify-center gap-2 rounded-md bg-accent-emerald px-4 py-3 text-sm font-semibold text-action hover:bg-accent-emerald-hover"
        >
          <img src="/discord-mark.svg" alt="" className="h-[15px] w-5 shrink-0" />
          Join Discord for Updates
        </a>
        {linkError && <p role="alert" className="mt-3 text-sm text-danger">Could not open Discord in your browser.</p>}
      </section>
    </main>
  );
}
