import { useLayoutEffect, useState } from 'react';
import { useTheme } from '../theme/ThemeProvider';

const colors = [
  { label: 'bg-window', variable: '--color-window', className: 'bg-window' },
  { label: 'bg-panel', variable: '--color-panel', className: 'bg-panel' },
  { label: 'text-primary', variable: '--color-primary', className: 'bg-primary' },
  { label: 'text-secondary', variable: '--color-secondary', className: 'bg-secondary' },
  { label: 'border-neutral', variable: '--color-neutral', className: 'bg-neutral' },
  { label: 'panel-elevated', variable: '--color-panel-elevated', className: 'bg-panel-elevated' },
  { label: 'border-subtle', variable: '--color-subtle', className: 'bg-subtle' },
  { label: 'accent-brass', variable: '--color-accent-brass', className: 'bg-accent-brass' },
  { label: 'accent-emerald-hover', variable: '--color-accent-emerald-hover', className: 'bg-accent-emerald-hover' },
  { label: 'accent-emerald', variable: '--color-accent-emerald', className: 'bg-accent-emerald' },
  { label: 'danger', variable: '--color-danger', className: 'bg-danger' },
  { label: 'success', variable: '--color-success', className: 'bg-success' },
];

const sizes = [
  { label: '16 px', className: 'text-base' },
  { label: '24 px', className: 'text-2xl' },
  { label: '36 px', className: 'text-4xl' },
];

const shadows = [
  { label: 'shadow-card', description: 'Resting surfaces', className: 'shadow-card' },
  { label: 'shadow-elevated', description: 'Raised panels', className: 'shadow-elevated' },
  { label: 'shadow-overlay', description: 'Menus and dialogs', className: 'shadow-overlay' },
];

const radii = [
  { label: 'rounded-card', value: '16 px', className: 'rounded-card' },
  { label: 'rounded-panel', value: '20 px', className: 'rounded-panel' },
  { label: 'rounded-pill', value: '9999 px', className: 'rounded-pill' },
];

export function TokenPreview() {
  const { mode } = useTheme();
  const [hexValues, setHexValues] = useState<string[]>([]);

  useLayoutEffect(() => {
    const style = getComputedStyle(document.documentElement);
    setHexValues(colors.map(({ variable }) => style.getPropertyValue(variable).trim().toUpperCase()));
  }, [mode]);

  return (
    <main className="mx-auto max-w-6xl px-5 pb-20 pt-10 sm:px-8 sm:pt-14">
      <header className="mb-10 flex flex-wrap items-end justify-between gap-5 border-b border-neutral pb-7">
        <div>
          <p className="mb-2 text-sm font-semibold capitalize text-accent-emerald">{mode} theme</p>
          <h1 className="text-4xl tracking-tight sm:text-5xl">Design tokens</h1>
        </div>
        <nav aria-label="Token sections" className="flex flex-wrap gap-2 text-sm font-semibold">
          {['Palette', 'Typography', 'Shadows', 'Surfaces'].map((section) => (
            <a key={section} className="surface-hover rounded-pill px-3.5 py-2" href={`#${section.toLowerCase()}`}>
              {section}
            </a>
          ))}
        </nav>
      </header>

      <div className="space-y-10">
        <section id="palette" aria-labelledby="palette-heading" className="scroll-mt-6">
          <h2 id="palette-heading" className="mb-4 text-2xl">Palette</h2>
          <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4 sm:gap-4">
            {colors.map(({ label, className }, index) => (
              <div key={label} className="rounded-card bg-glass p-2.5 shadow-card">
                <div aria-hidden="true" className={`h-14 rounded-xl border border-neutral/60 ${className}`} />
                <div className="flex flex-wrap items-baseline justify-between gap-x-2 px-1 pb-0.5 pt-2">
                  <dt className="text-sm font-semibold">{label}</dt>
                  <dd className="text-xs text-secondary">{hexValues[index]}</dd>
                </div>
              </div>
            ))}
          </dl>
        </section>

        <section id="typography" aria-labelledby="typography-heading" className="scroll-mt-6">
          <h2 id="typography-heading" className="mb-4 text-2xl">Typography</h2>
          <div className="grid gap-4 md:grid-cols-2">
            <article className="rounded-panel bg-glass p-5 shadow-card sm:p-6">
              <h3 className="text-lg">Bricolage Grotesque</h3>
              <p className="mb-5 text-sm text-secondary">Heading · SemiBold 600</p>
              <ul className="space-y-3">
                {sizes.map(({ label, className }) => (
                  <li key={label} className="grid grid-cols-[3.25rem_1fr] items-baseline gap-2">
                    <span className="text-xs text-secondary">{label}</span>
                    <span className={`font-heading font-semibold ${className}`}>Ready to play</span>
                  </li>
                ))}
              </ul>
            </article>
            <article className="rounded-panel bg-glass p-5 shadow-card sm:p-6">
              <h3 className="text-lg">Nunito</h3>
              <p className="mb-5 text-sm text-secondary">Body · Regular 400 / SemiBold 600</p>
              <ul className="space-y-3">
                {sizes.map(({ label, className }) => (
                  <li key={label} className="grid grid-cols-[3.25rem_1fr] items-baseline gap-2">
                    <span className="text-xs text-secondary">{label}</span>
                    <span className={`font-sans font-normal ${className}`}>
                      Version <span className="font-semibold">1.21.4</span>
                    </span>
                  </li>
                ))}
              </ul>
            </article>
          </div>
        </section>

        <section id="shadows" aria-labelledby="shadows-heading" className="scroll-mt-6">
          <h2 id="shadows-heading" className="mb-4 text-2xl">Shadows</h2>
          <dl className="grid grid-cols-2 gap-4 md:grid-cols-4">
            {shadows.map(({ label, description, className }) => (
              <div key={label} className={`rounded-card border border-neutral bg-panel px-4 pb-4 pt-10 ${className}`}>
                <dt className="font-semibold">{label}</dt>
                <dd className="text-sm text-secondary">{description}</dd>
              </div>
            ))}
          </dl>
        </section>

        <section id="surfaces" aria-labelledby="surfaces-heading" className="scroll-mt-6">
          <h2 id="surfaces-heading" className="mb-4 text-2xl">Surfaces</h2>
          <div className="grid gap-4 md:grid-cols-2">
            <div className="rounded-panel bg-glass p-5 shadow-card sm:p-6">
              <h3 className="mb-4 text-lg">Corner radius</h3>
              <dl className="grid grid-cols-3 gap-2 sm:gap-4">
                {radii.map(({ label, value, className }) => (
                  <div key={label}>
                    <div aria-hidden="true" className={`mb-2 h-12 border border-accent-emerald/40 bg-accent-emerald/10 ${className}`} />
                    <dt className="break-words text-sm font-semibold">{label}</dt>
                    <dd className="text-xs text-secondary">{value}</dd>
                  </div>
                ))}
              </dl>
            </div>
            <div className="rounded-panel bg-glass p-5 shadow-card sm:p-6">
              <h3 className="mb-4 text-lg">Glass on atmosphere</h3>
              <dl className="grid grid-cols-2 gap-3 text-sm">
                <div className="rounded-card bg-glass px-3 py-4">
                  <dt className="font-semibold">bg-glass</dt>
                  <dd className="text-secondary">Resting border</dd>
                </div>
                <div className="rounded-card bg-glass border-selected px-3 py-4">
                  <dt className="font-semibold">border-selected</dt>
                  <dd className="text-secondary">Emerald border</dd>
                </div>
              </dl>
            </div>
          </div>
        </section>
      </div>
    </main>
  );
}
