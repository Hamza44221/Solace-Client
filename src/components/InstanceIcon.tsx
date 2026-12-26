import { Bot, Diamond, Layers, Sprout, Sword } from 'lucide-react';
import { instanceIcons } from '../data/instances';
import type { InstanceIcon } from '../data/instances';

const icons = {
  default: { label: 'Default', image: Layers, color: 'border-accent-emerald/25 bg-accent-emerald/10 text-accent-emerald' },
  grass: { label: 'Grass', image: Sprout, color: 'border-green-500/25 bg-green-500/10 text-green-700 dark:text-green-400' },
  diamond: { label: 'Diamond', image: Diamond, color: 'border-teal-500/25 bg-teal-500/10 text-teal-700 dark:text-teal-300' },
  sword: { label: 'Sword', image: Sword, color: 'border-accent-brass/25 bg-accent-brass/10 text-accent-brass' },
  creeper: { label: 'Creeper', image: Bot, color: 'border-lime-500/25 bg-lime-500/10 text-lime-700 dark:text-lime-400' },
} as const;

export function InstanceIconBadge({ icon = 'default' }: { icon?: InstanceIcon }) {
  const { label, image: Image, color } = icons[icon] ?? icons.default;
  return (
    <span title={label} className={`grid size-9 shrink-0 place-items-center rounded-md border ${color}`}>
      <Image size={18} aria-hidden="true" />
    </span>
  );
}

export function InstanceIconSelect({ icon, onChange, disabled }: {
  icon: InstanceIcon;
  onChange: (icon: InstanceIcon) => void;
  disabled: boolean;
}) {
  return (
    <label className="grid gap-1.5 text-sm font-semibold">
      Instance icon
      <span className="flex items-center gap-2">
        <InstanceIconBadge icon={icon} />
        <select value={icon} disabled={disabled} onChange={(event) => onChange(event.currentTarget.value as InstanceIcon)}
          className="interactive-transition w-full rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm text-primary hover:border-ink/20 [&_option]:bg-panel">
          {instanceIcons.map((id) => <option key={id} value={id}>{icons[id].label}</option>)}
        </select>
      </span>
    </label>
  );
}
