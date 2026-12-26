import type { ReactNode } from 'react';

type SettingRowProps = {
  htmlFor: string;
  label: string;
  description: string;
  children: ReactNode;
};

export function SettingRow({ htmlFor, label, description, children }: SettingRowProps) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-ink/5 py-4 last:border-0">
      <div className="min-w-0">
        <label htmlFor={htmlFor} className="block text-sm font-semibold text-primary">{label}</label>
        <p id={`${htmlFor}-description`} className="mt-0.5 text-xs text-secondary">{description}</p>
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}
