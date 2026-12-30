// The theme colours a page is drawn with.

// Approximate: a neutral light and dark palette, not Orca's own values. Good enough to judge layout,
// not to judge contrast against the real theme.
const SHARED = { radius: '6px', 'font-sans': '-apple-system, system-ui, sans-serif', 'font-mono': 'ui-monospace, Menlo, monospace' }
const THEMES = {
  light: {
    ...SHARED,
    background: '#ffffff',
    foreground: '#0a0a0a',
    popover: '#ffffff',
    'popover-foreground': '#0a0a0a',
    primary: '#171717',
    'primary-foreground': '#fafafa',
    secondary: '#f4f4f5',
    'secondary-foreground': '#18181b',
    muted: '#f4f4f5',
    'muted-foreground': '#6b6b73',
    accent: '#e8e8ea',
    'accent-foreground': '#18181b',
    destructive: '#c81e1e',
    'destructive-foreground': '#ffffff',
    border: '#dedee2',
    input: '#d4d4d8',
    ring: '#7a7a85'
  },
  dark: {
    ...SHARED,
    background: '#121212',
    foreground: '#f4f4f5',
    popover: '#1c1c1e',
    'popover-foreground': '#f4f4f5',
    primary: '#e4e4e7',
    'primary-foreground': '#18181b',
    secondary: '#27272a',
    'secondary-foreground': '#f4f4f5',
    muted: '#1f1f22',
    'muted-foreground': '#a1a1aa',
    accent: '#323236',
    'accent-foreground': '#fafafa',
    destructive: '#ff6b6b',
    'destructive-foreground': '#1a0606',
    border: '#2e2e32',
    input: '#3f3f46',
    ring: '#8a8a94'
  }
}

/** Puts the theme where Orca puts it: the variables, and a `light` or `dark` class on `<html>`. */
export function themed(html, theme) {
  const variables = Object.entries(THEMES[theme]).map(([name, value]) => `--orca-${name}: ${value};`)
  return html
    .replace('<html>', `<html class="${theme}">`)
    .replace('<head>', `<head><style>:root { color-scheme: ${theme}; ${variables.join(' ')} }</style>`)
}
