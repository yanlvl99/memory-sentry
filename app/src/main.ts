// Spicetify entry point. build.mjs wraps this bundle with the token declaration
// the installer substitutes and a top-level render() Spicetify can call.

import { ISSUES_URL, RELEASES_URL, tokenInstalled } from "./api";
import { App } from "./app";
import { t } from "./i18n";
import { h, React, type ReactElement } from "./react";

export function render(): ReactElement | null {
  if (!React) {
    console.error("[Memory Sentry] Spicetify React is not available. Reopen the app.");
    return null;
  }
  if (!tokenInstalled()) {
    console.error(
      "[Memory Sentry] Installer did not substitute the access token. Reinstall the official MSI.",
    );
    return h(
      "main",
      { className: "mss-page" },
      h(
        "section",
        { className: "mss-state mss-state-panel", role: "alert" },
        h("h1", { className: "mss-h2" }, t.tokenMissingTitle),
        h("p", null, t.tokenMissingBody),
        h(
          "div",
          { className: "mss-actions" },
          h(
            "a",
            {
              className: "mss-btn mss-btn-primary",
              href: RELEASES_URL,
              target: "_blank",
              rel: "noopener noreferrer",
              "aria-label": `${t.downloadSetup} (${t.opensNewTab})`,
            },
            t.downloadSetup,
          ),
          h(
            "a",
            {
              className: "mss-btn",
              href: ISSUES_URL,
              target: "_blank",
              rel: "noopener noreferrer",
              "aria-label": `${t.contact} (${t.opensNewTab})`,
            },
            t.contact,
          ),
        ),
      ),
    );
  }
  return h(App, null);
}
