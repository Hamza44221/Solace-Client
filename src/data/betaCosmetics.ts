export const cosmeticTypes = ['Capes', 'Wings', 'Auras'] as const;
export type CosmeticType = typeof cosmeticTypes[number];
export type BetaCosmetic = {
  id: string;
  name: string;
  type: CosmeticType;
  description: string;
  color: string;
  highlight: string;
  price: number;
};

export const betaCosmetics: readonly BetaCosmetic[] = [
  { id: 'evergreen', name: 'Evergreen Cape', type: 'Capes', description: 'Deep green cloth with a brass edge and drifting sparks.', color: '#225a43', highlight: '#e0a84b', price: 0 },
  { id: 'nightfall', name: 'Nightfall Cape', type: 'Capes', description: 'An ink-blue weave with a moving field of silver stars.', color: '#222f49', highlight: '#b6ccf3', price: 450 },
  { id: 'gilded', name: 'Gilded Wings', type: 'Wings', description: 'Layered bronze feathers with a slow shoulder fold.', color: '#a06c39', highlight: '#f4ca85', price: 550 },
  { id: 'jade', name: 'Jade Wings', type: 'Wings', description: 'Deep jade feather plates with polished edges.', color: '#21725a', highlight: '#92e1c4', price: 600 },
  { id: 'firefly', name: 'Firefly Aura', type: 'Auras', description: 'Warm particles rise around a softly pulsing brass ring.', color: '#c97931', highlight: '#ffda86', price: 250 },
  { id: 'frost', name: 'Frost Aura', type: 'Auras', description: 'Cool particles spiral around the player’s feet.', color: '#739fc1', highlight: '#dcf9ff', price: 300 },
];

export type BetaWallet = { balance: number; owned: string[]; equipped?: string };
const initial = (): BetaWallet => ({ balance: 1500, owned: [] });

export function readBetaWallet(key: string): BetaWallet {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? 'null') as Partial<BetaWallet> | null;
    const balance = value?.balance;
    const ownedIds = value?.owned;
    if (typeof balance !== 'number' || !Number.isSafeInteger(balance) || balance < 0 || balance > 1500 || !Array.isArray(ownedIds)) return initial();
    const owned = betaCosmetics.filter(item => ownedIds.includes(item.id)).map(item => item.id);
    const equipped = value?.equipped;
    return { balance, owned, equipped: equipped && owned.includes(equipped) ? equipped : undefined };
  } catch {
    return initial();
  }
}

export function equipBetaCosmetic(wallet: BetaWallet, item: BetaCosmetic): BetaWallet {
  if (wallet.equipped === item.id) return { ...wallet, equipped: undefined };
  if (wallet.owned.includes(item.id)) return { ...wallet, equipped: item.id };
  if (wallet.balance < item.price) return wallet;
  return { balance: wallet.balance - item.price, owned: [...wallet.owned, item.id], equipped: item.id };
}
