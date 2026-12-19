// Spicetify entry point. build.mjs wraps this bundle with the token declaration
// the installer substitutes and a top-level render() Spicetify can call.

import { tokenInstalled } from "./api";
import { App, NoticePanel } from "./app";
import { t } from "./i18n";
import { h, React, type ReactElement } from "./react";

export function render(): ReactElement | null {
  if (!React) {
    console.error("[Memory Sentry] React unavailable.");
    return null;
  }
  if (!tokenInstalled()) {
    console.error("[Memory Sentry] Installer incomplete.");
    return h(
      "main",
      { className: "mss-page" },
      h(NoticePanel, { title: t.tokenMissingTitle, body: t.tokenMissingBody }),
    );
  }
  return h(App, null);
}
