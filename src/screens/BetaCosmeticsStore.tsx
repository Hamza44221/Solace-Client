import { Check, Coins, Feather, Shirt, Sparkles } from 'lucide-react';
import { useState } from 'react';
import type { AccountProfile } from '../data/account';
import { betaCosmetics, cosmeticTypes, equipBetaCosmetic, readBetaWallet } from '../data/betaCosmetics';
import type { BetaCosmetic, CosmeticType } from '../data/betaCosmetics';
import { BetaCosmeticPreview } from '../components/BetaCosmeticPreview';

const groups = ['All', ...cosmeticTypes] as const;
const shapes = { Capes: Shirt, Wings: Feather, Auras: Sparkles };

export default function BetaCosmeticsStore({ account }: { account: AccountProfile | null }) {
  const walletKey = `solace.cosmetics.beta.${account?.uuid ?? 'guest'}`;
  return <Store key={walletKey} walletKey={walletKey} account={account} />;
}

function Store({ walletKey, account }: { walletKey: string; account: AccountProfile | null }) {
  const [wallet, setWallet] = useState(() => readBetaWallet(walletKey));
  const [filter, setFilter] = useState<'All' | CosmeticType>('All');
  const [selected, setSelected] = useState<BetaCosmetic>(() => betaCosmetics.find(item => item.id === wallet.equipped) ?? betaCosmetics[0]!);
  const [status, setStatus] = useState('');
  const equipped = wallet.equipped === selected.id;
  const owned = wallet.owned.includes(selected.id);
  const visible = betaCosmetics.filter(item => filter === 'All' || item.type === filter);

  function changeFilter(value: typeof filter) {
    setFilter(value);
    if (value !== 'All' && selected.type !== value) {
      const next = betaCosmetics.find(item => item.type === value);
      if (next) setSelected(next);
    }
    setStatus('');
  }

  function purchase() {
    const previous = readBetaWallet(walletKey);
    const updated = equipBetaCosmetic(previous, selected);
    if (updated === previous) {
      setStatus('You need more test coins for this item.');
      return;
    }
    try {
      localStorage.setItem(walletKey, JSON.stringify(updated));
      setWallet(updated);
      setStatus(updated.equipped ? `${selected.name} equipped in the cosmetics preview.` : `${selected.name} unequipped.`);
    } catch {
      setStatus('Could not save your cosmetics.');
    }
  }

  return (
    <main className="p-8">
      <header className="mb-6 flex flex-wrap items-start justify-between gap-4">
        <div>
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="text-3xl">Cosmetics</h1>
            <span className="rounded-pill border border-accent-brass/40 bg-accent-brass/10 px-2.5 py-1 text-xs font-semibold text-accent-brass">Preview</span>
          </div>
          <p className="mt-2 text-sm text-secondary">Try on cosmetics with test coins. Purchases and equipped items stay in this launcher preview.</p>
        </div>
        <p className="flex items-center gap-2 rounded-pill border border-neutral bg-panel px-4 py-2 text-sm font-semibold"><Coins size={16} className="text-accent-brass" aria-hidden="true" /> {wallet.balance.toLocaleString()} test coins</p>
      </header>
      <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,0.94fr)] items-start gap-6">
        <section aria-label="Cosmetics collection" className="min-w-0">
          <div className="mb-4 flex flex-wrap gap-2" aria-label="Filter cosmetics">
            {groups.map(value => (
              <button key={value} type="button" aria-pressed={filter === value} onClick={() => changeFilter(value)}
                className={`interactive-transition rounded-pill border px-3 py-1.5 text-sm font-semibold ${filter === value ? 'border-accent-emerald/50 bg-accent-emerald/15 text-primary' : 'border-neutral bg-panel/60 text-secondary hover:bg-ink/10'}`}>
                {value}
              </button>
            ))}
          </div>
          <div className="grid grid-cols-2 gap-3">
            {visible.map(item => {
              const Icon = shapes[item.type];
              const active = selected.id === item.id;
              return (
                <button key={item.id} type="button" aria-pressed={active} onClick={() => { setSelected(item); setStatus(''); }}
                  className={`bg-glass interactive-transition min-w-0 overflow-hidden rounded-card text-left shadow-card hover:-translate-y-0.5 hover:border-ink/20 ${active ? 'border-selected' : ''}`}>
                  <div className="relative grid h-20 place-items-center overflow-hidden border-b border-ink/10"
                    style={{ background: `radial-gradient(ellipse at 50% 5%, ${item.color}, #0b120f 75%)`, color: item.highlight }}>
                    <Icon size={34} strokeWidth={1.2} aria-hidden="true" />
                    {wallet.equipped === item.id && <span className="absolute right-2 top-2 rounded-pill border border-accent-emerald/30 bg-window/90 px-2 py-1 text-xs text-accent-emerald">Equipped</span>}
                  </div>
                  <div className="p-3">
                    <h2 className="truncate font-heading text-base" title={item.name}>{item.name}</h2>
                    <p className="mt-1 text-xs text-secondary">{wallet.owned.includes(item.id) ? 'Owned' : item.price ? `${item.price} coins` : 'Free'}</p>
                  </div>
                </button>
              );
            })}
          </div>
        </section>
        <section aria-labelledby="beta-preview-heading" className="bg-glass min-w-0 rounded-panel p-4 shadow-card">
          <div className="mb-3">
            <h2 id="beta-preview-heading" className="text-xl">{selected.name}</h2>
            <p className="mt-1 text-sm text-secondary">{selected.description}</p>
          </div>
          <BetaCosmeticPreview item={selected} account={account} />
          <p className="mb-3 mt-2 text-xs text-secondary">Drag to rotate · Scroll to zoom</p>
          <button type="button" onClick={purchase} disabled={!owned && wallet.balance < selected.price}
            className="interactive-transition inline-flex items-center gap-2 rounded-md bg-accent-emerald px-4 py-2 text-sm font-semibold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-50">
            {equipped ? <Check size={16} aria-hidden="true" /> : <Coins size={16} aria-hidden="true" />}
            {equipped ? 'Unequip' : owned || selected.price === 0 ? 'Equip' : `Buy and equip · ${selected.price} coins`}
          </button>
          {!owned && wallet.balance < selected.price && <p className="mt-2 text-xs text-secondary">Not enough test coins.</p>}
          {status && <p role="status" className="mt-2 text-xs text-secondary">{status}</p>}
        </section>
      </div>
    </main>
  );
}
