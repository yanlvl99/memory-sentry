
import {
  clearManualCap,
  fetchStatus,
  INSTALL_GUIDE_URL,
  ISSUES_URL,
  RELEASES_URL,
  REPO_URL,
  saveConfig,
  sendWindowState,
  setManualCap,
  trimProcess,
  trimRole,
} from "./api";
import { ApiError, scopeKey, type Config, type Role, type Status, type Target } from "./contract";
import { errorText, fmt, levelLabel, locale, localizeEvent, t, windowLabel } from "./i18n";
import { Fragment, h, useEffect, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from "./react";
import { fetchLatestUpdate, validCachedUpdate, type UpdateInfo } from "./update";

type Connection = "loading" | "online" | "lost" | "missing" | "incompatible";
type Screen = "overview" | "settings" | "diagnostics" | "update";
type TriggerKey = "optimizeWhenBackground" | "optimizeWhenMinimized" | "optimizeWhenHidden";
const TRIGGER_KEYS: TriggerKey[] = ["optimizeWhenBackground", "optimizeWhenMinimized", "optimizeWhenHidden"];
const MENU_WIDTH = 264;

const ROLE_ORDER: Role[] = ["Main", "Audio", "Renderer", "GPU", "Utility", "Helper", "Crashpad"];
// Bar segments and role dots share these colours.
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
// No over-limit state: the Windows cap does not allow one.
function roleState(processes: Target[], enabled: boolean, shouldCap: boolean): { text: string; tone: string } {
  if (!enabled) return { text: t.disabled, tone: "" };
  const capped = processes.filter((p) => p.capped).length;
  if (capped === processes.length) return { text: t.capped, tone: "on" };
  if (capped > 0) return { text: t.partlyApplied, tone: shouldCap ? "warn" : "" };
  return { text: t.notApplied, tone: shouldCap ? "warn" : "" };
}
function shouldCap(status: Status): boolean {
  const c = status.config;
  return c.enabled && ((status.spotify.windowState === "background-visible" && c.optimizeWhenBackground) ||
    (status.spotify.windowState === "minimized" && c.optimizeWhenMinimized) ||
    (status.spotify.windowState === "hidden" && c.optimizeWhenHidden));
}
function limitScope(target: Target, tag?: string): { pinned: number | null; inherited: number } {
  return {
    pinned: tag ? target.tagManualCapMB : target.roleManualCapMB,
    inherited: tag ? target.roleManualCapMB ?? target.defaultCapMB : target.defaultCapMB,
  };
}

function ExtLink(props: {
  href: string;
  className: string;
  label: string;
  title?: string;
  children?: ReactNode;
}): ReactElement {
  return h(
    "a",
    {
      className: props.className,
      href: props.href,
      target: "_blank",
      rel: "noopener noreferrer",
      title: props.title,
      "aria-label": `${props.label} (${t.opensNewTab})`,
    },
    props.children,
  );
}

function banner(text: string, tone: "" | "warn" | "error" = "", role?: string): ReactElement {
  return h(
    "div",
    {
      className: `mss-banner${tone ? ` mss-banner-${tone}` : ""}`,
      role: role ?? (tone === "error" ? "alert" : "status"),
    },
    text,
  );
}

function clampMenu(x: number, y: number, height: number): { x: number; y: number } {
  return {
    x: Math.max(8, Math.min(x, innerWidth - MENU_WIDTH - 16)),
    y: Math.max(8, Math.min(y, innerHeight - height - 8)),
  };
}

function MenuShell(props: {
  className: string;
  role: string;
  label: string;
  x: number;
  y: number;
  onClose: () => void;
  children?: ReactNode;
}): ReactElement {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ x: props.x, y: props.y });
  useLayoutEffect(() => {
    const fit = (): void => {
      const rect = ref.current?.getBoundingClientRect();
      if (!rect) return;
      const dx = rect.right > innerWidth - 8 ? innerWidth - 8 - rect.right : rect.left < 8 ? 8 - rect.left : 0;
      const dy = rect.bottom > innerHeight - 8 ? innerHeight - 8 - rect.bottom : rect.top < 8 ? 8 - rect.top : 0;
      if (dx || dy) setPos((p) => ({ x: p.x + dx, y: p.y + dy }));
    };
    fit();
    addEventListener("resize", fit);
    return () => removeEventListener("resize", fit);
  }, [pos.x, pos.y]);
  return h(
    "div",
    {
      className: "mss-menu-backdrop",
      onClick: props.onClose,
      onContextMenu: (event: { preventDefault: () => void }) => {
        event.preventDefault();
        props.onClose();
      },
    },
    h(
      "div",
      {
        className: props.className,
        role: props.role,
        "aria-label": props.label,
        ref: (node: HTMLDivElement | null) => { ref.current = node; },
        style: { left: `${pos.x}px`, top: `${pos.y}px` },
        onClick: (event: { stopPropagation: () => void }) => event.stopPropagation(),
      },
      props.children,
    ),
  );
}
function countValue(count: number): string {
  return fmt(count === 1 ? t.second : t.seconds, { value: count.toLocaleString(locale) });
}
async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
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
  }
}

// Redacted: no token, paths, PIDs or track names.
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

function useOverflow(deps: unknown[]): [(node: HTMLElement | null) => void, boolean] {
  const node = useRef<HTMLElement | null>(null);
  const [overflows, setOverflows] = useState(false);
  useEffect(() => {
    const check = (): void => {
      const el = node.current;
      setOverflows(!!el && (el.scrollHeight > el.clientHeight || el.scrollWidth > el.clientWidth));
    };
    check();
    addEventListener("resize", check);
    return () => removeEventListener("resize", check);
  }, deps);
  return [(el) => { node.current = el; }, overflows];
}

export function App(): ReactElement {
  const [status, setStatus] = useState<Status | null>(null);
  const [connection, setConnection] = useState<Connection>("loading");
  const [errorDetail, setErrorDetail] = useState("");
  const [saving, setSaving] = useState(false);
  const [busy, setBusy] = useState(false);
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
  const [limitMenu, setLimitMenu] = useState<{ x: number; y: number; role: Role; tag?: string | undefined; pid: number; custom: boolean } | null>(null);
  const menuTrigger = useRef<Element | null>(null);
  const closeMenu = (): void => {
    setMenu(null);
    setLimitMenu(null);
    (menuTrigger.current as HTMLElement | null)?.focus?.();
  };
  useEffect(() => {
    if (!menu) return;
    document.querySelector<HTMLElement>(".mss-menu-item:not([aria-disabled=\"true\"])")?.focus();
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape" || event.key === "Tab") closeMenu();
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const items = [...document.querySelectorAll<HTMLElement>(".mss-menu-item:not([aria-disabled=\"true\"])")];
        const at = items.indexOf(document.activeElement as HTMLElement);
        items[(at + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [menu !== null]);
  useEffect(() => {
    if (!limitMenu) return;
    if(!limitMenu.custom)document.querySelector<HTMLElement>(".mss-menu-choice")?.focus();
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") closeMenu();
      if (["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft"].includes(event.key)) {
        const choices = [...document.querySelectorAll<HTMLElement>(".mss-menu-choice")];
        const at = choices.indexOf(document.activeElement as HTMLElement);
        if (at >= 0) {
          event.preventDefault();
          const delta = event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : -1;
          choices[(at + delta + choices.length) % choices.length]?.focus();
        }
      }
      if (event.key === "Tab") {
        const items = [...document.querySelectorAll<HTMLElement>(".mss-limit-menu button,.mss-limit-menu input")];
        const at = items.indexOf(document.activeElement as HTMLElement);
        event.preventDefault();
        items[(at + (event.shiftKey ? -1 : 1) + items.length) % items.length]?.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [limitMenu !== null, limitMenu?.custom]);
  useEffect(() => {
    if (!menu && !limitMenu) return;
    const close = (): void => { setMenu(null); setLimitMenu(null); };
    addEventListener("resize", close);
    return () => removeEventListener("resize", close);
  }, [menu, limitMenu]);
  const lastSignature = useRef("");
  useEffect(() => {
    if (expandedRole) document.getElementById("mss-detail-back")?.focus();
  }, [expandedRole]);

  useEffect(() => {
    if (!notice || notice.error) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice]);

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
      timer = setTimeout(() => void tick(), delay);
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

  const focusTab = (screen: Screen): void => { setTimeout(() => document.getElementById(`mss-tab-${screen}`)?.focus(), 0); };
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
      const fresh = Date.now() - raw.at < 86400000;
      if (!raw.update) return { update: null, fresh };
      const update = validCachedUpdate(raw.update, installed);
      return update ? { update, fresh } : null;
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
      if (cached) setUpdate(cached.update);
      if (manual) setUpdateMessage(t.updateCheckFailed);
    } finally {
      setCheckingUpdate(false);
    }
  }

  const installedVersion = status?.helper.version;
  useEffect(() => {
    if (installedVersion) void checkUpdate(false);
  }, [installedVersion, autoUpdateCheck]);

  async function persist(next: Config): Promise<boolean> {
    if (!status) return false;
    const previous = status.config;
    setSaving(true);
    setMessage(null);
    setStatus((current) => (current ? { ...current, config: next } : current));
    try {
      const saved = await saveConfig(next);
      setStatus((current) => (current ? { ...current, config: saved } : current));
      return true;
    } catch (err) {
      setStatus((current) => (current ? { ...current, config: previous } : current));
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
    const active = TRIGGER_KEYS.filter((k) => config[k]).length;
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
      setNotice({ text: done(updated), error: false });
    } catch (err) {
      setNotice({ text: errorText(err), error: true });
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

  function clearManual(role: Role, tag?: string): Promise<void> {
    const key = scopeKey(role, tag);
    return runAction(
      () => clearManualCap(role, tag),
      () => {
        setManualInputs((prev) => ({ ...prev, [key]: "" }));
        return t.limitCleared;
      },
    );
  }

  function commitManual(first: Target, value: string, tag?: string): boolean {
    const role = first.role;
    const key = scopeKey(role, tag);
    const currentCap = tag ? first.tagManualCapMB : first.roleManualCapMB;
    if (!config || busy || connection !== "online" || !config.enabled) return false;
    const origin = origins.current.get(key) ?? (currentCap === null ? "" : String(currentCap));
    origins.current.delete(key);
    if (!value.trim()) {
      setMessage(null);
      setManualInputs((prev) => ({ ...prev, [key]: origin }));
      setManualInvalid((prev) => ({ ...prev, [key]: false }));
      return false;
    }
    const capMB = Number(value);
    if (!Number.isInteger(capMB) || capMB < config.policy.minMB || capMB > config.policy.maxMB) {
      setManualInvalid((prev) => ({ ...prev, [key]: true }));
      setMessage({
        text: fmt(t.limitRange, { min: config.policy.minMB, max: config.policy.maxMB }),
        error: true,
      });
      return false;
    }
    setManualInvalid((prev) => ({ ...prev, [key]: false }));
    setMessage(null);
    if (capMB === currentCap) return true;
    if (capMB < first.defaultCapMB && stored("mss.skipLowLimit") !== "1") {
      setWarning({ role, tag, capMB, defaultMB: first.defaultCapMB, previousValue: origin, readyAt: performance.now() + 5000 });
      return true;
    }
    void applyManual(role, capMB, tag);
    return true;
  }

  function applyDebug(next: boolean): void {
    setDebug(next);
    store("mss.debugMode", next ? "1" : "0");
  }

  const copyDiag = (): void => void copyWithFeedback(redactedDiagnostic(status), t.diagnosticCopied);
  const visibleUpdate = update && dismissedUpdate !== update.version ? update : null;
  const effectiveScreen: Screen = screen === "update" && !update ? "overview" : screen;
  const header = h(Header, {
    connection,
    enabled: status?.config.enabled,
    screen: effectiveScreen,
    updateAvailable: visibleUpdate !== null || effectiveScreen === "update",
    onScreen: setScreen,
  });
  const noticeBanner = notice
    ? h("div", {
        className: `mss-toast${notice.error ? " mss-toast-error" : ""}`,
        role: notice.error ? "alert" : "status",
      },
        h("span", { className: "mss-toast-icon", "aria-hidden": "true" },
          notice.error ? "!" : h(Icon, { name: "check" })),
        h("span", { className: "mss-toast-text" }, notice.text),
        h("button", { type: "button", className: "mss-toast-close", "aria-label": t.dismiss,
          onClick: () => setNotice(null) }, "×"))
    : null;
  const panel = (...content: ReactNode[]): ReactElement =>
    h(
      "div",
      {
        role: "tabpanel",
        id: `mss-panel-${effectiveScreen}`,
        "aria-labelledby": `mss-tab-${effectiveScreen}`,
      },
      ...content,
    );
  const shell = (content: ReactElement): ReactElement =>
    h("main", { className: "mss-page" }, header, noticeBanner, panel(content));

  if (connection === "incompatible" && !status) {
    return shell(
      h(NoticePanel, { title: t.incompatibleTitle, body: t.incompatibleBody, detail: errorDetail, onCopy: copyDiag }),
    );
  }
  if (connection === "missing") {
    return shell(
      h(OfflinePanel, {
        onCopy: copyDiag,
        onRetry: () => {
          setConnection("loading");
          setReloadNonce((n) => n + 1);
        },
      }),
    );
  }
  if (!status || !config) {
    return shell(
      h(
        "section",
        { className: "mss-loading", role: "status" },
        h("span", { className: "mss-spinner", "aria-hidden": "true" }),
        t.loading,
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
  const detailEntry = roles.find((entry) => entry.role === expandedRole) ?? null;
  const roleProps = (entry: { role: Role; processes: Target[] }) => ({
    status,
    role: entry.role,
    processes: entry.processes,
    editable,
    menuPid: menu?.target?.pid ?? null,
    menuOpen: menu?.role === entry.role,
    openLimit: limitMenu?.role === entry.role ? scopeKey(limitMenu.role, limitMenu.tag) : null,
    busy,
    debug,
    onToggle: () => setExpandedRole(entry.role),
    onMenu: (x: number, y: number, target: Target | null) => {
      menuTrigger.current = document.activeElement;
      setMenu({ ...clampMenu(x, y, target ? 166 : 134), target, role: entry.role });
    },
  });

  return h(
    "main",
    { className: "mss-page" },
    header,
    noticeBanner,
    status.lastError ? banner(localizeEvent(status.lastError), "error") : null,
    connection === "lost" ? banner(t.connectionLost, "warn") : null,
    connection === "incompatible"
      ? banner(`${t.incompatibleTitle}. ${t.incompatibleBody}`, "warn", "alert")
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
              focusTab("overview");
            },
          }),
        )
      : null,
    effectiveScreen === "overview"
      ? panel(
    detailEntry
      ? h(RoleDetail, {
          ...roleProps(detailEntry),
          onBack: () => {
            setExpandedRole(null);
            setTimeout(() => document.getElementById(`mss-role-${detailEntry.role}`)?.focus(), 0);
          },
          onLimitMenu: (x: number, y: number, target: Target, tag?: string) => {
            menuTrigger.current = document.activeElement;
            const { pinned, inherited } = limitScope(target, tag);
            const key = scopeKey(detailEntry.role, tag);
            origins.current.delete(key);
            setManualInputs((prev) => ({ ...prev, [key]: String(pinned ?? inherited) }));
            setManualInvalid((prev) => ({ ...prev, [key]: false }));
            setLimitMenu({
              ...clampMenu(x, y, 248),
              role: detailEntry.role,
              tag,
              pid: target.pid,
              custom: pinned !== null,
            });
          },
        })
      : null,
    !detailEntry ? h(
      "section",
      { className: "mss-summary", "aria-labelledby": "mss-total-label" },
      h(
        "div",
        null,
        h("div", { id: "mss-total-label", className: "mss-total-label" }, t.totalResident),
        h(
          "div",
          { className: "mss-total" },
          targets.length ? `${formatMB(totalMB)} MB` : "—",
        ),
        h(
          "div",
          { className: "mss-summary-meta" },
          windowLabel(status.spotify.windowState),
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
    ) : null,
    !detailEntry && !config.enabled && cappedCount
      ? h("p", { className: "mss-disabled-note", role: "status" },
          cappedCount === 1 ? t.disabledRestoringOne : fmt(t.disabledRestoring, { count: cappedCount }))
      : null,
    !detailEntry && targets.length && totalMB > 0
      ? h(
          "div",
          { className: "mss-composition-wrap" },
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
                  className: "mss-seg",
                  tabIndex: -1,
                  style: {
                    width: `${Math.max(1.5, (mb / totalMB) * 100)}%`,
                    background: ROLE_COLORS[target.role],
                  },
                  "aria-label": `${target.role}${target.subLabel ? ` ${target.subLabel}` : ""} · ${formatMB(mb)} MB · ${pct}%`,
                  onClick: () => setExpandedRole(target.role),
                });
              }),
          ),
        )
      : null,
    detailEntry
      ? null
      : targets.length === 0
      ? h("p", { className: "mss-empty", role: "status" }, t.noProcesses)
      : h(
          "section",
          { className: "mss-roles", "aria-labelledby": "mss-roles-title" },
          h(
            "div",
            { className: "mss-roles-head" },
            h("h2", { id: "mss-roles-title", className: "mss-h2" }, t.rolesTitle),
          ),
          h(
            "div",
            { className: "mss-role-head", "aria-hidden": "true" },
            h("span", null, ""),
            h("span", { className: "mss-num" }, t.memoryColumn),
            h("span", null, t.limitColumn),
            h("span", null, ""),
          ),
          roles.map((entry) => h(RoleRow, { key: entry.role, ...roleProps(entry) })),
        ),
    message ? banner(message.text, message.error ? "error" : "") : null,
          )
      : null,
    effectiveScreen === "settings"
      ? panel(
    h(Settings, {
      config,
      saving,
      disabled: saving || connection !== "online" || !config.enabled,
      onTrigger: setTrigger,
      onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) =>
        void persist({ ...config, [key]: value }),
    }),
    message ? banner(message.text, message.error ? "error" : "") : null,
          h(
      "details",
      { className: "mss-fineprint" },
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
      onOpenUpdate: () => { setScreen("update"); focusTab("update"); },
      onCopy: copyDiag,
      autoCheck: autoUpdateCheck,
      onAutoCheck: (next: boolean) => {
        setAutoUpdateCheck(next);
        store("mss.updateCheck", next ? "1" : "0");
      },
    }),
          )
      : null,
    effectiveScreen === "diagnostics"
      ? panel(
          h(Diagnostics, { status, debug, onDebug: applyDebug, onCopy: (text: string, msg?: string) => void copyWithFeedback(text, msg) }),
        )
      : null,
    limitMenu
      ? (() => {
          const target = targets.find((x) => x.pid === limitMenu.pid && x.role === limitMenu.role);
          if (!target) return null;
          const tag = limitMenu.tag;
          const key = scopeKey(limitMenu.role, tag);
          const { pinned, inherited } = limitScope(target, tag);
          const inheritedLabel = tag && target.roleManualCapMB !== null ? t.fromRole : t.automatic;
          const scope = tag ?? t.allRoleProcesses;
          const invalid = manualInvalid[key] ?? false;
          const value = manualInputs[key] ?? (pinned !== null ? String(pinned) : String(inherited));
          const apply = (): void => {
            if (!value.trim()) {
              setManualInvalid((prev) => ({ ...prev, [key]: true }));
              return;
            }
            if (commitManual(target, value, tag)) closeMenu();
          };
          return h(
            MenuShell,
            {
              className: "mss-menu mss-limit-menu",
              role: "dialog",
              label: fmt(t.limitFor, { scope }),
              x: limitMenu.x,
              y: limitMenu.y,
              onClose: closeMenu,
            },
              h("div", { className: "mss-menu-head" }, fmt(t.limitFor, { scope })),
              h("div", { role: "radiogroup" },
              h(
                "button",
                {
                  type: "button",
                  className: "mss-menu-item mss-menu-choice",
                  role: "radio", "aria-checked": pinned === null && !limitMenu.custom,
                  tabIndex: pinned === null && !limitMenu.custom ? 0 : -1,
                  onClick: () => {
                    if (pinned !== null) void clearManual(limitMenu.role, tag);
                    closeMenu();
                  },
                },
                h("span", { className: "mss-menu-check" }, pinned === null && !limitMenu.custom ? h(Icon, { name: "check" }) : null),
                h("span", null, inheritedLabel),
                h("span", { className: "mss-num mss-muted" }, `${inherited} MB`),
              ),
              h(
                "button",
                {
                  type: "button",
                  className: "mss-menu-item mss-menu-choice",
                  role: "radio", "aria-checked": pinned !== null || limitMenu.custom,
                  tabIndex: pinned !== null || limitMenu.custom ? 0 : -1,
                  onClick: () => setLimitMenu({ ...limitMenu, custom: true }),
                },
                h("span", { className: "mss-menu-check" }, pinned !== null || limitMenu.custom ? h(Icon, { name: "check" }) : null),
                h("span", null, t.customLimit),
              ),
              ),
              limitMenu.custom
                ? h(
                    "div",
                    { className: "mss-limit-custom" },
                    h(
                      "label",
                      { className: "mss-limit-field" },
                      h("span", { className: "mss-sr-only" }, fmt(t.limitFor, { scope })),
                      h("input", {
                        className: `mss-input mss-limit-value${invalid ? " mss-input-invalid" : ""}`,
                        type: "number",
                        min: config.policy.minMB,
                        max: config.policy.maxMB,
                        step: 1,
                        value,
                        autoFocus: true,
                        "aria-invalid": invalid || undefined,
                        "aria-describedby": invalid ? "mss-limit-menu-error" : "mss-limit-menu-hint",
                        onFocus: () => {
                          if (!origins.current.has(key)) origins.current.set(key, pinned !== null ? String(pinned) : "");
                        },
                        onChange: (event: { target: { value: string } }) => {
                          setManualInputs((prev) => ({ ...prev, [key]: event.target.value }));
                          setManualInvalid((prev) => ({ ...prev, [key]: false }));
                        },
                        onKeyDown: (event: { key: string; preventDefault: () => void }) => {
                          if (event.key === "Enter") { event.preventDefault(); apply(); }
                        },
                      }),
                      h("span", { className: "mss-muted" }, "MB"),
                    ),
                    h(
                      "button",
                      { type: "button", className: "mss-btn mss-btn-primary mss-btn-small", onClick: apply },
                      t.applyLimit,
                    ),
                    h(
                      "span",
                      {
                        id: invalid ? "mss-limit-menu-error" : "mss-limit-menu-hint",
                        className: `mss-hint${invalid ? " mss-error-text" : ""}`,
                        role: invalid ? "alert" : undefined,
                      },
                      fmt(t.limitRange, { min: config.policy.minMB, max: config.policy.maxMB }),
                    ),
                  )
                : null,
          );
        })()
      : null,
    menu
      ? h(
          MenuShell,
          {
            className: "mss-menu",
            role: "menu",
            label: t.processActions,
            x: menu.x,
            y: menu.y,
            onClose: closeMenu,
          },
            h("div", { className: "mss-menu-head" },
              menu.target?.subLabel ?? menu.role),
            menu.target
              ? h("button", { type: "button", role: "menuitem", tabIndex: -1,
                  className: `mss-menu-item${editable ? "" : " mss-disabled"}`,
                  "aria-disabled": !editable || undefined,
                  onClick: () => { if (!editable) return; void runAction(() => trimProcess(menu.target!.pid, menu.target!.creation), () => t.trimDone); closeMenu(); } }, t.trimThis)
              : null,
            h("button", { type: "button", role: "menuitem", tabIndex: -1,
                  className: `mss-menu-item${editable ? "" : " mss-disabled"}`,
                  "aria-disabled": !editable || undefined,
                  onClick: () => { if (!editable) return; void runAction(() => trimRole(menu.role), () => t.trimDone); closeMenu(); } },
                  fmt(t.trimAllRole, { role: menu.role })),
            menu.target
              ? h("button", { type: "button", role: "menuitem", tabIndex: -1, className: "mss-menu-item mss-num",
                  onClick: () => { void copyWithFeedback(String(menu.target!.pid)); closeMenu(); } }, `${t.copyPid} ${menu.target.pid}`)
              : null,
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

// Octicons 16 (MIT).
type IconName = "chevron-right" | "arrow-left" | "kebab-horizontal" | "check" | "copy" | "download" | "link-external" | "github";
const ICON_PATHS: Record<IconName, string[]> = {
  "chevron-right": ["M6.22 3.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06l-4.25 4.25a.751.751 0 0 1-1.042-.018.751.751 0 0 1-.018-1.042L9.94 8 6.22 4.28a.75.75 0 0 1 0-1.06Z"],
  "arrow-left": ["M7.78 12.53a.75.75 0 0 1-1.06 0L2.47 8.28a.75.75 0 0 1 0-1.06l4.25-4.25a.751.751 0 0 1 1.042.018.751.751 0 0 1 .018 1.042L4.81 7h7.44a.75.75 0 0 1 0 1.5H4.81l2.97 2.97a.75.75 0 0 1 0 1.06Z"],
  "kebab-horizontal": ["M8 9a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM1.5 9a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3Zm13 0a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3Z"],
  "check": ["M13.78 4.22a.75.75 0 0 1 0 1.06l-7.25 7.25a.75.75 0 0 1-1.06 0L2.22 9.28a.751.751 0 0 1 .018-1.042.751.751 0 0 1 1.042-.018L6 10.94l6.72-6.72a.75.75 0 0 1 1.06 0Z"],
  "copy": ["M0 6.75C0 5.784.784 5 1.75 5h1.5a.75.75 0 0 1 0 1.5h-1.5a.25.25 0 0 0-.25.25v7.5c0 .138.112.25.25.25h7.5a.25.25 0 0 0 .25-.25v-1.5a.75.75 0 0 1 1.5 0v1.5A1.75 1.75 0 0 1 9.25 16h-7.5A1.75 1.75 0 0 1 0 14.25Z", "M5 1.75C5 .784 5.784 0 6.75 0h7.5C15.216 0 16 .784 16 1.75v7.5A1.75 1.75 0 0 1 14.25 11h-7.5A1.75 1.75 0 0 1 5 9.25Zm1.75-.25a.25.25 0 0 0-.25.25v7.5c0 .138.112.25.25.25h7.5a.25.25 0 0 0 .25-.25v-7.5a.25.25 0 0 0-.25-.25Z"],
  "download": ["M2.75 14A1.75 1.75 0 0 1 1 12.25v-2.5a.75.75 0 0 1 1.5 0v2.5c0 .138.112.25.25.25h10.5a.25.25 0 0 0 .25-.25v-2.5a.75.75 0 0 1 1.5 0v2.5A1.75 1.75 0 0 1 13.25 14Z", "M7.25 7.689V2a.75.75 0 0 1 1.5 0v5.689l1.97-1.969a.749.749 0 1 1 1.06 1.06l-3.25 3.25a.749.749 0 0 1-1.06 0L4.22 6.78a.749.749 0 1 1 1.06-1.06l1.97 1.969Z"],
  "link-external": ["M3.75 2h3.5a.75.75 0 0 1 0 1.5h-3.5a.25.25 0 0 0-.25.25v8.5c0 .138.112.25.25.25h8.5a.25.25 0 0 0 .25-.25v-3.5a.75.75 0 0 1 1.5 0v3.5A1.75 1.75 0 0 1 12.25 14h-8.5A1.75 1.75 0 0 1 2 12.25v-8.5C2 2.784 2.784 2 3.75 2Zm6.854-1h4.146a.25.25 0 0 1 .25.25v4.146a.25.25 0 0 1-.427.177L13.03 4.03 9.28 7.78a.751.751 0 0 1-1.042-.018.751.751 0 0 1-.018-1.042l3.75-3.75-1.543-1.543A.25.25 0 0 1 10.604 1Z"],
  "github": ["M12 1C5.923 1 1 5.923 1 12c0 4.867 3.149 8.979 7.521 10.436c.55.096.756-.233.756-.522c0-.262-.013-1.128-.013-2.049c-2.764.509-3.479-.674-3.699-1.292c-.124-.317-.66-1.293-1.127-1.554c-.385-.207-.936-.715-.014-.729c.866-.014 1.485.797 1.691 1.128c.99 1.663 2.571 1.196 3.204.907c.096-.715.385-1.196.701-1.471c-2.448-.275-5.005-1.224-5.005-5.432c0-1.196.426-2.186 1.128-2.956c-.111-.275-.496-1.402.11-2.915c0 0 .921-.288 3.024 1.128a10.2 10.2 0 0 1 2.75-.371c.936 0 1.871.123 2.75.371c2.104-1.43 3.025-1.128 3.025-1.128c.605 1.513.221 2.64.111 2.915c.701.77 1.127 1.747 1.127 2.956c0 4.222-2.571 5.157-5.019 5.432c.399.344.743 1.004.743 2.035c0 1.471-.014 2.654-.014 3.025c0 .289.206.618.756.522C19.851 20.979 23 16.854 23 12c0-6.077-4.922-11-11-11"],
};
function Icon(props: { name: IconName; size?: number }): ReactElement {
  const size = props.size ?? 16;
  return h(
    "svg",
    {
      className: "mss-icon",
      width: size,
      height: size,
      viewBox: props.name === "github" ? "0 0 24 24" : "0 0 16 16",
      fill: "currentColor",
      "aria-hidden": "true",
      focusable: "false",
    },
    ICON_PATHS[props.name].map((d) => h("path", { key: d, d })),
  );
}


// Mark: composition bar on a 32-unit grid (see docs/FRONTEND.md).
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
    },
    h("rect", { width: 32, height: 32, rx: 7, fill: "#252525" }),
    segments.map(([x, width, fill]) =>
      h("rect", { key: x, x, y: 11, width, height: 10, rx: 1, fill }),
    ),
  );
}

function Segmented(props: {
  label: string;
  value: string;
  disabled: boolean;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}): ReactElement {
  const move = (from: number, delta: number): void => {
    if (props.disabled) return;
    const next = props.options[(from + delta + props.options.length) % props.options.length];
    if (!next) return;
    props.onChange(next.value);
    setTimeout(() => {
      document
        .getElementById(`mss-seg-${next.value}`)
        ?.focus();
    }, 0);
  };
  return h(
    "div",
    {
      className: "mss-mode",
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
          id: `mss-seg-${option.value}`,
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

const NAV: { screen: Screen; label: string }[] = [
  { screen: "overview", label: t.navOverview },
  { screen: "settings", label: t.navSettings },
  { screen: "diagnostics", label: t.navDiagnostics },
];

function Header(props: {
  connection: Connection;
  enabled?: boolean | undefined;
  screen: Screen;
  updateAvailable: boolean;
  onScreen: (screen: Screen) => void;
}): ReactElement {
  const navRef = useRef<HTMLElement | null>(null);
  const [navStart, setNavStart] = useState(false);
  const [navEnd, setNavEnd] = useState(true);
  const checkNav = (): void => {
    const nav = navRef.current;
    setNavStart(!!nav && nav.scrollLeft > 0);
    setNavEnd(!nav || nav.scrollLeft + nav.clientWidth >= nav.scrollWidth - 1);
  };
  useEffect(() => {
    document.getElementById(`mss-tab-${props.screen}`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
    checkNav();
    addEventListener("resize", checkNav);
    return () => removeEventListener("resize", checkNav);
  }, [props.screen, props.updateAvailable]);
  const label = props.connection === "online" && props.enabled === false
    ? t.disabled
    : { online: "", lost: t.reconnecting, loading: t.waiting, missing: t.unavailable, incompatible: t.unavailable }[props.connection];
  const tone = label === t.disabled ? "disabled" : props.connection === "lost" || props.connection === "loading" ? "warn" : "error";
  return h(
    "header",
    { className: "mss-header" },
    h(
      "nav",
      {
        className: `mss-nav${navStart ? " mss-nav-more-left" : ""}${navEnd ? "" : " mss-nav-more"}`,
        role: "tablist",
        "aria-label": t.title,
        ref: (node: HTMLElement | null) => { navRef.current = node; },
        onScroll: checkNav,
      },
      (() => {
        const items = [
          ...NAV,
          ...(props.updateAvailable
            ? [{ screen: "update" as Screen, label: t.updateAvailable }]
            : []),
        ];
        const select = (index: number): void => {
          const item = items[(index + items.length) % items.length];
          if (!item) return;
          props.onScreen(item.screen);
          setTimeout(() => document.getElementById(`mss-tab-${item.screen}`)?.focus(), 0);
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
            item.label,
            item.screen === "update"
              ? h("span", { className: "mss-tab-dot", "aria-hidden": "true" })
              : null,
          ),
        );
      })(),
    ),
    h(
        "div",
        { className: "mss-header-actions" },
        label
          ? h(
              "span",
              { className: `mss-status mss-status-${tone}`, role: "status" },
              h("span", { className: "mss-dot", "aria-hidden": "true" }),
              label,
            )
          : null,
        h(
          ExtLink,
          {
            className: "mss-icon-btn",
            href: REPO_URL,
            title: t.github,
            label: t.github,
          },
          h(Icon, { name: "github", size: 20 }),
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
  const [notesRef, notesOverflow] = useOverflow([update.notes.length]);
  return h(
    "section",
    { className: "mss-update", "aria-labelledby": "mss-update-title" },
    h(
      "div",
      { className: "mss-up-head" },
      h(BrandMark, null),
      h(
        "div",
        null,
        h("h2", { id: "mss-update-title", className: "mss-h2" }, t.updateTitle),
        h(
          "div",
          { className: "mss-hint mss-num" },
          `v${props.current} → v${update.version}` + (published ? ` · ${published}` : ""),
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
            {
              className: "mss-update-notes",
              ref: notesRef,
              tabIndex: notesOverflow ? 0 : undefined,
              role: "region",
              "aria-label": t.updateNotes,
            },
            update.notes.map((note, index) => h("li", { key: `${index}-${note}` }, note)),
          ),
        )
      : null,
    h(
      "div",
      { className: "mss-actions" },
      h(
        ExtLink,
        {
          className: "mss-btn mss-btn-primary",
          href: update.downloadUrl,
          label: fmt(t.downloadUpdate, { arch: update.architecture }),
        },
        h(Icon, { name: "download" }), fmt(t.downloadUpdate, { arch: update.architecture }),
      ),
      h(
        ExtLink,
        {
          className: "mss-btn",
          href: update.url,
          label: t.viewRelease,
        },
        h(Icon, { name: "link-external" }),
        t.viewRelease,
      ),
      h("button", { type: "button", className: "mss-link-btn", onClick: props.onLater }, t.updateLater),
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
  onCopy: () => void;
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
    h("div", { className: "mss-about-head" }, h(BrandMark, null),
      h("h2", { id: "mss-about-title", className: "mss-h2" }, t.title)),
    h(
      "div",
      { className: "mss-about" },
      row(t.currentVersion, `v${props.version}`),
      props.update ? row(t.latestVersion, `v${props.update.version}`) : null,
      row(
        t.updates,
        props.update
          ? h(
              "button",
              { type: "button", className: "mss-link-btn mss-num", onClick: props.onOpenUpdate },
              t.viewUpdate,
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
          ExtLink,
          {
            className: "mss-about-link",
            href: REPO_URL,
            label: t.github,
          },
          h(Icon, { name: "link-external" }),
          REPO_URL.replace("https://github.com/", ""),
        ),
      ),
      row(
        t.contact,
        h(
          "span",
          { className: "mss-sup" },
          h(CopyDiagnosticButton, { onCopy: props.onCopy }),
          h(
            ExtLink,
            {
              className: "mss-about-link",
              href: ISSUES_URL,
              label: `${t.contact}: ${t.issues}`,
            },
            h(Icon, { name: "link-external" }),
            t.issues,
          ),
        ),
      ),
    ),
    props.message ? banner(props.message) : null,
  );
}

function CopyDiagnosticButton(props: { onCopy: () => void }): ReactElement {
  return h(
    "button",
    { type: "button", className: "mss-btn", onClick: props.onCopy },
    h(Icon, { name: "copy" }),
    t.copyDiagnostic,
  );
}

export function NoticePanel(props: { title: string; body: string; detail?: string; onCopy?: () => void }): ReactElement {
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
        ExtLink,
        {
          className: "mss-btn mss-btn-primary",
          href: RELEASES_URL,
          label: t.downloadSetup,
        },
        t.downloadSetup,
      ),
      h(
        ExtLink,
        {
          className: "mss-btn",
          href: ISSUES_URL,
          label: t.contact,
        },
        t.contact,
      ),
      props.onCopy ? h(CopyDiagnosticButton, { onCopy: props.onCopy }) : null,
    ),
  );
}

function OfflinePanel(props: { onRetry: () => void; onCopy: () => void }): ReactElement {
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
        ExtLink,
        {
          className: "mss-btn",
          href: RELEASES_URL,
          label: t.downloadSetup,
        },
        t.downloadSetup,
      ),
      h(
        ExtLink,
        {
          className: "mss-btn",
          href: INSTALL_GUIDE_URL,
          label: t.installGuide,
        },
        t.installGuide,
      ),
      h(CopyDiagnosticButton, { onCopy: props.onCopy }),
    ),
  );
}

interface RoleRowProps {
  status: Status;
  role: Role;
  processes: Target[];
  editable: boolean;
  busy: boolean;
  debug: boolean;
  menuPid: number | null;
  menuOpen: boolean;
  openLimit: string | null;
  onToggle: () => void;
  onMenu: (x: number, y: number, target: Target | null) => void;
}

function LimitValue(props: {
  valueMB: number;
  source: "automatic" | "role" | "manual";
  label: string;
  disabled: boolean;
  expanded: boolean;
  onOpen: (x: number, y: number) => void;
}): ReactElement {
  const sourceText = props.source === "manual" ? t.manual : props.source === "role" ? t.fromRole : t.automatic;
  return h(
    "button",
    {
      type: "button",
      className: `mss-limit-value-btn${props.disabled ? " mss-disabled" : ""}`,
      "aria-label": `${props.label}: ${sourceText} ${props.valueMB} MB`,
      "aria-haspopup": "dialog",
      "aria-expanded": props.expanded,
      "aria-disabled": props.disabled || undefined,
      onClick: (event: { currentTarget: { getBoundingClientRect: () => { right: number; bottom: number } } }) => {
        if (props.disabled) return;
        const rect = event.currentTarget.getBoundingClientRect();
        props.onOpen(rect.right - MENU_WIDTH, rect.bottom + 4);
      },
    },
    h("span", { className: "mss-limit-source" }, sourceText),
    h("span", { className: "mss-num mss-strong" }, `${props.valueMB} MB`),
    h(Icon, { name: "chevron-right" }),
  );
}

function KebabButton(props: {
  label: string;
  expanded: boolean;
  onOpen: (x: number, y: number) => void;
}): ReactElement {
  return h(
    "button",
    {
      type: "button",
      className: "mss-menu-btn",
      "aria-label": props.label,
      "aria-haspopup": "menu",
      "aria-expanded": props.expanded,
      onClick: (event: { currentTarget: { getBoundingClientRect: () => { right: number; bottom: number } } }) => {
        const rect = event.currentTarget.getBoundingClientRect();
        props.onOpen(rect.right - MENU_WIDTH, rect.bottom + 4);
      },
    },
    h(Icon, { name: "kebab-horizontal" }),
  );
}

function RoleRow(props: RoleRowProps): ReactElement {
  const total = props.processes.reduce((sum, p) => sum + residentMB(props.status, p), 0);
  const state = roleState(props.processes, props.status.config.enabled, shouldCap(props.status));
  const tags = [...new Set(props.processes.map((p) => p.subLabel).filter(Boolean))] as string[];
  const shown = [...new Set(props.processes.map((p) => p.limitMB ?? p.tagManualCapMB ?? p.roleManualCapMB))];
  const anyManual = props.processes.some((p) => (p.tagManualCapMB ?? p.roleManualCapMB) !== null);
  const limitText =
    shown.length === 1 && shown[0] === null
      ? "—"
      : `${anyManual ? t.manual : t.automatic} · ${shown.map((v) => (v === null ? "—" : v)).join(" / ")} MB`;
  return h(
    "div",
    { className: "mss-role" },
    h(
      "button",
      {
        type: "button",
        id: `mss-role-${props.role}`,
        className: "mss-role-row",
        "aria-label": `${props.role} · ${formatMB(total)} MB · ${limitText}`,
        onClick: props.onToggle,
        onContextMenu: (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
          event.preventDefault();
          props.onMenu(event.clientX, event.clientY, null);
        },
      },
      h(
        "span",
        { className: "mss-role-name" },
        h("span", { className: "mss-role-dot", "aria-hidden": "true", style: { background: ROLE_COLORS[props.role] } }),
        h("span", null, props.role),
        tags.map((tag) => h("span", { className: "mss-subtag", key: tag }, tag)),
      ),
      h("span", { className: "mss-num mss-strong mss-role-resident" }, `${formatMB(total)} MB`),
      h("span", { className: "mss-num mss-role-limit-text" },
        state.tone === "on" ? limitText : `${state.text} · ${limitText}`),
      h("span", { className: "mss-chevron", "aria-hidden": "true" }, h(Icon, { name: "chevron-right" })),
    ),
  );
}

function RoleDetail(props: RoleRowProps & {
  onBack: () => void;
  onLimitMenu: (x: number, y: number, target: Target, tag?: string) => void;
}): ReactElement {
  const first = props.processes[0];
  if (!first) return h(Fragment, null);
  const total = props.processes.reduce((sum, p) => sum + residentMB(props.status, p), 0);
  const state = roleState(props.processes, props.status.config.enabled, shouldCap(props.status));
  const controlsDisabled = !props.editable || props.busy;
  const openMenu = (target: Target | null) =>
    (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
      event.preventDefault();
      props.onMenu(event.clientX, event.clientY, target);
    };
  const limitButton = (target: Target, tag?: string): ReactElement => {
    const { pinned, inherited } = limitScope(target, tag);
    return h(LimitValue, {
      valueMB: pinned ?? inherited,
      source: pinned !== null ? "manual" : tag && target.roleManualCapMB !== null ? "role" : "automatic",
      label: tag ? fmt(t.tagLimit, { role: props.role, tag }) : fmt(t.manualLimit, { role: props.role }),
      disabled: controlsDisabled,
      expanded: props.openLimit === scopeKey(props.role, tag),
      onOpen: (x: number, y: number) => props.onLimitMenu(x, y, target, tag),
    });
  };
  return h(
    "section",
    { className: "mss-detail", "aria-labelledby": "mss-detail-title" },
    h(
      "nav",
      { className: "mss-breadcrumb", "aria-label": t.rolesTitle },
      h(
        "button",
        { type: "button", id: "mss-detail-back", className: "mss-back-btn", onClick: props.onBack },
        h(Icon, { name: "arrow-left" }),
        t.backToRoles,
      ),
    ),
    h(
      "div",
      { className: "mss-detail-head" },
      h(
        "h2",
        { id: "mss-detail-title", className: "mss-detail-title" },
        h("span", { className: "mss-role-dot", "aria-hidden": "true", style: { background: ROLE_COLORS[props.role] } }),
        props.role,
      ),
      h("span", { className: "mss-detail-total mss-num" },
        `${formatMB(total)} MB${state.tone === "on" ? "" : ` · ${state.text}`}`),
      h(KebabButton, {
        label: `${t.processActions} · ${props.role}`,
        expanded: props.menuOpen && props.menuPid === null,
        onOpen: (x: number, y: number) => props.onMenu(x, y, null),
      }),
    ),
    h(
      Fragment,
      null,
      h(
        "div",
        { className: "mss-detail-row mss-detail-scope", onContextMenu: openMenu(null) },
        h("span", { className: "mss-detail-name" }, t.allRoleProcesses),
        h("span", null),
        h("span", { className: "mss-process-limit" }, limitButton(first)),
        h("span", null),
      ),
      props.processes.map((process) => {
        const mb = residentMB(props.status, process);
        return h(
          "div",
          { className: "mss-detail-row", key: `${process.pid}:${process.creation}`, onContextMenu: openMenu(process) },
          h(
            "span",
            { className: "mss-process-pid" },
            process.subLabel
              ? h("span", { className: "mss-subtag mss-subtag-strong" }, process.subLabel)
              : h("span", null, process.role),
            props.debug && process.cpuPercent !== null
              ? h("span", { className: "mss-muted mss-num" },
                  `${t.cpu} ${process.cpuPercent.toLocaleString(locale, { maximumFractionDigits: 1 })}%`)
              : null,
            !process.capped && shouldCap(props.status) ? h("span", { className: "mss-state mss-state-warn" }, t.notApplied) : null,
          ),
          h("span", { className: "mss-num mss-role-resident" }, `${formatMB(mb)} MB`),
          process.subLabel
            ? h("span", { className: "mss-process-limit" }, limitButton(process, process.subLabel))
            : h("span", { className: "mss-num mss-role-limit-text" },
                `${process.limitMB ?? process.tagManualCapMB ?? process.roleManualCapMB ?? process.defaultCapMB} MB`),
          h(KebabButton, {
            label: `${t.processActions} · ${props.role}${process.subLabel ? ` ${process.subLabel}` : ""}`,
            expanded: props.menuOpen && props.menuPid === process.pid,
            onOpen: (x: number, y: number) => props.onMenu(x, y, process),
          }),
        );
      }),
    ),
  );
}

function Settings(props: {
  config: Config;
  saving: boolean;
  disabled: boolean;
  onTrigger: (key: TriggerKey, value: boolean) => void;
  onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) => void;
}): ReactElement {
  const labels: Record<TriggerKey, string> = {
    optimizeWhenBackground: t.whenBackground,
    optimizeWhenMinimized: t.whenMinimized,
    optimizeWhenHidden: t.whenHidden,
  };
  const triggers = TRIGGER_KEYS.map((key) => ({ key, label: labels[key] }));
  const active = triggers.filter((x) => props.config[x.key]).length;
  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-settings-title" },
    h(
      "div",
      { className: "mss-section-head" },
      h("h2", { id: "mss-settings-title", className: "mss-sr-only" }, t.settingsTitle),
      h(
        "span",
        { className: "mss-muted", role: "status" },
        props.saving ? t.saving : "",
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
              className: `mss-chip${on ? " mss-chip-on" : ""}${props.disabled ? " mss-disabled" : ""}`,
              role: "checkbox",
              "aria-checked": on,
              "aria-disabled": locked || undefined,
              onClick: () => {
                if (!locked) props.onTrigger(trigger.key, !on);
              },
            },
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
  onCopy: (text: string, msg?: string) => void;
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
  const num1 = (value: number | null, suffix = ""): string =>
    value === null
      ? "—"
      : `${value.toLocaleString(locale, { maximumFractionDigits: 1 })}${suffix}`;
  const [tableRef, tableOverflow] = useOverflow([shown.length, filter]);
  const columns: [string, boolean, (target: Target) => string][] = [
    [t.roleColumn, false, (x) => `${x.role}${x.subLabel ? ` ${x.subLabel}` : ""}`],
    ["PID", true, (x) => String(x.pid)],
    [t.memoryColumn, true, (x) => `${formatMB(residentMB(status, x))} MB`],
    [t.limitColumn, true, (x) => (x.capped && x.limitMB !== null ? `${x.limitMB} MB` : "—")],
    [t.cpu, true, (x) => num1(x.cpuPercent, "%")],
    [t.faultsPerSec, true, (x) => num1(x.pageFaultsPerSec)],
  ];

  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-debug-title" },
    h(
      "div",
      { className: "mss-section-head" },
      h(
        "div",
        null,
        h("h2", { id: "mss-debug-title", className: "mss-setting-label" }, t.debugMode),
      ),
      h(Switch, {
        label: t.debugMode,
        checked: props.debug,
        onChange: props.onDebug,
      }),
    ),
    props.debug
      ? h(
          Fragment,
          null,
          h("h3", { className: "mss-h3" }, t.telemetry),
          h(
            "div",
            { className: "mss-fields" },
            field(t.pageFaultRate, num1(telemetry.pageFaultsPerSecond)),
            field(t.restoreDuration, num1(telemetry.lastRestoreDurationMs, " ms")),
            field(t.restored, telemetry.lastRestoreRestored.toLocaleString(locale)),
            field(t.restoreFailures, telemetry.lastRestoreFailures.toLocaleString(locale)),
          ),
          h("h3", { className: "mss-h3" }, t.serverAndWindow),
          h(
            "div",
            { className: "mss-fields" },
            field(t.started, time(status.helper.startedAt)),
            field(t.windowState, windowLabel(status.spotify.windowState)),
            field(t.hiddenFor, `${status.spotify.hiddenSeconds.toLocaleString(locale)} s`),
            field(
              t.clientFocus,
              status.spotify.clientStateAgeSeconds === null
                ? "—"
                : `${status.spotify.clientForeground ? t.on : t.off} · ${status.spotify.clientStateAgeSeconds.toLocaleString(locale)} s`,
            ),
            field(
              t.systemRam,
              `${Math.round(status.memory.systemAvailableMB).toLocaleString(locale)} / ${Math.round(status.memory.systemTotalMB).toLocaleString(locale)} MB`,
            ),
            field(t.pressure, pressure),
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
              { id: "mss-debug-showing", className: "mss-muted mss-num", role: "status" },
              needle ? fmt(t.showing, { shown: shown.length, total: status.memory.targets.length }) : "",
            ),
          ),
          shown.length
            ? h(
                "div",
                {
                  className: "mss-table-wrap",
                  role: "region",
                  "aria-label": t.showProcesses,
                  ref: tableRef,
                  tabIndex: tableOverflow ? 0 : undefined,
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
                      columns.map(([label, num]) =>
                        h("th", { key: label, scope: "col", className: num ? "mss-num" : undefined }, label),
                      ),
                    ),
                  ),
                  h(
                    "tbody",
                    null,
                    shown.map((target) =>
                      h(
                        "tr",
                        { key: `${target.pid}:${target.creation}` },
                        columns.map(([label, num, value]) =>
                          h("td", { key: label, className: num ? "mss-num" : undefined }, value(target)),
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
          h(
            "div",
            { className: "mss-actions" },
            h(CopyDiagnosticButton, { onCopy: () => props.onCopy(redactedDiagnostic(status), t.diagnosticCopied) }),
            h(
              "button",
              {
                type: "button",
                className: "mss-btn",
                onClick: () => props.onCopy(JSON.stringify(status, null, 2)),
              },
              h(Icon, { name: "copy" }),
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
              h(Icon, { name: "copy" }),
              t.copyEvents,
            ),
          ),
        )
      : h(
          "div",
          { className: "mss-actions" },
          h(CopyDiagnosticButton, { onCopy: () => props.onCopy(redactedDiagnostic(status), t.diagnosticCopied) }),
        ),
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
      setTimeout(() => opener?.focus?.(), 0);
    };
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
        fmt(t.lowLimitTitle, { role: props.warning.role }),
      ),
      h(
        "p",
        { id: "mss-warning-body" },
        fmt(t.lowLimitWarning, { capMB: props.warning.capMB, defaultMB: props.warning.defaultMB }),
      ),
      // Announce only the flip to ready, not every countdown second.
      h(
        "span",
        { className: "mss-sr-only", role: "status" },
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
            className: `mss-btn ${ready ? "mss-btn-danger" : "mss-btn-waiting"}`,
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
