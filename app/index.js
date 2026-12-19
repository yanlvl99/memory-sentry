// Memory Sentry Custom App entry point: mounts the dashboard and guards the bundle.

const MSS_TOKEN = '__MSS_TOKEN__';

function render() {
  // Sem literal do placeholder: o replace global quebraria o guard.
  if (MSS_TOKEN.startsWith('__MSS')) {
    console.error('[Memory Sentry] Installer did not substitute the access token. Reinstall the official MSI.');
    return null;
  }
  if (typeof h !== 'function' || !window.MSS) {
    console.error('[Memory Sentry] App bundle is incomplete. Run "spicetify apply" and reopen the app.');
    return null;
  }
  return h(MSSApp, {});
}
