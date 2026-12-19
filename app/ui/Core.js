const MSSReact = typeof Spicetify !== 'undefined' ? Spicetify.React : null;
const h = MSSReact ? MSSReact.createElement : null;
const MSS_API = 'http://127.0.0.1:38472';
const MSS_GITHUB_URL = 'https://github.com/yanlvl99/memory-sentry';
const MSS_RELEASES_URL = `${MSS_GITHUB_URL}/releases`;
const MSS_INSTALL_GUIDE_URL = `${MSS_GITHUB_URL}/blob/main/docs/INSTALLATION.md`;
const MSS_LOCALE = (typeof navigator !== 'undefined' && /^pt(?:-|$)/i.test(navigator.language || '')) ? 'pt-BR' : 'en-US';
const MSS_PT = MSS_LOCALE === 'pt-BR';

// Presence marker: the entry point bails when the window global is missing (bundle mismatch).
window.MSS = window.MSS || {};

// Server owns defaults; before its first reply fields stay empty, not guessed.
function MSSNormalizeConfig(raw, previous) {
  const r = (raw && typeof raw === 'object') ? raw : {};
  const prev = previous || {};
  const num = (value, fallback) => (Number(value) > 0 ? Number(value) : fallback);
  const bool = (value, fallback) => (typeof value === 'boolean' ? value : fallback);
  return {
    enabled: bool(r.enabled, prev.enabled),
    hiddenDelaySeconds: num(r.hiddenDelaySeconds, prev.hiddenDelaySeconds),
    refreshIntervalMs: num(r.refreshIntervalMs, prev.refreshIntervalMs),
    optimizeWhenBackground: bool(r.optimizeWhenBackground, prev.optimizeWhenBackground),
    optimizeWhenMinimized: bool(r.optimizeWhenMinimized, prev.optimizeWhenMinimized),
    optimizeWhenHidden: bool(r.optimizeWhenHidden, prev.optimizeWhenHidden),
    policy: r.policy || prev.policy || {}
  };
}
