import { ChevronDown } from 'lucide-react';

type SettingSelectProps = {
  id: string;
  'aria-describedby'?: string;
  value: string;
  options: ReadonlyArray<{ value: string; label: string; disabled?: boolean }>;
  onChange: (value: string) => void;
};

export function SettingSelect({ value, options, onChange, ...accessibility }: SettingSelectProps) {
  return (
    <div className="interactive-transition relative rounded-md border border-ink/10 bg-ink/5 hover:border-ink/20 hover:bg-ink/10">
      <select
        {...accessibility}
        value={value}
        onChange={(event) => onChange(event.currentTarget.value)}
        className="interactive-transition block cursor-pointer appearance-none rounded-md bg-transparent py-1.5 pl-3 pr-9 text-sm text-primary"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled} className="bg-panel text-primary">
            {option.label}
          </option>
        ))}
      </select>
      <ChevronDown size={16} aria-hidden="true" className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-secondary" />
    </div>
  );
}
