import { createContext, useCallback, useContext, useLayoutEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { readStoredValue } from '../data/storage';

type Theme = {
  mode: 'dark' | 'light';
  toggleTheme: () => void;
};

const storageKey = 'solace.theme';
const ThemeContext = createContext<Theme | null>(null);

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [mode, setMode] = useState<Theme['mode']>(() => {
    try {
      return readStoredValue(storageKey) === 'light' ? 'light' : 'dark';
    } catch {
      return 'dark';
    }
  });
  const toggleTheme = useCallback(() => setMode((current) => current === 'dark' ? 'light' : 'dark'), []);

  useLayoutEffect(() => {
    const { classList } = document.documentElement;
    classList.toggle('dark', mode === 'dark');
    classList.toggle('light', mode === 'light');
    try {
      localStorage.setItem(storageKey, mode);
    } catch {
      // The active window can still use the selected theme.
    }
  }, [mode]);

  return <ThemeContext value={{ mode, toggleTheme }}>{children}</ThemeContext>;
}

export function useTheme() {
  const theme = useContext(ThemeContext);
  if (!theme) {
    throw new Error('useTheme must be used inside ThemeProvider.');
  }
  return theme;
}
