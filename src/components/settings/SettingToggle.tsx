type SettingToggleProps = {
  id: string;
  'aria-label'?: string;
  'aria-describedby'?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (value: boolean) => void;
};

export function SettingToggle({ checked, onChange, ...accessibility }: SettingToggleProps) {
  return (
    <button
      {...accessibility}
      type="button"
      role="switch"
      aria-checked={checked}
      onClick={() => onChange(!checked)}
      className={`interactive-transition relative block h-6 w-11 rounded-full border border-transparent enabled:hover:border-ink/30 disabled:opacity-50 ${checked ? 'bg-accent-emerald' : 'bg-ink/10'}`}
    >
      <span
        aria-hidden="true"
        className={`interactive-transition pointer-events-none absolute left-0 top-1/2 size-4 -translate-y-1/2 rounded-full bg-white ${checked ? 'translate-x-5' : 'translate-x-1'}`}
      />
    </button>
  );
}
