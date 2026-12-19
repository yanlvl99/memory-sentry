// Dashboard UI. Layout is one column of hairline-separated sections, not cards:
// header (status + contact), resident memory, roles, settings, diagnostics.
// All state comes from the typed contract; this file only renders and forwards
// user intent to the API client.

import {
  clearManualCap,
  fetchStatus,
  INSTALL_GUIDE_URL,
  ISSUES_URL,
  RELEASES_URL,
  saveConfig,
  sendWindowState,
  setManualCap,
  trimProcess,
  trimRole,
} from "./api";
import { ApiError, type Config, type Role, type Status, type Target } from "./contract";
import { errorText, fmt, levelLabel, locale, localizeEvent, reasonLabel, roleLabel, t, windowLabel } from "./i18n";
import { Fragment, h, useEffect, useRef, useState, type ReactElement } from "./react";
import { fetchLatestUpdate, type UpdateInfo } from "./update";

type Connection = "loading" | "online" | "lost" | "missing" | "incompatible";
type Screen = "overview" | "settings" | "diagnostics" | "update";
type TriggerKey = "optimizeWhenBackground" | "optimizeWhenMinimized" | "optimizeWhenHidden";

const ROLE_ORDER: Role[] = ["Main", "Audio", "Renderer", "GPU", "Utility", "Helper", "Crashpad"];
// Categorical process colours, as in a task manager: the bar and the role
// dots share them, so a segment is identifiable without a legend.
const ROLE_COLORS: Record<Role, string> = {
  Main: "#1ed760",
  Audio: "#159a8c",
  Renderer: "#4a7fc9",
  GPU: "#8b6fc7",
  Utility: "#c79a4b",
  Helper: "#c65d6e",
  Crashpad: "#8a8f98",
};

function formatMB(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "—";
  return value.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
}
function residentMB(status: Status, target: Target): number {
  const value = status.memory.privateWorkingSet
    ? target.privateWorkingSetMB
    : target.workingSetMB;
  return value ?? 0;
}
// State is the outcome only; Automatic/Manual mode lives in the limit column.
// A capped process cannot sit above its limit: the Windows working-set cap
// does not allow it, so there is no over-limit state to show.
function stateFor(target: Target): { text: string; tone: string } {
  return target.capped ? { text: t.capped, tone: "on" } : { text: t.notApplied, tone: "" };
}
function roleState(processes: Target[]): { text: string; tone: string } {
  const capped = processes.filter((p) => p.capped).length;
  if (capped === processes.length) return { text: t.capped, tone: "on" };
  if (capped > 0) return { text: t.partlyApplied, tone: "warn" };
  return { text: t.notApplied, tone: "" };
}
function effectiveCapMB(target: Target): number | null {
  return target.tagManualCapMB ?? target.roleManualCapMB;
}
function scopeKey(role: Role, tag?: string): string {
  return tag ? `${role}:${tag}` : role;
}
function extLabel(label: string): string {
  return `${label} (${t.opensNewTab})`;
}
function countValue(count: number): string {
  return fmt(count === 1 ? t.second : t.seconds, { value: count });
}
async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the legacy path.
  }
  try {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  } catch {
    return false;
  }
}

function stored(key: string): string {
  try {
    return window.localStorage.getItem(key) ?? "";
  } catch {
    return "";
  }
}
function store(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Preferences are optional; the session still works.
  }
}

/** Redacted diagnostic for bug reports: no token, paths, PIDs or track names. */
function redactedDiagnostic(status: Status | null): string {
  if (!status) return JSON.stringify({ app: "Memory Sentry", connected: false }, null, 2);
  return JSON.stringify(
    {
      app: "Memory Sentry",
      serverVersion: status.helper.version,
      windowState: status.spotify.windowState,
      config: status.config,
      pressureLevel: status.memory.pressureLevel,
      targets: status.memory.targets.map((target) => ({
        role: target.role,
        residentMB: residentMB(status, target),
        capped: target.capped,
        manual: target.manual,
        limitMB: target.limitMB,
        defaultCapMB: target.defaultCapMB,
      })),
      telemetry: status.telemetry,
      hasLastError: status.lastError.length > 0,
    },
    null,
    2,
  );
}

interface Warning {
  role: Role;
  tag?: string | undefined;
  capMB: number;
  defaultMB: number;
  previousValue: string;
  readyAt: number;
}

export function App(): ReactElement {
  const [status, setStatus] = useState<Status | null>(null);
  const [connection, setConnection] = useState<Connection>("loading");
  const [errorDetail, setErrorDetail] = useState("");
  const [saving, setSaving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [settingsError, setSettingsError] = useState("");
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [manualInputs, setManualInputs] = useState<Record<string, string>>({});
  const [manualInvalid, setManualInvalid] = useState<Record<string, boolean>>({});
  const [expandedRole, setExpandedRole] = useState<Role | null>(null);
  const [warning, setWarning] = useState<Warning | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [screen, setScreen] = useState<Screen>("overview");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateMessage, setUpdateMessage] = useState("");
  const [dismissedUpdate, setDismissedUpdate] = useState(() => stored("mss.dismissedUpdate"));
  const [autoUpdateCheck, setAutoUpdateCheck] = useState(() => stored("mss.updateCheck") !== "0");
  const [debug, setDebug] = useState<boolean>(() => stored("mss.debugMode") === "1");
  const everConnected = useRef(false);
  const origins = useRef(new Map<string, string>());
  const [menu, setMenu] = useState<{ x: number; y: number; target: Target | null; role: Role } | null>(null);
  const menuTrigger = useRef<Element | null>(null);
  const closeMenu = (): void => {
    setMenu(null);
    (menuTrigger.current as HTMLElement | null)?.focus?.();
  };
  useEffect(() => {
    if (!menu) return;
    document.querySelector<HTMLElement>(".mss-menu-item")?.focus();
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape" || event.key === "Tab") closeMenu();
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const items = [...document.querySelectorAll<HTMLElement>(".mss-menu-item")];
        const at = items.indexOf(document.activeElement as HTMLElement);
        items[(at + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [menu !== null]);
  const lastSignature = useRef("");

  const config: Config | null = status?.config ?? null;

  useEffect(() => {
    let alive = true;
    let timer = 0;
    let inFlight = false;
    let failures = 0;
    async function refresh(): Promise<void> {
      try {
        const data = await fetchStatus();
        if (!alive) return;
        const signature = JSON.stringify(data);
        if (signature !== lastSignature.current) {
          lastSignature.current = signature;
          setStatus(data);
        }
        everConnected.current = true;
        failures = 0;
        setConnection("online");
        setErrorDetail("");
      } catch (err) {
        if (!alive) return;
        failures += 1;
        setErrorDetail(err instanceof Error ? err.message : String(err));
        if (err instanceof ApiError && err.kind === "incompatible") setConnection("incompatible");
        else if (everConnected.current) setConnection("lost");
        else setConnection("missing");
      }
    }
    async function tick(): Promise<void> {
      if (inFlight) return;
      inFlight = true;
      if (timer) window.clearTimeout(timer);
      try {
        await refresh();
      } finally {
        inFlight = false;
      }
      if (!alive) return;
      const visible = document.visibilityState !== "hidden";
      const base = visible ? (config?.refreshIntervalMs ?? 1000) : 4000;
      const delay = failures ? Math.min(10000, base * 2 ** Math.min(failures, 4)) : base;
      timer = window.setTimeout(() => void tick(), delay);
    }
    function onVisibility(): void {
      if (document.visibilityState !== "hidden") void tick();
    }
    void tick();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      alive = false;
      if (timer) window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
    // config is read for the poll cadence only; a change restarts the loop once.
  }, [reloadNonce, config?.refreshIntervalMs]);

  useEffect(() => {
    function beacon(): void {
      void sendWindowState(document.hasFocus(), document.visibilityState !== "hidden").catch(
        () => undefined,
      );
    }
    beacon();
    window.addEventListener("focus", beacon);
    window.addEventListener("blur", beacon);
    document.addEventListener("visibilitychange", beacon);
    return () => {
      window.removeEventListener("focus", beacon);
      window.removeEventListener("blur", beacon);
      document.removeEventListener("visibilitychange", beacon);
    };
  }, []);

  async function copyWithFeedback(text: string, success = t.copied): Promise<void> {
    const ok = await copyText(text);
    setNotice({ text: ok ? success : t.copyFailed, error: !ok });
  }

  function cachedUpdate(installed: string): { update: UpdateInfo | null; fresh: boolean } | null {
    try {
      const raw = JSON.parse(stored("mss.updateCache")) as {
        at?: number;
        installed?: string;
        update?: UpdateInfo | null;
      };
      if (raw.installed !== installed || typeof raw.at !== "number") return null;
      return { update: raw.update ?? null, fresh: Date.now() - raw.at < 86400000 };
    } catch {
      return null;
    }
  }

  async function checkUpdate(manual: boolean): Promise<void> {
    if (!status || checkingUpdate) return;
    if (!manual && !autoUpdateCheck) return;
    const installed = status.helper.version;
    const cached = cachedUpdate(installed);
    if (!manual && cached?.fresh) {
      setUpdate(cached.update);
      return;
    }
    setCheckingUpdate(true);
    if (manual) setUpdateMessage("");
    try {
      const found = await fetchLatestUpdate(installed, status.helper.architecture);
      setUpdate(found);
      store("mss.updateCache", JSON.stringify({ at: Date.now(), installed, update: found }));
      if (!found && manual) setUpdateMessage(fmt(t.upToDate, { version: installed }));
    } catch {
      // Offline fallback: the last known result beats no result.
      if (cached) setUpdate(cached.update);
      if (manual) setUpdateMessage(t.updateCheckFailed);
    } finally {
      setCheckingUpdate(false);
    }
  }

  const installedVersion = status?.helper.version;
  useEffect(() => {
    if (installedVersion) void checkUpdate(false);
    // Once per installed version; manual checks live in Settings > About.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [installedVersion, autoUpdateCheck]);

  async function persist(next: Config): Promise<boolean> {
    if (!status) return false;
    const previous = status.config;
    setSaving(true);
    setSettingsError("");
    setStatus((current) => (current ? { ...current, config: next } : current));
    try {
      const saved = await saveConfig(next);
      setStatus((current) => (current ? { ...current, config: saved } : current));
      return true;
    } catch (err) {
      setStatus((current) => (current ? { ...current, config: previous } : current));
      setSettingsError(`${t.saveFailed} ${errorText(err)}`);
      setMessage({ text: `${t.saveFailed} ${errorText(err)}`, error: true });
      return false;
    } finally {
      setSaving(false);
    }
  }

  async function setMode(enabled: boolean): Promise<void> {
    if (!config || saving || connection !== "online" || config.enabled === enabled) return;
    setWarning(null);
    setMessage(null);
    if (await persist({ ...config, enabled })) setNotice({ text: enabled ? t.activated : t.deactivated, error: false });
  }

  function setTrigger(key: TriggerKey, value: boolean): void {
    if (!config) return;
    const active = (["optimizeWhenBackground", "optimizeWhenMinimized", "optimizeWhenHidden"] as TriggerKey[])
      .filter((k) => config[k]).length;
    if (!value && active <= 1) return;
    void persist({ ...config, [key]: value });
  }

  async function runAction(
    action: () => Promise<Status>,
    done: (updated: Status) => string,
  ): Promise<void> {
    setBusy(true);
    setMessage(null);
    try {
      const updated = await action();
      lastSignature.current = JSON.stringify(updated);
      setStatus(updated);
      setMessage({ text: done(updated), error: false });
    } catch (err) {
      setMessage({ text: errorText(err), error: true });
    } finally {
      setBusy(false);
    }
  }

  function applyManual(role: Role, capMB: number, tag?: string): Promise<void> {
    const key = scopeKey(role, tag);
    return runAction(
      () => setManualCap(role, capMB, tag),
      (updated) => {
        setManualInputs((prev) => ({ ...prev, [key]: String(capMB) }));
        const applied = updated.memory.targets.some(
          (x) => x.role === role && (!tag || x.subLabel === tag) && x.capped,
        );
        return applied ? t.limitApplied : t.limitSaved;
      },
    );
  }

  function clearManual(role: Role, defaultMB: number, tag?: string): Promise<void> {
    const key = scopeKey(role, tag);
    return runAction(
      () => clearManualCap(role, tag),
      () => {
        setManualInputs((prev) => ({ ...prev, [key]: String(defaultMB) }));
        return t.limitCleared;
      },
    );
  }

  function commitManual(first: Target, value: string, tag?: string): void {
    const role = first.role;
    const key = scopeKey(role, tag);
    const currentCap = tag ? first.tagManualCapMB : first.roleManualCapMB;
    if (!config || busy || connection !== "online" || !config.enabled) return;
    const origin = origins.current.get(key) ?? String(currentCap ?? first.defaultCapMB);
    origins.current.delete(key);
    if (!value.trim()) {
      setMessage(null);
      setManualInputs((prev) => ({ ...prev, [key]: origin }));
      setManualInvalid((prev) => ({ ...prev, [key]: false }));
      return;
    }
    const capMB = Number(value);
    if (!Number.isInteger(capMB) || capMB < config.policy.minMB || capMB > config.policy.maxMB) {
      setManualInvalid((prev) => ({ ...prev, [key]: true }));
      setMessage({
        text: fmt(t.limitRange, { min: config.policy.minMB, max: config.policy.maxMB }),
        error: true,
      });
      return;
    }
    setManualInvalid((prev) => ({ ...prev, [key]: false }));
    setMessage(null);
    if (capMB === currentCap) return;
    if (capMB < first.defaultCapMB && stored("mss.skipLowLimit") !== "1") {
      setWarning({ role, tag, capMB, defaultMB: first.defaultCapMB, previousValue: origin, readyAt: performance.now() + 5000 });
      return;
    }
    void applyManual(role, capMB, tag);
  }

  function applyDebug(next: boolean): void {
    setDebug(next);
    store("mss.debugMode", next ? "1" : "0");
  }

  const visibleUpdate = update && dismissedUpdate !== update.version ? update : null;
  const effectiveScreen: Screen = screen === "update" && !update ? "overview" : screen;
  const header = h(Header, {
    connection,
    version: status?.helper.version ?? "",
    screen: effectiveScreen,
    updateAvailable: visibleUpdate !== null || effectiveScreen === "update",
    onScreen: setScreen,
    onCopyDiagnostic: () => void copyWithFeedback(redactedDiagnostic(status), t.diagnosticCopied),
  });
  const noticeBanner = notice
    ? h(
        "div",
        {
          className: `mss-banner${notice.error ? " mss-banner-error" : ""}`,
          role: notice.error ? "alert" : "status",
          "aria-live": "polite",
        },
        notice.text,
      )
    : null;
  const panel = (content: ReactElement): ReactElement =>
    h(
      "div",
      {
        role: "tabpanel",
        id: `mss-panel-${effectiveScreen}`,
        "aria-labelledby": `mss-tab-${effectiveScreen}`,
        tabIndex: 0,
      },
      content,
    );

  if (connection === "incompatible" && !status) {
    return h(
      "main",
      { className: "mss-page" },
      header,
      noticeBanner,
      panel(h(NoticePanel, { title: t.incompatibleTitle, body: t.incompatibleBody, detail: errorDetail })),
    );
  }
  if (connection === "missing") {
    return h(
      "main",
      { className: "mss-page" },
      header,
      noticeBanner,
      panel(
        h(OfflinePanel, {
        detail: errorDetail,
        onRetry: () => {
            setConnection("loading");
          setReloadNonce((n) => n + 1);
          },
        }),
      ),
    );
  }
  if (!status || !config) {
    return h(
      "main",
      { className: "mss-page" },
      header,
      noticeBanner,
      panel(
        h(
          "section",
          { className: "mss-loading", role: "status", "aria-live": "polite" },
          h("span", { className: "mss-spinner", "aria-hidden": "true" }),
          t.loading,
        ),
      ),
    );
  }

  const targets = status.memory.targets;
  const totalMB = targets.reduce((sum, target) => sum + residentMB(status, target), 0);
  const cappedCount = targets.filter((target) => target.capped).length;
  const roles = ROLE_ORDER.map((role) => ({
    role,
    processes: targets.filter((target) => target.role === role),
  })).filter((entry) => entry.processes.length > 0);
  const editable = config.enabled && connection === "online" && !busy;

  return h(
    "main",
    { className: "mss-page" },
    header,
    noticeBanner,
    status.lastError
      ? h(
          "div",
          { className: "mss-banner mss-banner-error", role: "alert" },
          localizeEvent(status.lastError),
        )
      : null,
    connection === "lost"
      ? h("div", { className: "mss-banner mss-banner-warn", role: "status" }, t.connectionLost)
      : null,
    connection === "incompatible"
      ? h(
          "div",
          { className: "mss-banner mss-banner-warn", role: "alert" },
          `${t.incompatibleTitle}. ${t.incompatibleBody}`,
        )
      : null,
    visibleUpdate && effectiveScreen !== "update"
      ? h(
          "div",
          { className: "mss-update-bar", role: "status" },
          h("span", { className: "mss-update-dot", "aria-hidden": "true" }),
          h("span", null, fmt(t.updateTitle, { version: visibleUpdate.version })),
          h(
            "button",
            { type: "button", className: "mss-link-btn", onClick: () => setScreen("update") },
            t.viewRelease,
          ),
        )
      : null,
    effectiveScreen === "update" && update
      ? panel(
          h(UpdateScreen, {
            update,
            current: status.helper.version,
            onLater: () => {
              store("mss.dismissedUpdate", update.version);
              setDismissedUpdate(update.version);
              setScreen("overview");
              window.setTimeout(() => document.getElementById("mss-tab-overview")?.focus(), 0);
            },
          }),
        )
      : null,
    effectiveScreen === "overview"
      ? panel(
          h(
            Fragment,
          null,
    h(
      "section",
      { className: "mss-summary", "aria-labelledby": "mss-total-label" },
      h(
        "div",
        null,
        h("div", { id: "mss-total-label", className: "mss-eyebrow" }, t.totalResident),
        h(
          "div",
          { className: "mss-total" },
          targets.length ? `${formatMB(totalMB)} MB` : "—",
        ),
        h(
          "div",
          { className: "mss-summary-meta" },
          `${fmt(t.processes, { count: targets.length })} · ${fmt(t.withLimit, { count: cappedCount })} · ${windowLabel(status.spotify.windowState)}`,
        ),
      ),
      h(Segmented, {
        label: t.modeLabel,
        value: config.enabled ? "enabled" : "disabled",
        disabled: saving || connection !== "online",
        options: [
          { value: "enabled", label: t.enabled },
          { value: "disabled", label: t.disabled },
        ],
        onChange: (value: string) => void setMode(value === "enabled"),
      }),
    ),
    !config.enabled
      ? h(
          "div",
          { className: "mss-banner mss-banner-warn", role: "status" },
          cappedCount
            ? fmt(t.disabledRestoring, { count: cappedCount })
            : t.disabledNote,
        )
      : null,
    targets.length && totalMB > 0
      ? h(
          "div",
          { className: "mss-composition-wrap" },
          h(
            "div",
            { className: "mss-composition-head" },
            h("strong", null, t.composition),
          ),
          h(
            "div",
            { className: "mss-composition", role: "group", "aria-label": t.composition },
            [...targets]
              .sort(
                (a, b) =>
                  ROLE_ORDER.indexOf(a.role) - ROLE_ORDER.indexOf(b.role) ||
                  residentMB(status, b) - residentMB(status, a),
              )
              .map((target) => {
                const mb = residentMB(status, target);
                const pct = Math.round((mb / totalMB) * 100);
                return h("button", {
                  type: "button",
                  key: `${target.pid}:${target.creation}`,
                  className: `mss-seg${expandedRole === target.role ? " mss-seg-active" : ""}`,
                  style: {
                    width: `${Math.max(1.5, (mb / totalMB) * 100)}%`,
                    background: ROLE_COLORS[target.role],
                  },
                  "aria-expanded": expandedRole === target.role,
                  "aria-controls": `mss-role-detail-${target.role}`,
                  "aria-label": `${roleLabel(target.role)}${target.subLabel ? ` ${target.subLabel}` : ""} · ${formatMB(mb)} MB · ${pct}%`,
                  onClick: () =>
                    setExpandedRole(expandedRole === target.role ? null : target.role),
                });
              }),
          ),
        )
      : null,
    targets.length === 0
      ? h("p", { className: "mss-empty", role: "status" }, t.noProcesses)
      : h(
          "section",
          { className: "mss-roles", "aria-labelledby": "mss-roles-title" },
          h(
            "div",
            { className: "mss-roles-head" },
            h("h2", { id: "mss-roles-title", className: "mss-h2" }, t.rolesTitle),
            h("p", { className: "mss-hint" }, t.rolesHint),
          ),
          h(
            "div",
            { className: "mss-role-head", "aria-hidden": "true" },
            h("span", null, t.roleColumn),
            h("span", { className: "mss-num" }, t.memoryColumn),
            h("span", null, t.stateColumn),
            h("span", null, t.limitColumn),
            h("span", null, ""),
          ),
          roles.map((entry) =>
            h(RoleRow, {
              key: entry.role,
              status,
              role: entry.role,
              processes: entry.processes,
              expanded: expandedRole === entry.role,
              editable,
                            menuPid: menu?.target?.pid ?? null,
              busy,
              debug,
              manualInputs,
              manualInvalid,
              policy: config.policy,
              onToggle: () =>
                setExpandedRole(expandedRole === entry.role ? null : entry.role),
              onInput: (key: string, value: string) => {
                setManualInputs((prev) => ({ ...prev, [key]: value }));
                setManualInvalid((prev) => ({ ...prev, [key]: false }));
              },
              onFocusInput: (key: string, origin: string) => {
                if (!origins.current.has(key)) origins.current.set(key, origin);
              },
              onCommit: (target: Target, value: string, tag?: string) =>
                commitManual(target, value, tag),
              onMenu: (x: number, y: number, target: Target | null) => {
                menuTrigger.current = document.activeElement;
                setMenu({
                  x: Math.max(8, Math.min(x, window.innerWidth - 224)),
                  y: Math.max(8, Math.min(y, window.innerHeight - 176)),
                  target,
                  role: entry.role,
                });
              },
              onPin: (valueMB: number, tag?: string) => void applyManual(entry.role, valueMB, tag),
              onClear: (target: Target, tag?: string) =>
                void clearManual(entry.role, target.defaultCapMB, tag),
            }),
          ),
        ),
    message
      ? h(
          "div",
          {
            className: `mss-banner${message.error ? " mss-banner-error" : ""}`,
            role: message.error ? "alert" : "status",
          },
          message.text,
        )
      : null,
            ),
          )
      : null,
    effectiveScreen === "settings"
      ? panel(
          h(
            Fragment,
          null,
    h(Settings, {
      config,
      saving,
      disabled: saving || connection !== "online" || !config.enabled,
      onTrigger: setTrigger,
      onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) =>
        void persist({ ...config, [key]: value }),
    }),
    settingsError
      ? h("div", { className: "mss-banner mss-banner-error", role: "alert" }, settingsError)
      : null,
          h(
      "details",
      { className: "mss-fineprint", open: true },
      h("summary", null, t.safetySummary),
      h("p", null, t.intro),
      h("p", null, t.safety),
    ),
    h(About, {
      version: status.helper.version,
      update,
      checking: checkingUpdate,
      message: updateMessage,
      onCheck: () => void checkUpdate(true),
      onOpenUpdate: () => setScreen("update"),
      autoCheck: autoUpdateCheck,
      onAutoCheck: (next: boolean) => {
        setAutoUpdateCheck(next);
        store("mss.updateCheck", next ? "1" : "0");
      },
    }),
            ),
          )
      : null,
    effectiveScreen === "diagnostics"
      ? panel(
          h(
            Fragment,
          null,
          h(Diagnostics, { status, debug, onDebug: applyDebug, onCopy: (text: string) => void copyWithFeedback(text) }),
            ),
          )
      : null,
    menu
      ? h(
          "div",
          {
            className: "mss-menu-backdrop",
            onClick: closeMenu,
            onContextMenu: (event: { preventDefault: () => void }) => {
              event.preventDefault();
              closeMenu();
            },
          },
          h(
            "div",
            {
              className: "mss-menu",
              "aria-label": t.processActions,
              role: "menu",
              style: { left: `${menu.x}px`, top: `${menu.y}px` },
              onClick: (event: { stopPropagation: () => void }) => event.stopPropagation(),
            },
            menu.target
              ? h("div", { className: "mss-menu-head mss-num" }, `PID ${menu.target.pid}`)
              : null,
            [
              ...(menu.target
                ? [{ label: t.copyPid, run: () => void copyWithFeedback(String(menu.target!.pid)) }]
                : []),
              ...(status.legacyServer
                ? []
                : [
                    ...(menu.target
                      ? [{
                          label: t.trimThis,
                          run: () => void runAction(() => trimProcess(menu.target!.pid, menu.target!.creation), () => t.trimDone),
                        }]
                      : []),
                    {
                      label: fmt(t.trimAllRole, { role: roleLabel(menu.role) }),
                      run: () => void runAction(() => trimRole(menu.role), () => t.trimDone),
                    },
                  ]),
            ].map((item) =>
              h(
                "button",
                {
                  type: "button",
                  key: item.label,
                  role: "menuitem",
                  tabIndex: -1,
                  className: "mss-menu-item",
                  onClick: () => {
                    item.run();
                    closeMenu();
                  },
                },
                item.label,
              ),
            ),
          ),
        )
      : null,
    warning
      ? h(WarningDialog, {
          warning,
          onCancel: () => {
            setManualInputs((prev) => ({ ...prev, [scopeKey(warning.role, warning.tag)]: warning.previousValue }));
            setWarning(null);
          },
          onConfirm: (remember: boolean) => {
            if (remember) store("mss.skipLowLimit", "1");
            setWarning(null);
            void applyManual(warning.role, warning.capMB, warning.tag);
          },
        })
      : null,
  );
}

function Icon(props: { path: string; size?: number }): ReactElement {
  const size = props.size ?? 16;
  return h(
    "svg",
    {
      className: "mss-icon",
      width: size,
      height: size,
      viewBox: "0 0 24 24",
      fill: "none",
      stroke: "currentColor",
      strokeWidth: 1.8,
      strokeLinecap: "round",
      strokeLinejoin: "round",
      "aria-hidden": "true",
      focusable: "false",
    },
    h("path", { d: props.path }),
  );
}

// Official Octicons mark-github path (MIT), drawn at 20px in a 32px target.
function GitHubIcon(): ReactElement {
  return h(
    "svg",
    {
      className: "mss-icon",
      width: 20,
      height: 20,
      viewBox: "0 0 24 24",
      fill: "currentColor",
      "aria-hidden": "true",
      focusable: "false",
    },
    h("path", {
      d: "M12 1C5.923 1 1 5.923 1 12c0 4.867 3.149 8.979 7.521 10.436c.55.096.756-.233.756-.522c0-.262-.013-1.128-.013-2.049c-2.764.509-3.479-.674-3.699-1.292c-.124-.317-.66-1.293-1.127-1.554c-.385-.207-.936-.715-.014-.729c.866-.014 1.485.797 1.691 1.128c.99 1.663 2.571 1.196 3.204.907c.096-.715.385-1.196.701-1.471c-2.448-.275-5.005-1.224-5.005-5.432c0-1.196.426-2.186 1.128-2.956c-.111-.275-.496-1.402.11-2.915c0 0 .921-.288 3.024 1.128a10.2 10.2 0 0 1 2.75-.371c.936 0 1.871.123 2.75.371c2.104-1.43 3.025-1.128 3.025-1.128c.605 1.513.221 2.64.111 2.915c.701.77 1.127 1.747 1.127 2.956c0 4.222-2.571 5.157-5.019 5.432c.399.344.743 1.004.743 2.035c0 1.471-.014 2.654-.014 3.025c0 .289.206.618.756.522C19.851 20.979 23 16.854 23 12c0-6.077-4.922-11-11-11",
    }),
  );
}

// The product mark is its own composition bar on a 32-unit grid: a #252525
// tile (rx 7) with four segments at y 11, height 10, rx 1, widths 8/6/4/2
// and 2-unit gaps. Segment order is Main, Renderer, Audio, Utility —
// descending width, the roles that dominate the Overview bar. The exported
// asset is assets/memory-sentry-mark.svg with the same geometry.
function BrandMark(): ReactElement {
  const segments: [number, number, string][] = [
    [3, 8, ROLE_COLORS.Main],
    [13, 6, ROLE_COLORS.Renderer],
    [21, 4, ROLE_COLORS.Audio],
    [27, 2, ROLE_COLORS.Utility],
  ];
  return h(
    "svg",
    {
      className: "mss-brand-mark",
      width: 32,
      height: 32,
      viewBox: "0 0 32 32",
      "aria-hidden": "true",
      focusable: "false",
    },
    h("rect", { width: 32, height: 32, rx: 7, fill: "#252525" }),
    segments.map(([x, width, fill]) =>
      h("rect", { key: x, x, y: 11, width, height: 10, rx: 1, fill }),
    ),
  );
}

function Segmented(props: {
  label: string;
  idKey?: string;
  value: string;
  disabled: boolean;
  small?: boolean;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}): ReactElement {
  const move = (from: number, delta: number): void => {
    if (props.disabled) return;
    const next = props.options[(from + delta + props.options.length) % props.options.length];
    if (!next) return;
    props.onChange(next.value);
    window.setTimeout(() => {
      document
        .getElementById(`mss-seg-${props.idKey ?? props.label}-${next.value}`)
        ?.focus();
    }, 0);
  };
  return h(
    "div",
    {
      className: `mss-mode${props.small ? " mss-mode-sm" : ""}`,
      role: "radiogroup",
      "aria-label": props.label,
      "aria-disabled": props.disabled || undefined,
    },
    props.options.map((option, index) =>
      h(
        "button",
        {
          type: "button",
          key: option.value,
          role: "radio",
          "aria-checked": props.value === option.value,
          "aria-disabled": props.disabled || undefined,
          tabIndex: props.value === option.value ? 0 : -1,
          id: `mss-seg-${props.idKey ?? props.label}-${option.value}`,
          className: `mss-seg-btn${props.value === option.value ? " mss-on" : ""}${props.disabled ? " mss-disabled" : ""}`,
          onClick: () => {
            if (!props.disabled) props.onChange(option.value);
          },
          onKeyDown: (event: { key: string; preventDefault: () => void }) => {
            if (event.key === "ArrowRight" || event.key === "ArrowDown") {
              event.preventDefault();
              move(index, 1);
            } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
              event.preventDefault();
              move(index, -1);
            }
          },
        },
        option.label,
      ),
    ),
  );
}

function Switch(props: {
  label: string;
  checked: boolean;
  describedBy?: string;
  onChange: (next: boolean) => void;
}): ReactElement {
  return h(
    "div",
    { className: "mss-switch-row" },
    h("span", { className: "mss-muted", "aria-hidden": "true" }, props.checked ? t.on : t.off),
    h(
      "button",
      {
        type: "button",
        className: "mss-switch",
        role: "switch",
        "aria-checked": props.checked,
        "aria-label": props.label,
        "aria-describedby": props.describedBy,
        onClick: () => props.onChange(!props.checked),
      },
      h("span", { className: "mss-switch-knob", "aria-hidden": "true" }),
    ),
  );
}

const NAV: { screen: Screen; label: () => string; icon: string }[] = [
  { screen: "overview", label: () => t.navOverview, icon: "M4 20V10M10 20V4M16 20v-7M22 20H2" },
  { screen: "settings", label: () => t.navSettings, icon: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4v6M9 14v6" },
  { screen: "diagnostics", label: () => t.navDiagnostics, icon: "M3 12h4l2.5-6 4 12L16 12h5" },
];

function Header(props: {
  connection: Connection;
  version: string;
  screen: Screen;
  updateAvailable: boolean;
  onScreen: (screen: Screen) => void;
  onCopyDiagnostic: () => void;
}): ReactElement {
  const label =
    props.connection === "online" ? t.connected
    : props.connection === "lost" ? t.reconnecting
    : props.connection === "loading" ? t.waiting
    : t.unavailable;
  const tone = props.connection === "online" ? "on" : props.connection === "lost" || props.connection === "loading" ? "warn" : "error";
  return h(
    Fragment,
    null,
    h(
      "header",
      { className: "mss-header" },
      h(
        "div",
        { className: "mss-brand" },
        h(BrandMark, null),
        h(
          "div",
          null,
          h("h1", { className: "mss-title" }, t.title),
          props.version
            ? h("div", { className: "mss-subtitle mss-num" }, `v${props.version}`)
            : null,
        ),
      ),
      h(
        "div",
        { className: "mss-header-actions" },
        h(
          "span",
          { className: `mss-status mss-status-${tone}`, role: "status" },
          h("span", { className: "mss-dot", "aria-hidden": "true" }),
          label,
        ),
        h(
          "button",
          { type: "button", className: "mss-link-btn", onClick: props.onCopyDiagnostic },
          t.copyDiagnostic,
        ),
        h(
          "a",
          {
            className: "mss-icon-btn",
            href: ISSUES_URL,
            target: "_blank",
            rel: "noopener noreferrer",
            title: `${t.contact} · ${t.issues}`,
            "aria-label": extLabel(`${t.contact}: ${t.issues}`),
          },
          h(GitHubIcon, null),
        ),
      ),
    ),
    h(
      "nav",
      { className: "mss-nav", role: "tablist", "aria-label": t.title },
      (() => {
        const items = [
          ...NAV,
          ...(props.updateAvailable
            ? [{ screen: "update" as Screen, label: () => t.updateAvailable, icon: "M12 3v12m0 0 4-4m-4 4-4-4M4 19h16" }]
            : []),
        ];
        const select = (index: number): void => {
          const item = items[(index + items.length) % items.length];
          if (!item) return;
          props.onScreen(item.screen);
          window.setTimeout(() => document.getElementById(`mss-tab-${item.screen}`)?.focus(), 0);
        };
        return items.map((item, index) =>
          h(
            "button",
            {
              type: "button",
              key: item.screen,
              id: `mss-tab-${item.screen}`,
              role: "tab",
              "aria-selected": props.screen === item.screen,
              "aria-controls": `mss-panel-${item.screen}`,
              tabIndex: props.screen === item.screen ? 0 : -1,
              className: `mss-tab${props.screen === item.screen ? " mss-tab-on" : ""}`,
              onClick: () => props.onScreen(item.screen),
              onKeyDown: (event: { key: string; preventDefault: () => void }) => {
                if (event.key === "ArrowRight") { event.preventDefault(); select(index + 1); }
                else if (event.key === "ArrowLeft") { event.preventDefault(); select(index - 1); }
                else if (event.key === "Home") { event.preventDefault(); select(0); }
                else if (event.key === "End") { event.preventDefault(); select(items.length - 1); }
              },
            },
            h(Icon, { path: item.icon }),
            item.label(),
            item.screen === "update"
              ? h("span", { className: "mss-tab-dot", "aria-hidden": "true" })
              : null,
          ),
        );
      })(),
    ),
  );
}

function UpdateScreen(props: {
  update: UpdateInfo;
  current: string;
  onLater: () => void;
}): ReactElement {
  const { update } = props;
  const published = update.publishedAt
    ? new Date(update.publishedAt).toLocaleDateString(locale)
    : "";
  return h(
    "section",
    { className: "mss-update", "aria-labelledby": "mss-update-title" },
    h(
      "div",
      { className: "mss-update-head" },
      h(BrandMark, null),
      h(
        "div",
        null,
        h(
          "h2",
          { id: "mss-update-title", className: "mss-h2" },
          fmt(t.updateTitle, { version: update.version }),
        ),
        h(
          "div",
          { className: "mss-hint mss-num" },
          fmt(t.updateBody, { current: props.current }) + (published ? ` · ${published}` : ""),
        ),
      ),
    ),
    update.notes.length
      ? h(
          Fragment,
          null,
          h("h3", { className: "mss-h3" }, t.updateNotes),
          h(
            "ul",
            { className: "mss-update-notes" },
            update.notes.map((note) => h("li", { key: note }, note)),
          ),
        )
      : null,
    h(
      "div",
      { className: "mss-actions" },
      h(
        "a",
        {
          className: "mss-btn mss-btn-primary",
          href: update.downloadUrl,
          target: "_blank",
          rel: "noopener noreferrer",
          "aria-label": extLabel(fmt(t.downloadUpdate, { arch: update.architecture })),
        },
        fmt(t.downloadUpdate, { arch: update.architecture }),
      ),
      h(
        "a",
        {
          className: "mss-btn",
          href: update.url,
          target: "_blank",
          rel: "noopener noreferrer",
          "aria-label": extLabel(t.viewRelease),
        },
        h(GitHubIcon, null),
        t.viewRelease,
      ),
      h("button", { type: "button", className: "mss-btn", onClick: props.onLater }, t.updateLater),
    ),
  );
}

function About(props: {
  version: string;
  update: UpdateInfo | null;
  checking: boolean;
  message: string;
  autoCheck: boolean;
  onAutoCheck: (next: boolean) => void;
  onCheck: () => void;
  onOpenUpdate: () => void;
}): ReactElement {
  const row = (label: string, value: ReactElement | string): ReactElement =>
    h(
      "div",
      { className: "mss-about-row" },
      h("span", { className: "mss-muted" }, label),
      typeof value === "string" ? h("span", { className: "mss-num" }, value) : value,
    );
  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-about-title" },
    h("h2", { id: "mss-about-title", className: "mss-h2" }, t.about),
    h(
      "div",
      { className: "mss-about" },
      row(t.currentVersion, `v${props.version}`),
      row(t.latestVersion, props.update ? `v${props.update.version}` : "—"),
      row(
        t.updates,
        props.update
          ? h(
              "button",
              { type: "button", className: "mss-link-btn mss-num", onClick: props.onOpenUpdate },
              `v${props.update.version} · ${t.updateAvailable}`,
            )
          : h(
              "button",
              {
                type: "button",
                className: `mss-link-btn${props.checking ? " mss-disabled" : ""}`,
                "aria-disabled": props.checking || undefined,
                onClick: () => {
                  if (!props.checking) props.onCheck();
                },
              },
              props.checking ? t.checkingUpdates : t.checkUpdates,
            ),
      ),
      h(
        "div",
        { className: "mss-about-row" },
        h(
          "span",
          null,
          h("span", { className: "mss-muted" }, t.updateAutoCheck),
          h("span", { id: "mss-update-auto-desc", className: "mss-hint" }, t.updateAutoCheckDesc),
        ),
        h(Switch, {
          label: t.updateAutoCheck,
          checked: props.autoCheck,
          describedBy: "mss-update-auto-desc",
          onChange: props.onAutoCheck,
        }),
      ),
      row(
        t.github,
        h(
          "a",
          {
            className: "mss-about-link",
            href: "https://github.com/yanlvl99/memory-sentry",
            target: "_blank",
            rel: "noopener noreferrer",
            "aria-label": extLabel(t.github),
          },
          h(GitHubIcon, null),
          "yanlvl99/memory-sentry",
        ),
      ),
      row(
        t.contact,
        h(
          "a",
          {
            className: "mss-about-link",
            href: ISSUES_URL,
            target: "_blank",
            rel: "noopener noreferrer",
            "aria-label": extLabel(`${t.contact}: ${t.issues}`),
          },
          h(GitHubIcon, null),
          t.issues,
        ),
      ),
    ),
    props.message ? h("div", { className: "mss-banner", role: "status" }, props.message) : null,
  );
}

function NoticePanel(props: { title: string; body: string; detail: string }): ReactElement {
  return h(
    "section",
    { className: "mss-state-panel", role: "alert" },
    h("h2", { className: "mss-h2" }, props.title),
    h("p", null, props.body),
    props.detail ? h("pre", { className: "mss-diag" }, props.detail) : null,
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
          "aria-label": extLabel(t.downloadSetup),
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
          "aria-label": extLabel(t.contact),
        },
        t.contact,
      ),
    ),
  );
}

function OfflinePanel(props: { onRetry: () => void }): ReactElement {
  return h(
    "section",
    { className: "mss-state-panel", role: "alert" },
    h("h2", { className: "mss-h2" }, t.offlineTitle),
    h("p", null, t.offlineLead),
    h("pre", { className: "mss-diag" }, t.statusError),
    h(
      "ol",
      { className: "mss-steps" },
      h("li", null, t.offlineStep1),
      h("li", null, t.offlineStep2),
      h("li", null, t.offlineStep3),
    ),
    h(
      "div",
      { className: "mss-actions" },
      h(
        "button",
        { type: "button", className: "mss-btn mss-btn-primary", onClick: props.onRetry },
        t.retry,
      ),
      h(
        "a",
        {
          className: "mss-btn",
          href: RELEASES_URL,
          target: "_blank",
          rel: "noopener noreferrer",
          "aria-label": extLabel(t.downloadSetup),
        },
        t.downloadSetup,
      ),
      h(
        "a",
        {
          className: "mss-btn",
          href: INSTALL_GUIDE_URL,
          target: "_blank",
          rel: "noopener noreferrer",
          "aria-label": extLabel(t.installGuide),
        },
        t.installGuide,
      ),
    ),
  );
}

interface EditorProps {
  policy: Config["policy"];
  manualInputs: Record<string, string>;
  manualInvalid: Record<string, boolean>;
  onInput: (key: string, value: string) => void;
  onFocusInput: (key: string, origin: string) => void;
  onCommit: (target: Target, value: string, tag?: string) => void;
  onPin: (valueMB: number, tag?: string) => void;
  onClear: (target: Target, tag?: string) => void;
}

interface RoleRowProps extends EditorProps {
  status: Status;
  role: Role;
  processes: Target[];
  expanded: boolean;
  editable: boolean;
  busy: boolean;
  debug: boolean;
  menuPid: number | null;
  onToggle: () => void;
  onMenu: (x: number, y: number, target: Target | null) => void;
}

/** Automatic/Manual editor for one scope: the role, or one tag of it. */
function LimitEditor(props: EditorProps & {
  target: Target;
  shownMB: number;
  tag?: string;
  label: string;
  inheritedLabel: string;
  disabled: boolean;
}): ReactElement {
  const { target, tag } = props;
  const key = scopeKey(target.role, tag);
  const pinnedCap = tag ? target.tagManualCapMB : target.roleManualCapMB;
  const pinned = pinnedCap !== null;
  const inputId = `mss-limit-${key.replace(/[^A-Za-z0-9_-]/g, "-")}-${target.pid}`;
  const invalid = props.manualInvalid[key] ?? false;
  return h(
    "span",
    { className: "mss-limit-editor" },
    h(Segmented, {
      label: props.label,
      idKey: inputId,
      value: pinned ? "manual" : "automatic",
      disabled: props.disabled,
      small: true,
      options: [
        { value: "automatic", label: props.inheritedLabel },
        { value: "manual", label: t.manual },
      ],
      onChange: (value: string) => {
        if (value === "manual" && !pinned) props.onPin(props.shownMB, tag);
        if (value === "automatic" && pinned) props.onClear(target, tag);
      },
    }),
    pinned
      ? h(
          "span",
          { className: "mss-limit-input" },
          h("label", { className: "mss-sr-only", htmlFor: inputId }, props.label),
          h("input", {
            id: inputId,
            className: `mss-input${invalid ? " mss-input-invalid" : ""}`,
            type: "number",
            min: props.policy.minMB,
            max: props.policy.maxMB,
            step: 1,
            value: props.manualInputs[key] ?? String(pinnedCap),
            readOnly: props.disabled,
            "aria-disabled": props.disabled || undefined,
            "aria-invalid": invalid || undefined,
            "aria-describedby": invalid ? `${inputId}-error` : undefined,
            onFocus: () => props.onFocusInput(key, String(pinnedCap)),
            onChange: (event: { target: { value: string } }) => {
              if (!props.disabled) props.onInput(key, event.target.value);
            },
            onBlur: (event: { target: { value: string } }) =>
              props.onCommit(target, event.target.value, tag),
            onKeyDown: (event: {
              key: string;
              target: { value: string };
              preventDefault: () => void;
            }) => {
              if (event.key === "Enter") {
                event.preventDefault();
                props.onCommit(target, event.target.value, tag);
              }
            },
          }),
          h("span", { className: "mss-muted" }, "MB"),
          invalid
            ? h(
                "span",
                { id: `${inputId}-error`, className: "mss-hint mss-error-text", role: "alert" },
                fmt(t.limitRange, { min: props.policy.minMB, max: props.policy.maxMB }),
              )
            : null,
        )
      : h(
          "span",
          { className: "mss-muted mss-num" },
          `${props.shownMB} MB`,
        ),
  );
}

function RoleRow(props: RoleRowProps): ReactElement {
  const first = props.processes[0];
  if (!first) return h(Fragment, null);
  const total = props.processes.reduce((sum, p) => sum + residentMB(props.status, p), 0);
  const state = roleState(props.processes);
  const tags = [...new Set(props.processes.map((p) => p.subLabel).filter(Boolean))] as string[];
  const controlsDisabled = !props.editable || props.busy;
  // The limit column shows caps actually in force; tags can differ.
  const shown = [...new Set(props.processes.map((p) => p.limitMB ?? effectiveCapMB(p)))];
  const anyManual = props.processes.some((p) => effectiveCapMB(p) !== null);
  const limitText =
    shown.length === 1 && shown[0] === null
      ? "—"
      : `${anyManual ? t.manual : t.automatic} · ${shown.map((v) => (v === null ? "—" : v)).join(" / ")} MB`;
  const openMenu = (target: Target | null) =>
    (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
      event.preventDefault();
      if (!target && props.status.legacyServer) return;
      props.onMenu(event.clientX, event.clientY, target);
    };
  return h(
    "div",
    { className: "mss-role" },
    h(
      "button",
      {
        type: "button",
        className: "mss-role-row",
        "aria-expanded": props.expanded,
        "aria-controls": `mss-role-detail-${props.role}`,
        onClick: props.onToggle,
        onContextMenu: openMenu(null),
      },
      h(
        "span",
        { className: "mss-role-name" },
        h("span", {
          className: "mss-role-dot",
          "aria-hidden": "true",
          style: { background: ROLE_COLORS[props.role] },
        }),
        h("span", null, roleLabel(props.role)),
        tags.map((tag) => h("span", { className: "mss-subtag", key: tag }, tag)),
        props.processes.length > 1
          ? h("span", { className: "mss-muted" }, fmt(t.processCount, { count: props.processes.length }))
          : null,
      ),
      h("span", { className: "mss-num mss-strong mss-role-resident" }, `${formatMB(total)} MB`),
      h("span", { className: `mss-state mss-state-${state.tone} mss-role-state` }, state.text),
      h("span", { className: "mss-num mss-role-limit-text" }, limitText),
      h("span", { className: "mss-chevron", "aria-hidden": "true" }, "▸"),
    ),
    props.expanded
      ? h(
          "div",
          { className: "mss-role-detail", id: `mss-role-detail-${props.role}` },
          h(
            "div",
            { className: "mss-limit-controls" },
            h("span", { className: "mss-limit-label" }, fmt(t.roleLimit, { role: roleLabel(props.role) })),
            h(LimitEditor, {
              policy: props.policy,
              manualInputs: props.manualInputs,
              manualInvalid: props.manualInvalid,
              onInput: props.onInput,
              onFocusInput: props.onFocusInput,
              onCommit: props.onCommit,
              onPin: props.onPin,
              onClear: props.onClear,
              disabled: controlsDisabled,
              target: first,
              shownMB: first.roleManualCapMB ?? first.defaultCapMB,
              label: fmt(t.manualLimit, { role: roleLabel(props.role) }),
              inheritedLabel: t.automatic,
            }),
            h("span", { className: "mss-hint mss-num" },
              fmt(t.limitRangeHint, { min: props.policy.minMB, max: props.policy.maxMB })),
          ),
          h("p", { className: "mss-hint mss-limit-hint" }, fmt(t.roleLimitHint, { role: roleLabel(props.role) })),
          h(
            "div",
            { className: "mss-process-head", "aria-hidden": "true" },
            h("span", null, t.pidColumn),
            h("span", { className: "mss-num" }, t.memoryColumn),
            h("span", null, t.stateColumn),
            h("span", { className: "mss-num" }, t.limitColumn),
            h("span", null, ""),
          ),
          props.processes.map((process) => {
            const mb = residentMB(props.status, process);
            const processState = stateFor(process);
            return h(
              "div",
              {
                className: "mss-process",
                key: `${process.pid}:${process.creation}`,
                onContextMenu: openMenu(process),
              },
              h(
                "span",
                { className: "mss-process-pid" },
                process.subLabel
                  ? h("span", { className: "mss-subtag" }, process.subLabel)
                  : h("span", null, roleLabel(process.role)),
                props.debug && process.cpuPercent !== null
                  ? h(
                      "span",
                      { className: "mss-muted mss-num" },
                      `${t.cpu} ${process.cpuPercent.toLocaleString(locale, { maximumFractionDigits: 1 })}%`,
                    )
                  : null,
              ),
              h("span", { className: "mss-num mss-role-resident" }, `${formatMB(mb)} MB`),
              h("span", { className: `mss-state mss-state-${processState.tone} mss-role-state` }, processState.text),
              process.subLabel
                ? h(
                    "span",
                    { className: "mss-process-limit" },
                    h(LimitEditor, {
                      policy: props.policy,
                      manualInputs: props.manualInputs,
                      manualInvalid: props.manualInvalid,
                      onInput: props.onInput,
                      onFocusInput: props.onFocusInput,
                      onCommit: props.onCommit,
                      onPin: props.onPin,
                      onClear: props.onClear,
                      disabled: controlsDisabled || props.status.legacyServer,
                      target: process,
                      shownMB: effectiveCapMB(process) ?? process.defaultCapMB,
                      tag: process.subLabel,
                      label: fmt(t.tagLimit, { role: roleLabel(props.role), tag: process.subLabel }),
                      inheritedLabel: t.roleColumn,
                    }),
                  )
                : h(
                    "span",
                    { className: "mss-num mss-role-limit-text" },
                    process.limitMB !== null ? `${process.limitMB} MB` : "—",
                  ),
              h(
                "button",
                {
                  type: "button",
                  className: "mss-menu-btn",
                  "aria-label": `${t.processActions} · ${roleLabel(props.role)}${process.subLabel ? ` ${process.subLabel}` : ""}`,
                  "aria-haspopup": "menu",
                  "aria-expanded": props.menuPid === process.pid,
                  onClick: (event: { currentTarget: { getBoundingClientRect: () => { left: number; bottom: number } } }) => {
                    const rect = event.currentTarget.getBoundingClientRect();
                    props.onMenu(rect.left, rect.bottom, process);
                  },
                },
                "⋯",
              ),
            );
          }),
        )
      : null,
  );
}

function Settings(props: {
  config: Config;
  saving: boolean;
  disabled: boolean;
  onTrigger: (key: TriggerKey, value: boolean) => void;
  onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) => void;
}): ReactElement {
  const triggers: { key: TriggerKey; label: string }[] = [
    { key: "optimizeWhenBackground", label: t.whenBackground },
    { key: "optimizeWhenMinimized", label: t.whenMinimized },
    { key: "optimizeWhenHidden", label: t.whenHidden },
  ];
  const active = triggers.filter((x) => props.config[x.key]).length;
  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-settings-title" },
    h(
      "div",
      { className: "mss-section-head" },
      h(
        "div",
        null,
        h("h2", { id: "mss-settings-title", className: "mss-h2" }, t.settingsTitle),
      ),
      h(
        "span",
        { className: "mss-muted", role: "status", "aria-live": "polite" },
        props.saving ? t.saving : t.savedAutomatically,
      ),
    ),
    h(
      SettingRow,
      { id: "optimize", label: t.optimizeWhen, description: t.optimizeWhenDesc },
      h(
        "div",
        {
          className: "mss-chips",
          role: "group",
          "aria-label": t.optimizeWhen,
          "aria-describedby": "mss-setting-optimize-desc",
        },
        triggers.map((trigger) => {
          const on = props.config[trigger.key];
          const locked = props.disabled || (on && active <= 1);
          return h(
            "button",
            {
              type: "button",
              key: trigger.key,
              className: `mss-chip${on ? " mss-chip-on" : ""}${locked ? " mss-disabled" : ""}`,
              role: "checkbox",
              "aria-checked": on,
              "aria-disabled": locked || undefined,
              onClick: () => {
                if (!locked) props.onTrigger(trigger.key, !on);
              },
            },
            h("span", { className: "mss-chip-dot", "aria-hidden": "true" }),
            trigger.label,
          );
        }),
      ),
    ),
    h(
      SettingRow,
      { id: "delay", label: t.delay, description: t.delayDesc },
      h(Slider, {
        label: t.delay,
        describedBy: "mss-setting-delay-desc",
        // Server clamps: 0.5-60 s and 250-10000 ms (Runtime.rs).
        min: 0.5,
        max: 60,
        step: 0.5,
        value: props.config.hiddenDelaySeconds,
        disabled: props.disabled,
        format: countValue,
        onChange: (value: number) => props.onField("hiddenDelaySeconds", value),
      }),
    ),
    h(
      SettingRow,
      { id: "refresh", label: t.refresh, description: t.refreshDesc },
      h(Slider, {
        label: t.refresh,
        describedBy: "mss-setting-refresh-desc",
        min: 250,
        max: 10000,
        step: 50,
        value: props.config.refreshIntervalMs,
        disabled: props.disabled,
        format: (value: number) => fmt(t.refreshValue, { value: value.toLocaleString(locale) }),
        onChange: (value: number) => props.onField("refreshIntervalMs", value),
      }),
    ),
  );
}

function SettingRow(props: {
  id: string;
  label: string;
  description: string;
  children?: ReactElement;
}): ReactElement {
  return h(
    "div",
    { className: "mss-setting" },
    h(
      "div",
      { className: "mss-setting-label" },
      h("span", null, props.label),
      h("span", { id: `mss-setting-${props.id}-desc`, className: "mss-hint" }, props.description),
    ),
    props.children,
  );
}

function Slider(props: {
  label: string;
  describedBy: string;
  min: number;
  max: number;
  step: number;
  value: number;
  disabled: boolean;
  format: (value: number) => string;
  onChange: (value: number) => void;
}): ReactElement {
  const [draft, setDraft] = useState(props.value);
  useEffect(() => setDraft(props.value), [props.value]);
  const commit = (): void => {
    if (!props.disabled && draft !== props.value) props.onChange(draft);
  };
  return h(
    "div",
    { className: "mss-slider" },
    h("span", { className: "mss-slider-end mss-num", "aria-hidden": "true" }, props.format(props.min)),
    h("input", {
      className: `mss-range${props.disabled ? " mss-disabled" : ""}`,
      type: "range",
      min: props.min,
      max: props.max,
      step: props.step,
      value: draft,
      "aria-disabled": props.disabled || undefined,
      "aria-label": props.label,
      "aria-describedby": props.describedBy,
      "aria-valuetext": props.format(draft),
      onChange: (event: { target: { value: string } }) => {
        if (!props.disabled) setDraft(Number(event.target.value));
      },
      onPointerUp: commit,
      onKeyUp: commit,
      onBlur: commit,
    }),
    h("span", { className: "mss-slider-end mss-num", "aria-hidden": "true" }, props.format(props.max)),
    h("span", { className: "mss-slider-value mss-num" }, props.format(draft)),
  );
}

function Diagnostics(props: {
  status: Status;
  debug: boolean;
  onDebug: (next: boolean) => void;
  onCopy: (text: string) => void;
}): ReactElement {
  const [filter, setFilter] = useState("");
  const { status } = props;
  const needle = filter.trim().toLowerCase();
  const shown = status.memory.targets.filter(
    (target) =>
      !needle ||
      String(target.pid).includes(needle) ||
      target.role.toLowerCase().includes(needle) ||
      (target.subLabel ?? "").toLowerCase().includes(needle),
  );
  const telemetry = status.telemetry;
  const field = (label: string, value: string): ReactElement =>
    h("div", { className: "mss-field" }, h("span", null, label), h("strong", { className: "mss-num" }, value));
  const time = (value: string | null): string =>
    value ? new Date(value).toLocaleTimeString(locale) : "—";
  const pressure =
    status.memory.pressureLevel === "scarce"
      ? t.pressureScarce
      : status.memory.pressureLevel === "plentiful"
        ? t.pressurePlentiful
        : t.pressureNormal;

  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-debug-title" },
    h(
      "div",
      { className: "mss-section-head" },
      h(
        "div",
        null,
        h("h2", { id: "mss-debug-title", className: "mss-h2" }, t.debugMode),
        h("p", { id: "mss-debug-desc", className: "mss-hint" }, t.debugDesc),
      ),
      h(Switch, {
        label: t.debugMode,
        checked: props.debug,
        describedBy: "mss-debug-desc",
        onChange: props.onDebug,
      }),
    ),
    props.debug
      ? h(
          "div",
          { className: "mss-debug" },
          h("h3", { className: "mss-h3" }, t.telemetry),
          h(
            "div",
            { className: "mss-fields" },
            field(t.pageFaults, telemetry.pageFaultDelta?.toLocaleString(locale) ?? "—"),
            field(
              t.pageFaultRate,
              telemetry.pageFaultsPerSecond?.toLocaleString(locale, { maximumFractionDigits: 1 }) ?? "—",
            ),
            field(
              t.restoreDuration,
              telemetry.lastRestoreDurationMs === null
                ? "—"
                : `${telemetry.lastRestoreDurationMs.toLocaleString(locale, { maximumFractionDigits: 1 })} ms`,
            ),
            field(t.restored, telemetry.lastRestoreRestored.toLocaleString(locale)),
            field(t.restoreFailures, telemetry.lastRestoreFailures.toLocaleString(locale)),
            field(
              t.sampleInterval,
              telemetry.sampleIntervalMs === null
                ? "—"
                : `${telemetry.sampleIntervalMs.toLocaleString(locale)} ms`,
            ),
          ),
          h("h3", { className: "mss-h3" }, t.serverAndWindow),
          h(
            "div",
            { className: "mss-fields" },
            field(t.started, time(status.helper.startedAt)),
            field(t.rootPid, status.spotify.rootPid?.toLocaleString(locale) ?? "—"),
            field(
              t.manualRange,
              `${status.config.policy.minMB.toLocaleString(locale)}–${status.config.policy.maxMB.toLocaleString(locale)} MB`,
            ),
            field(t.windowState, windowLabel(status.spotify.windowState)),
            field(t.hiddenFor, `${status.spotify.hiddenSeconds.toLocaleString(locale)} s`),
            field(
              t.clientFocus,
              status.spotify.clientStateAgeSeconds === null
                ? "—"
                : `${status.spotify.clientForeground ? t.on : t.off} · ${status.spotify.clientStateAgeSeconds.toLocaleString(locale)}s`,
            ),
            field(t.lastRestore, time(telemetry.lastRestoreAt)),
            field(
              t.systemRam,
              `${formatMB(status.memory.systemAvailableMB)} / ${formatMB(status.memory.systemTotalMB)} MB`,
            ),
            field(t.pressure, pressure),
            status.spotify.windowStateReason
              ? field(t.reason, reasonLabel(status.spotify.windowStateReason))
              : null,
          ),
          h("h3", { className: "mss-h3" }, t.showProcesses),
          h(
            "div",
            { className: "mss-filter-row" },
            h("label", { className: "mss-sr-only", htmlFor: "mss-debug-filter" }, t.filterPlaceholder),
            h("input", {
              id: "mss-debug-filter",
              className: "mss-input mss-filter",
              type: "search",
              placeholder: t.filterPlaceholder,
              value: filter,
              "aria-describedby": "mss-debug-showing",
              onChange: (event: { target: { value: string } }) => setFilter(event.target.value),
            }),
            h(
              "span",
              { id: "mss-debug-showing", className: "mss-muted mss-num", role: "status", "aria-live": "polite" },
              fmt(t.showing, { shown: shown.length, total: status.memory.targets.length }),
            ),
          ),
          shown.length
            ? h(
                "div",
                {
                  className: "mss-table-wrap",
                  role: "region",
                  "aria-label": t.showProcesses,
                  tabIndex: 0,
                },
                h(
                  "table",
                  { className: "mss-table" },
                  h("caption", { className: "mss-sr-only" }, t.showProcesses),
                  h(
                    "thead",
                    null,
                    h(
                      "tr",
                      null,
                      h("th", { scope: "col" }, t.roleColumn),
                      h("th", { scope: "col", className: "mss-num" }, "PID"),
                      h("th", { scope: "col", className: "mss-num" }, t.memoryColumn),
                      h("th", { scope: "col", className: "mss-num" }, t.limitColumn),
                      h("th", { scope: "col" }, t.stateColumn),
                      h("th", { scope: "col", className: "mss-num" }, t.cpu),
                      h("th", { scope: "col", className: "mss-num" }, t.faultsPerSec),
                    ),
                  ),
                  h(
                    "tbody",
                    null,
                    shown.map((target) =>
                      h(
                        "tr",
                        { key: `${target.pid}:${target.creation}` },
                        h("td", null, `${roleLabel(target.role)}${target.subLabel ? ` ${target.subLabel}` : ""}`),
                        h("td", { className: "mss-num" }, String(target.pid)),
                        h("td", { className: "mss-num" }, `${formatMB(residentMB(status, target))} MB`),
                        h("td", { className: "mss-num" }, target.capped && target.limitMB !== null ? `${formatMB(target.limitMB)} MB` : "—"),
                        h("td", null, stateFor(target).text),
                        h(
                          "td",
                          { className: "mss-num" },
                          target.cpuPercent === null
                            ? "—"
                            : `${target.cpuPercent.toLocaleString(locale, { maximumFractionDigits: 1 })}%`,
                        ),
                        h(
                          "td",
                          { className: "mss-num" },
                          target.pageFaultsPerSec === null
                            ? "—"
                            : target.pageFaultsPerSec.toLocaleString(locale, { maximumFractionDigits: 1 }),
                        ),
                      ),
                    ),
                  ),
                ),
              )
            : h("p", { className: "mss-empty" }, t.noMatch),
          h("h3", { className: "mss-h3" }, t.activity),
          status.recentEvents.length
            ? h(
                "div",
                { className: "mss-events" },
                status.recentEvents.map((event, index) =>
                  h(
                    "div",
                    { className: "mss-event", key: `${event.time}-${index}` },
                    h("span", { className: `mss-event-level mss-event-level-${event.level}` }, levelLabel(event.level)),
                    h("span", { className: "mss-muted mss-num" }, time(event.time)),
                    h("span", null, localizeEvent(event.message)),
                  ),
                ),
              )
            : h("p", { className: "mss-empty" }, t.noEvents),
          status.lastAction
            ? h(
                "div",
                { className: "mss-banner", role: "status" },
                fmt(t.lastAction, { count: status.lastAction.applied }),
              )
            : null,
          h(
            "div",
            { className: "mss-actions" },
            h(
              "button",
              {
                type: "button",
                className: "mss-btn",
                onClick: () => props.onCopy(JSON.stringify(status, null, 2)),
              },
              t.copyStatus,
            ),
            h(
              "button",
              {
                type: "button",
                className: "mss-btn",
                onClick: () =>
                  props.onCopy(
                    status.recentEvents
                      .map((e) => `${e.time} [${e.level}] ${e.message}`)
                      .join("\n"),
                  ),
              },
              t.copyEvents,
            ),
          ),
          h("p", { className: "mss-hint" }, t.debugPrivacy),
        )
      : null,
  );
}

function WarningDialog(props: {
  warning: Warning;
  onCancel: () => void;
  onConfirm: (remember: boolean) => void;
}): ReactElement {
  const [seconds, setSeconds] = useState(5);
  const [remember, setRemember] = useState(false);
  const dialogRef = useRef<HTMLElement | null>(null);
  useEffect(() => {
    // Capture before moving focus, or the opener is the dialog itself.
    const opener = document.activeElement as HTMLElement | null;
    document.getElementById("mss-wcancel")?.focus();
    const update = (): void =>
      setSeconds(Math.max(0, Math.ceil((props.warning.readyAt - performance.now()) / 1000)));
    update();
    const timer = window.setInterval(update, 250);
    function onKey(event: KeyboardEvent): void {
      if (event.key === "Escape") {
        props.onCancel();
        return;
      }
      if (event.key !== "Tab" || !dialogRef.current) return;
      const focusable = [
        ...dialogRef.current.querySelectorAll<HTMLElement>("button, input"),
      ];
      if (!focusable.length) return;
      const first = focusable[0]!;
      const last = focusable[focusable.length - 1]!;
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }
    document.addEventListener("keydown", onKey, true);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("keydown", onKey, true);
      // After the dialog node is removed, or focus drops to <body>.
      window.setTimeout(() => opener?.focus?.(), 0);
    };
    // Mount-only: opener capture and focus restore belong to this opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const ready = seconds === 0;
  return h(
    "div",
    { className: "mss-backdrop", onClick: props.onCancel },
    h(
      "section",
      {
        className: "mss-dialog",
        role: "alertdialog",
        "aria-modal": "true",
        "aria-labelledby": "mss-warning-title",
        "aria-describedby": "mss-warning-body",
        ref: (node: HTMLElement | null) => {
          dialogRef.current = node;
        },
        onClick: (event: { stopPropagation: () => void }) => event.stopPropagation(),
      },
      h(
        "h2",
        { id: "mss-warning-title", className: "mss-h2" },
        fmt(t.lowLimitTitle, { role: roleLabel(props.warning.role) }),
      ),
      h(
        "p",
        { id: "mss-warning-body" },
        `${fmt(t.lowLimitWarning, { capMB: props.warning.capMB, defaultMB: props.warning.defaultMB })} ${
          ready ? t.lowLimitReady : fmt(t.lowLimitWait, { countdown: countValue(seconds) })
        }`,
      ),
      // Announce only the flip to ready, not every countdown second.
      h(
        "span",
        { className: "mss-sr-only", role: "status", "aria-live": "polite" },
        ready ? t.lowLimitReady : "",
      ),
      h(
        "label",
        { className: "mss-ack" },
        h("input", {
          type: "checkbox",
          checked: remember,
          onChange: (event: { target: { checked: boolean } }) =>
            setRemember(event.target.checked),
        }),
        h("span", null, t.ackLowLimit),
      ),
      h(
        "div",
        { className: "mss-actions" },
        h(
          "button",
          {
            type: "button",
            className: `mss-btn mss-btn-danger${ready ? "" : " mss-disabled"}`,
            "aria-disabled": !ready || undefined,
            onClick: () => {
              if (ready) props.onConfirm(remember);
            },
          },
          ready ? t.confirmLowLimit : fmt(t.waitBeforeApply, { seconds }),
        ),
        h(
          "button",
          { type: "button", id: "mss-wcancel", className: "mss-btn", onClick: props.onCancel },
          t.cancel,
        ),
      ),
    ),
  );
}
