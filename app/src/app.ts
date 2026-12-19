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
} from "./api";
import { ApiError, type Config, type Role, type Status, type Target } from "./contract";
import { fmt, locale, localizeEvent, roleLabel, t, windowLabel } from "./i18n";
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
function tagFor(target: Target, resident: number): { text: string; tone: string } {
  if (target.capped && target.limitMB !== null && resident > target.limitMB)
    return { text: t.overLimit, tone: "over" };
  return target.capped ? { text: t.capped, tone: "on" } : { text: t.notApplied, tone: "" };
}
function groupTag(status: Status, processes: Target[]): { text: string; tone: string } {
  if (processes.some((p) => tagFor(p, residentMB(status, p)).tone === "over"))
    return { text: t.overLimit, tone: "over" };
  const capped = processes.filter((p) => p.capped).length;
  if (capped === processes.length) return { text: t.capped, tone: "on" };
  if (capped > 0) return { text: t.partlyApplied, tone: "warn" };
  return { text: t.notApplied, tone: "" };
}
function countValue(count: number): string {
  return fmt(count === 1 ? t.second : t.seconds, { value: count });
}
function copyText(text: string): void {
  try {
    void navigator.clipboard?.writeText(text);
  } catch {
    // Clipboard can be unavailable inside the host; copying is best-effort.
  }
}

/** Redacted diagnostic for bug reports: no token, paths, PIDs or track names. */
export function redactedDiagnostic(status: Status | null, detail: string): string {
  if (!status) return JSON.stringify({ app: "Memory Sentry", error: detail }, null, 2);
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
      lastError: status.lastError,
    },
    null,
    2,
  );
}

interface Warning {
  role: Role;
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
  const [notice, setNotice] = useState("");
  const [manualInputs, setManualInputs] = useState<Record<string, string>>({});
  const [expandedRole, setExpandedRole] = useState<Role | null>(null);
  const [warning, setWarning] = useState<Warning | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [screen, setScreen] = useState<Screen>("overview");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateMessage, setUpdateMessage] = useState("");
  const updateShown = useRef(false);
  const [debug, setDebug] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("mss.debugMode") === "1";
    } catch {
      return false;
    }
  });
  const everConnected = useRef(false);
  const failCount = useRef(0);
  const timers = useRef(new Map<Role, number>());
  const origins = useRef(new Map<Role, string>());
  const lastSignature = useRef("");

  const config: Config | null = status?.config ?? null;

  useEffect(() => {
    let alive = true;
    let timer = 0;
    let inFlight = false;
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
        failCount.current = 0;
        setConnection("online");
        setErrorDetail("");
      } catch (err) {
        if (!alive) return;
        const detail = err instanceof Error ? err.message : String(err);
        setErrorDetail(detail);
        failCount.current += 1;
        if (err instanceof ApiError && err.kind === "incompatible") setConnection("incompatible");
        else if (everConnected.current) setConnection("lost");
        else setConnection(failCount.current >= 3 ? "missing" : "loading");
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
      const delay =
        failCount.current > 0
          ? Math.min(10000, base * 2 ** Math.min(failCount.current, 4))
          : base;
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

  useEffect(
    () => () => {
      for (const timer of timers.current.values()) window.clearTimeout(timer);
    },
    [],
  );

  async function checkUpdate(manual: boolean): Promise<void> {
    if (!status || checkingUpdate) return;
    setCheckingUpdate(true);
    if (manual) setUpdateMessage("");
    try {
      const found = await fetchLatestUpdate(status.helper.version);
      setUpdate(found);
      if (found) {
        let dismissed = "";
        try {
          dismissed = window.localStorage.getItem("mss.dismissedUpdate") ?? "";
        } catch {
          dismissed = "";
        }
        if (!updateShown.current && dismissed !== found.version) {
          updateShown.current = true;
          setScreen("update");
        }
      } else if (manual) {
        setUpdateMessage(fmt(t.upToDate, { version: status.helper.version }));
      }
    } catch {
      if (manual) setUpdateMessage(t.updateCheckFailed);
    } finally {
      setCheckingUpdate(false);
    }
  }

  const installedVersion = status?.helper.version;
  useEffect(() => {
    if (installedVersion) void checkUpdate(false);
    // Once per installed version; manual checks live in Diagnostics.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [installedVersion]);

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
      setSettingsError(err instanceof Error ? err.message : t.saveFailed);
      return false;
    } finally {
      setSaving(false);
    }
  }

  async function setMode(enabled: boolean): Promise<void> {
    if (!config || saving || connection !== "online" || config.enabled === enabled) return;
    setWarning(null);
    setMessage(null);
    if (await persist({ ...config, enabled })) setNotice(enabled ? t.activated : t.deactivated);
  }

  function setTrigger(key: TriggerKey, value: boolean): void {
    if (!config) return;
    const active = (["optimizeWhenBackground", "optimizeWhenMinimized", "optimizeWhenHidden"] as TriggerKey[])
      .filter((k) => config[k]).length;
    if (!value && active <= 1) return;
    void persist({ ...config, [key]: value });
  }

  async function applyManual(role: Role, capMB: number): Promise<void> {
    setBusy(true);
    setMessage(null);
    try {
      const updated = await setManualCap(role, capMB);
      lastSignature.current = JSON.stringify(updated);
      setStatus(updated);
      setManualInputs((prev) => ({ ...prev, [role]: String(capMB) }));
      const applied = updated.memory.targets.some((x) => x.role === role && x.capped);
      setMessage({ text: applied ? t.limitApplied : t.limitSaved, error: false });
    } catch (err) {
      setMessage({ text: err instanceof Error ? err.message : t.serverError, error: true });
    } finally {
      setBusy(false);
    }
  }

  async function clearManual(role: Role, defaultMB: number): Promise<void> {
    setBusy(true);
    setMessage(null);
    try {
      const updated = await clearManualCap(role);
      lastSignature.current = JSON.stringify(updated);
      setStatus(updated);
      setManualInputs((prev) => ({ ...prev, [role]: String(defaultMB) }));
      setMessage({ text: t.limitCleared, error: false });
    } catch (err) {
      setMessage({ text: err instanceof Error ? err.message : t.serverError, error: true });
    } finally {
      setBusy(false);
    }
  }

  function scheduleManual(first: Target, value: string): void {
    const role = first.role;
    if (!config) return;
    if (!origins.current.has(role))
      origins.current.set(role, String(first.manualCapMB ?? first.defaultCapMB));
    const existing = timers.current.get(role);
    if (existing) window.clearTimeout(existing);
    if (!value.trim()) return;
    const timer = window.setTimeout(() => {
      timers.current.delete(role);
      const capMB = Number(value);
      const origin = origins.current.get(role);
      origins.current.delete(role);
      if (!Number.isInteger(capMB) || capMB < config.policy.minMB || capMB > config.policy.maxMB) {
        setManualInputs((prev) => ({ ...prev, [role]: origin ?? String(first.defaultCapMB) }));
        setMessage({
          text: fmt(t.limitRange, { min: config.policy.minMB, max: config.policy.maxMB }),
          error: true,
        });
        return;
      }
      if (capMB === first.manualCapMB) return;
      let skip = false;
      try {
        skip = window.localStorage.getItem("mss.skipLowLimit") === "1";
      } catch {
        skip = false;
      }
      if (capMB < first.defaultCapMB && !skip) {
        setWarning({
          role,
          capMB,
          defaultMB: first.defaultCapMB,
          previousValue: origin ?? String(first.defaultCapMB),
          readyAt: performance.now() + 5000,
        });
        return;
      }
      void applyManual(role, capMB);
    }, 700);
    timers.current.set(role, timer);
  }

  function applyDebug(next: boolean): void {
    setDebug(next);
    try {
      window.localStorage.setItem("mss.debugMode", next ? "1" : "0");
    } catch {
      // Persistence is optional; the toggle still works for this session.
    }
  }

  const header = h(Header, {
    connection,
    version: status?.helper.version ?? "",
    screen,
    updateAvailable: update !== null,
    onScreen: setScreen,
    onCopyDiagnostic: () => {
      copyText(redactedDiagnostic(status, errorDetail));
      setNotice(t.diagnosticCopied);
    },
  });

  if (connection === "incompatible" && !status) {
    return h(
      "main",
      { className: "mss-page" },
      header,
      h(NoticePanel, { title: t.incompatibleTitle, body: t.incompatibleBody, detail: errorDetail }),
    );
  }
  if (connection === "missing") {
    return h(
      "main",
      { className: "mss-page" },
      header,
      h(OfflinePanel, {
        detail: errorDetail,
        onRetry: () => {
          failCount.current = 0;
          setConnection("loading");
          setReloadNonce((n) => n + 1);
        },
      }),
    );
  }
  if (!status || !config) {
    return h(
      "main",
      { className: "mss-page" },
      header,
      h(
        "section",
        { className: "mss-state", role: "status", "aria-live": "polite" },
        h("span", { className: "mss-spinner", "aria-hidden": "true" }),
        t.loading,
      ),
    );
  }

  const targets = status.memory.targets;
  const totalMB = targets.reduce((sum, target) => sum + residentMB(status, target), 0);
  const cappedCount = targets.filter((target) => target.capped).length;
  const groups = ROLE_ORDER.map((role) => ({
    role,
    processes: targets.filter((target) => target.role === role),
  })).filter((group) => group.processes.length > 0);
  const editable = config.enabled && connection === "online" && !busy;

  return h(
    "main",
    { className: "mss-page" },
    header,
    notice
      ? h("div", { className: "mss-banner", role: "status", "aria-live": "polite" }, notice)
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
    update && screen !== "update"
      ? h(
          "div",
          { className: "mss-update-bar", role: "status" },
          h("span", { className: "mss-update-dot", "aria-hidden": "true" }),
          h("span", null, fmt(t.updateTitle, { version: update.version })),
          h(
            "button",
            { type: "button", className: "mss-link-btn", onClick: () => setScreen("update") },
            t.viewRelease,
          ),
        )
      : null,
    screen === "update" && update
      ? h(UpdateScreen, {
          update,
          current: status.helper.version,
          onLater: () => {
            try {
              window.localStorage.setItem("mss.dismissedUpdate", update.version);
            } catch {
              // Dismissing is best-effort; the banner stays reachable.
            }
            setScreen("overview");
          },
        })
      : null,
    screen === "overview"
      ? h(
          Fragment,
          null,
    h(
      "section",
      { className: "mss-summary", "aria-labelledby": "mss-total-label" },
      h(
        "div",
        { className: "mss-summary-main" },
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
      h(
        "div",
        { className: "mss-mode", role: "group", "aria-label": t.modeLabel },
        h(
          "button",
          {
            type: "button",
            className: `mss-seg-btn${config.enabled ? " mss-on" : ""}`,
            "aria-pressed": config.enabled,
            disabled: saving || connection !== "online",
            onClick: () => void setMode(true),
          },
          t.enabled,
        ),
        h(
          "button",
          {
            type: "button",
            className: `mss-seg-btn${!config.enabled ? " mss-on" : ""}`,
            "aria-pressed": !config.enabled,
            disabled: saving || connection !== "online",
            onClick: () => void setMode(false),
          },
          t.disabled,
        ),
      ),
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
                  "aria-label": `${roleLabel(target.role)} · ${target.pid} · ${formatMB(mb)} MB · ${pct}%`,
                  title: `${roleLabel(target.role)} · ${formatMB(mb)} MB`,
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
          { className: "mss-roles", "aria-label": t.roleColumn },
          h(
            "div",
            { className: "mss-role-head", "aria-hidden": "true" },
            h("span", null, t.roleColumn),
            h("span", { className: "mss-num" }, t.memoryColumn),
            h("span", null, t.stateColumn),
            h("span", null, t.limitColumn),
            h("span", null, ""),
          ),
          groups.map((group) =>
            h(RoleGroup, {
              key: group.role,
              status,
              role: group.role,
              processes: group.processes,
              expanded: expandedRole === group.role,
              editable,
              busy,
              debug,
              inputValue:
                manualInputs[group.role] ??
                String(group.processes[0]?.manualCapMB ?? group.processes[0]?.defaultCapMB ?? ""),
              policy: config.policy,
              onToggle: () =>
                setExpandedRole(expandedRole === group.role ? null : group.role),
              onInput: (value: string) => {
                setManualInputs((prev) => ({ ...prev, [group.role]: value }));
                const first = group.processes[0];
                if (first) scheduleManual(first, value);
              },
              onPin: () => {
                const first = group.processes[0];
                if (first) void applyManual(group.role, first.limitMB ?? first.defaultCapMB);
              },
              onClear: () => {
                const first = group.processes[0];
                if (first) void clearManual(group.role, first.defaultCapMB);
              },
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
          )
      : null,
    screen === "settings"
      ? h(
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
          )
      : null,
    screen === "diagnostics"
      ? h(
          Fragment,
          null,
          h(Diagnostics, { status, debug, onDebug: applyDebug }),
          h(About, {
            version: status.helper.version,
            update,
            checking: checkingUpdate,
            message: updateMessage,
            onCheck: () => void checkUpdate(true),
            onOpenUpdate: () => setScreen("update"),
            onCopyDiagnostic: () => {
              copyText(redactedDiagnostic(status, errorDetail));
              setNotice(t.diagnosticCopied);
            },
          }),
        )
      : null,
    warning
      ? h(WarningDialog, {
          warning,
          onCancel: () => {
            setManualInputs((prev) => ({ ...prev, [warning.role]: warning.previousValue }));
            setWarning(null);
          },
          onConfirm: (remember: boolean) => {
            if (remember) {
              try {
                window.localStorage.setItem("mss.skipLowLimit", "1");
              } catch {
                // Remembering is optional.
              }
            }
            setWarning(null);
            void applyManual(warning.role, warning.capMB);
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

// The product mark is its own composition bar: four process segments in a
// rounded square, the same shape the Overview bar uses at full width.
function BrandMark(): ReactElement {
  const segments: [number, number, string][] = [
    [3, 7, ROLE_COLORS.Main],
    [11, 5, ROLE_COLORS.Renderer],
    [17, 3, ROLE_COLORS.Audio],
    [21, 1.5, ROLE_COLORS.Utility],
  ];
  return h(
    "svg",
    {
      className: "mss-brand-mark",
      width: 32,
      height: 32,
      viewBox: "0 0 26 26",
      "aria-hidden": "true",
      focusable: "false",
    },
    h("rect", { x: 0.5, y: 0.5, width: 25, height: 25, rx: 6, className: "mss-brand-bg" }),
    segments.map(([x, width, fill]) =>
      h("rect", { key: x, x, y: 9, width, height: 8, rx: 1.5, fill }),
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
    props.connection === "online"
      ? t.connected
      : props.connection === "lost" || props.connection === "loading"
        ? props.connection === "lost"
          ? t.reconnecting
          : t.waiting
        : t.unavailable;
  const tone =
    props.connection === "online" ? "on" : props.connection === "missing" || props.connection === "incompatible" ? "error" : "warn";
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
            "aria-label": `${t.contact}: ${t.issues}`,
          },
          h(GitHubIcon, null),
        ),
      ),
    ),
    h(
      "nav",
      { className: "mss-nav", role: "tablist", "aria-label": t.title },
      [
        ...NAV,
        ...(props.updateAvailable
          ? [{ screen: "update" as Screen, label: () => t.updateAvailable, icon: "M12 3v12m0 0 4-4m-4 4-4-4M4 19h16" }]
          : []),
      ].map((item) =>
        h(
          "button",
          {
            type: "button",
            key: item.screen,
            role: "tab",
            "aria-selected": props.screen === item.screen,
            className: `mss-tab${props.screen === item.screen ? " mss-tab-on" : ""}`,
            onClick: () => props.onScreen(item.screen),
          },
          h(Icon, { path: item.icon }),
          item.label(),
          item.screen === "diagnostics" && props.updateAvailable
            ? h("span", { className: "mss-tab-dot", "aria-label": t.updateAvailable })
            : null,
        ),
      ),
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
          fmt(t.updateBody, { current: props.current }),
        ),
        published ? h("div", { className: "mss-hint mss-num" }, published) : null,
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
        },
        t.downloadUpdate,
      ),
      h(
        "a",
        {
          className: "mss-btn",
          href: update.url,
          target: "_blank",
          rel: "noopener noreferrer",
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
  onCheck: () => void;
  onOpenUpdate: () => void;
  onCopyDiagnostic: () => void;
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
    h("h2", { id: "mss-about-title", className: "mss-h3 mss-about-title" }, t.about),
    h(
      "div",
      { className: "mss-about" },
      row(t.currentVersion, `v${props.version}`),
      row(
        t.latestVersion,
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
                className: "mss-link-btn",
                disabled: props.checking,
                onClick: props.onCheck,
              },
              props.checking ? t.checkingUpdates : t.checkUpdates,
            ),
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
    { className: "mss-state mss-state-panel", role: "alert" },
    h("h2", { className: "mss-h2" }, props.title),
    h("p", null, props.body),
    props.detail ? h("pre", { className: "mss-diag" }, props.detail) : null,
    h(
      "div",
      { className: "mss-actions" },
      h(
        "button",
        {
          type: "button",
          className: "mss-btn mss-btn-primary",
          onClick: () => window.open(RELEASES_URL, "_blank", "noopener,noreferrer"),
        },
        t.downloadSetup,
      ),
      h(
        "a",
        { className: "mss-btn", href: ISSUES_URL, target: "_blank", rel: "noopener noreferrer" },
        t.contact,
      ),
    ),
  );
}

function OfflinePanel(props: { detail: string; onRetry: () => void }): ReactElement {
  return h(
    "section",
    { className: "mss-state mss-state-panel", role: "alert" },
    h("h2", { className: "mss-h2" }, t.offlineTitle),
    h("p", null, t.offlineLead),
    props.detail
      ? h("pre", { className: "mss-diag" }, `${t.statusError} [${props.detail}]`)
      : null,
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
        "button",
        {
          type: "button",
          className: "mss-btn",
          onClick: () => window.open(RELEASES_URL, "_blank", "noopener,noreferrer"),
        },
        t.downloadSetup,
      ),
      h(
        "button",
        {
          type: "button",
          className: "mss-btn",
          onClick: () => window.open(INSTALL_GUIDE_URL, "_blank", "noopener,noreferrer"),
        },
        t.installGuide,
      ),
    ),
  );
}

interface RoleGroupProps {
  status: Status;
  role: Role;
  processes: Target[];
  expanded: boolean;
  editable: boolean;
  busy: boolean;
  debug: boolean;
  inputValue: string;
  policy: Config["policy"];
  onToggle: () => void;
  onInput: (value: string) => void;
  onPin: () => void;
  onClear: () => void;
}

function RoleGroup(props: RoleGroupProps): ReactElement {
  const first = props.processes[0];
  if (!first) return h(Fragment, null);
  const total = props.processes.reduce((sum, p) => sum + residentMB(props.status, p), 0);
  const pinned = first.manualCapMB !== null;
  const tag = groupTag(props.status, props.processes);
  const inputId = `mss-limit-${props.role}`;
  const limitText = `${pinned ? t.manual : t.automatic} · ${first.manualCapMB ?? first.defaultCapMB} MB`;
  return h(
    "div",
    { className: "mss-role" },
    h(
      "button",
      {
        type: "button",
        className: "mss-role-row",
        "aria-expanded": props.expanded,
        onClick: props.onToggle,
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
        props.processes.length > 1
          ? h("span", { className: "mss-muted" }, fmt(t.processCount, { count: props.processes.length }))
          : null,
      ),
      h("span", { className: "mss-num mss-strong mss-role-resident" }, `${formatMB(total)} MB`),
      h("span", { className: `mss-tag mss-tag-${tag.tone} mss-role-state` }, tag.text),
      h("span", { className: "mss-num mss-role-limit-text" }, limitText),
      h("span", { className: "mss-chevron", "aria-hidden": "true" }, "▸"),
    ),
    props.expanded
      ? h(
          "div",
          { className: "mss-role-detail" },
          props.editable
            ? h(
                "div",
                { className: "mss-limit-controls" },
                h("span", { className: "mss-limit-label" }, t.limitColumn),
                h(
                  "span",
                  { className: "mss-mode mss-mode-sm", role: "group", "aria-label": `${t.limitColumn}: ${roleLabel(props.role)}` },
                  h(
                    "button",
                    {
                      type: "button",
                      className: `mss-seg-btn${!pinned ? " mss-on" : ""}`,
                      "aria-pressed": !pinned,
                      disabled: props.busy,
                      onClick: () => {
                        if (pinned) props.onClear();
                      },
                    },
                    t.automatic,
                  ),
                  h(
                    "button",
                    {
                      type: "button",
                      className: `mss-seg-btn${pinned ? " mss-on" : ""}`,
                      "aria-pressed": pinned,
                      disabled: props.busy,
                      onClick: () => {
                        if (!pinned) props.onPin();
                      },
                    },
                    t.manual,
                  ),
                ),
                pinned
                  ? h(
                      "span",
                      { className: "mss-limit-input" },
                      h("label", { className: "mss-sr-only", htmlFor: inputId },
                        fmt(t.manualLimit, { role: roleLabel(props.role) })),
                      h("input", {
                        id: inputId,
                        className: "mss-input",
                        type: "number",
                        min: props.policy.minMB,
                        max: props.policy.maxMB,
                        step: 1,
                        value: props.inputValue,
                        disabled: props.busy,
                        "aria-describedby": `${inputId}-range`,
                        onChange: (event: { target: { value: string } }) =>
                          props.onInput(event.target.value),
                      }),
                      h("span", { className: "mss-muted" }, "MB"),
                      h(
                        "span",
                        { id: `${inputId}-range`, className: "mss-hint mss-num" },
                        fmt(t.limitRangeHint, { min: props.policy.minMB, max: props.policy.maxMB }),
                      ),
                    )
                  : h("span", { className: "mss-muted mss-num" }, `${first.defaultCapMB} MB`),
              )
            : null,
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
            const processTag = tagFor(process, mb);
            return h(
              "div",
              { className: "mss-process", key: `${process.pid}:${process.creation}` },
              h(
                "span",
                { className: "mss-process-pid" },
                h("span", { className: "mss-num" }, String(process.pid)),
                process.subLabel ? h("span", { className: "mss-muted" }, process.subLabel) : null,
                props.debug && process.cpuPercent !== null
                  ? h(
                      "span",
                      { className: "mss-muted mss-num" },
                      `${t.cpu} ${process.cpuPercent.toLocaleString(locale, { maximumFractionDigits: 1 })}%`,
                    )
                  : null,
                h(
                  "button",
                  {
                    type: "button",
                    className: "mss-link-btn",
                    onClick: () => copyText(String(process.pid)),
                  },
                  t.copyPid,
                ),
              ),
              h("span", { className: "mss-num mss-role-resident" }, `${formatMB(mb)} MB`),
              h("span", { className: `mss-tag mss-tag-${processTag.tone} mss-role-state` }, processTag.text),
              h(
                "span",
                { className: "mss-num mss-role-limit-text" },
                process.limitMB !== null ? `${formatMB(process.limitMB)} MB` : "—",
              ),
              h("span", null, ""),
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
      { label: t.optimizeWhen, description: t.optimizeWhenDesc },
      h(
        "div",
        { className: "mss-chips", role: "group", "aria-label": t.optimizeWhen },
        triggers.map((trigger) =>
          h(
            "button",
            {
              type: "button",
              key: trigger.key,
              className: `mss-chip${props.config[trigger.key] ? " mss-chip-on" : ""}`,
              role: "checkbox",
              "aria-checked": props.config[trigger.key],
              disabled: props.disabled || (props.config[trigger.key] && active <= 1),
              onClick: () => props.onTrigger(trigger.key, !props.config[trigger.key]),
            },
            trigger.label,
          ),
        ),
      ),
    ),
    h(
      SettingRow,
      { label: t.delay, description: t.delayDesc },
      h(Slider, {
        label: t.delay,
        min: 0.5,
        max: 10,
        step: 0.5,
        value: props.config.hiddenDelaySeconds,
        disabled: props.disabled,
        format: countValue,
        onChange: (value: number) => props.onField("hiddenDelaySeconds", value),
      }),
    ),
    h(
      SettingRow,
      { label: t.refresh, description: t.refreshDesc },
      h(Slider, {
        label: t.refresh,
        min: 250,
        max: 2000,
        step: 50,
        value: props.config.refreshIntervalMs,
        disabled: props.disabled,
        format: (value: number) => fmt(t.refreshValue, { value }),
        onChange: (value: number) => props.onField("refreshIntervalMs", value),
      }),
    ),
  );
}

function SettingRow(props: {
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
      h("span", { className: "mss-hint" }, props.description),
    ),
    h("div", { className: "mss-setting-control" }, props.children),
  );
}

function Slider(props: {
  label: string;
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
    if (draft !== props.value) props.onChange(draft);
  };
  return h(
    "div",
    { className: "mss-slider" },
    h("span", { className: "mss-slider-end mss-num", "aria-hidden": "true" }, props.format(props.min)),
    h("input", {
      className: "mss-range",
      type: "range",
      min: props.min,
      max: props.max,
      step: props.step,
      value: draft,
      disabled: props.disabled,
      "aria-label": props.label,
      "aria-valuetext": props.format(draft),
      onChange: (event: { target: { value: string } }) => setDraft(Number(event.target.value)),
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
      ),
      h(
        "div",
        { className: "mss-switch-row" },
        h("span", { className: "mss-muted", "aria-hidden": "true" }, props.debug ? t.on : t.off),
        h(
          "button",
          {
            type: "button",
            className: "mss-switch",
            role: "switch",
            "aria-checked": props.debug,
            "aria-label": t.debugMode,
            onClick: () => props.onDebug(!props.debug),
          },
          h("span", { className: "mss-switch-knob", "aria-hidden": "true" }),
        ),
      ),
    ),
    status.lastError
      ? h("div", { className: "mss-banner mss-banner-error", role: "alert" }, localizeEvent(status.lastError))
      : null,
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
            field(t.restored, String(telemetry.lastRestoreRestored)),
            field(t.restoreFailures, String(telemetry.lastRestoreFailures)),
          ),
          h("h3", { className: "mss-h3" }, t.serverAndWindow),
          h(
            "div",
            { className: "mss-fields" },
            field(t.started, time(status.helper.startedAt)),
            field(t.windowState, windowLabel(status.spotify.windowState)),
            field(t.hiddenFor, `${status.spotify.hiddenSeconds} s`),
            field(
              t.clientFocus,
              status.spotify.clientStateAgeSeconds === null
                ? "—"
                : `${status.spotify.clientForeground ? t.on : t.off} · ${status.spotify.clientStateAgeSeconds}s`,
            ),
            field(t.lastRestore, time(telemetry.lastRestoreAt)),
            field(
              t.systemRam,
              `${formatMB(status.memory.systemAvailableMB)} / ${formatMB(status.memory.systemTotalMB)} MB`,
            ),
            field(t.pressure, pressure),
            status.spotify.windowStateReason
              ? field(t.reason, status.spotify.windowStateReason)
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
              onChange: (event: { target: { value: string } }) => setFilter(event.target.value),
            }),
            h(
              "span",
              { className: "mss-muted mss-num" },
              fmt(t.showing, { shown: shown.length, total: status.memory.targets.length }),
            ),
          ),
          shown.length
            ? h(
                "div",
                { className: "mss-table-wrap" },
                h(
                  "table",
                  { className: "mss-table" },
                  h(
                    "thead",
                    null,
                    h(
                      "tr",
                      null,
                      h("th", { scope: "col" }, t.roleColumn),
                      h("th", { scope: "col" }, "PID"),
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
                        h("td", null, tagFor(target, residentMB(status, target)).text),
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
                    h("span", { className: `mss-event-level mss-event-level-${event.level}` }, event.level),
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
                onClick: () => copyText(JSON.stringify(status, null, 2)),
              },
              t.copyStatus,
            ),
            h(
              "button",
              {
                type: "button",
                className: "mss-btn",
                onClick: () =>
                  copyText(
                    status.recentEvents
                      .map((e) => `${e.time} [${e.level}] ${e.message}`)
                      .join("\n"),
                  ),
              },
              t.copyEvents,
            ),
          ),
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
  useEffect(() => {
    const update = (): void =>
      setSeconds(Math.max(0, Math.ceil((props.warning.readyAt - performance.now()) / 1000)));
    update();
    const timer = window.setInterval(update, 250);
    function onKey(event: KeyboardEvent): void {
      if (event.key === "Escape") props.onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("keydown", onKey);
    };
  }, [props.warning.readyAt]);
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
        onClick: (event: { stopPropagation: () => void }) => event.stopPropagation(),
      },
      h(
        "h2",
        { id: "mss-warning-title", className: "mss-h2" },
        fmt(t.lowLimitTitle, { role: roleLabel(props.warning.role) }),
      ),
      h(
        "p",
        { "aria-live": "polite" },
        `${fmt(t.lowLimitWarning, { capMB: props.warning.capMB, defaultMB: props.warning.defaultMB })} ${
          ready ? t.lowLimitReady : fmt(t.lowLimitWait, { countdown: countValue(seconds) })
        }`,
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
            className: "mss-btn mss-btn-danger",
            disabled: !ready,
            onClick: () => props.onConfirm(remember),
          },
          ready ? t.confirmLowLimit : fmt(t.waitBeforeApply, { seconds }),
        ),
        h(
          "button",
          { type: "button", className: "mss-btn", autoFocus: true, onClick: props.onCancel },
          t.cancel,
        ),
      ),
    ),
  );
}
