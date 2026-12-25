import { useEffect, useState } from 'react';
import { Moon, Sun } from 'lucide-react';

type Theme = 'system' | 'light' | 'dark';
const isTheme = (value: string | null): value is Theme =>
  value === 'light' || value === 'dark' || value === 'system';

const THEME_EVENT = '1product-theme-change';

function readTheme(storageKey: string): Theme {
  try {
    const saved = localStorage.getItem(storageKey);
    return isTheme(saved) ? saved : 'system';
  } catch {
    return 'system';
  }
}

function applyTheme(theme: Theme, freezeTransitions = false) {
  const doc = document.documentElement;
  if (freezeTransitions) doc.setAttribute('data-theme-switching', '');
  if (theme === 'system') doc.removeAttribute('data-theme');
  else doc.setAttribute('data-theme', theme);
  if (freezeTransitions) {
    // Force style recalc before re-enabling transitions so Light ↔ Dark snaps in 1 frame with zero muddy intermediate fade.
    void doc.offsetHeight;
    doc.removeAttribute('data-theme-switching');
  }
}

function useSyncedTheme(storageKey: string) {
  const [theme, setTheme] = useState<Theme>(() => readTheme(storageKey));

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  useEffect(() => {
    const onSync = (event: Event) => {
      const detail = (event as CustomEvent<{ storageKey: string; theme: Theme }>).detail;
      if (detail?.storageKey === storageKey && isTheme(detail.theme)) {
        setTheme(detail.theme);
      }
    };
    window.addEventListener(THEME_EVENT, onSync);
    return () => window.removeEventListener(THEME_EVENT, onSync);
  }, [storageKey]);

  function choose(value: string) {
    if (!isTheme(value)) return;
    applyTheme(value, true);
    setTheme(value);
    try {
      localStorage.setItem(storageKey, value);
    } catch {
      /* Appearance still works for this session. */
    }
    window.dispatchEvent(new CustomEvent(THEME_EVENT, { detail: { storageKey, theme: value } }));
  }

  return [theme, choose] as const;
}

function useSystemDark() {
  const [dark, setDark] = useState(() =>
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-color-scheme: dark)').matches
      : false,
  );
  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const onChange = () => setDark(mq.matches);
    mq.addEventListener?.('change', onChange);
    return () => mq.removeEventListener?.('change', onChange);
  }, []);
  return dark;
}

/** Full three-state appearance selector (跟随系统 / 浅色 / 深色). */
export function ThemeControl({ storageKey }: { storageKey: string }) {
  const [theme, choose] = useSyncedTheme(storageKey);
  return (
    <label className="im-theme-select">
      <span className="sr-only">外观</span>
      <select aria-label="外观" value={theme} onChange={(event) => choose(event.target.value)}>
        <option value="system">跟随系统</option>
        <option value="light">浅色</option>
        <option value="dark">深色</option>
      </select>
    </label>
  );
}

/** Direct one-click light/dark icon toggle for the sidebar footer (no popup menu). */
export function ThemeToggle({ storageKey }: { storageKey: string }) {
  const [theme, choose] = useSyncedTheme(storageKey);
  const systemDark = useSystemDark();
  const isDark = theme === 'dark' || (theme === 'system' && systemDark);
  return (
    <button
      type="button"
      className="im-theme-control"
      aria-label={isDark ? '切换为浅色' : '切换为深色'}
      title={isDark ? '切换为浅色' : '切换为深色'}
      onClick={() => choose(isDark ? 'light' : 'dark')}
    >
      {isDark ? <Sun size={15} aria-hidden="true" /> : <Moon size={15} aria-hidden="true" />}
    </button>
  );
}
