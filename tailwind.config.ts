import type { Config } from 'tailwindcss';

function themeColor(name: string) {
  return `color-mix(in srgb, var(--color-${name}) calc(<alpha-value> * 100%), transparent)`;
}

export default {
  darkMode: 'selector',
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    boxShadow: {
      card: 'var(--shadow-card)',
      elevated: 'var(--shadow-elevated)',
      overlay: 'var(--shadow-overlay)',
    },
    extend: {
      colors: {
        window: themeColor('window'),
        panel: themeColor('panel'),
        primary: themeColor('primary'),
        secondary: themeColor('secondary'),
        neutral: themeColor('neutral'),
        ink: themeColor('ink'),
        'accent-emerald': themeColor('accent-emerald'),
        'accent-emerald-hover': themeColor('accent-emerald-hover'),
        'accent-brass': themeColor('accent-brass'),
        action: themeColor('action'),
        danger: themeColor('danger'),
        'panel-elevated': themeColor('panel-elevated'),
        subtle: themeColor('subtle'),
        success: themeColor('success'),
      },
      borderRadius: {
        card: 'var(--radius-card)',
        panel: 'var(--radius-panel)',
        pill: 'var(--radius-pill)',
      },
      fontFamily: {
        heading: ['var(--font-heading)', 'sans-serif'],
        sans: ['var(--font-body)', 'sans-serif'],
      },
    },
  },
} satisfies Config;
