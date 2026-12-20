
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
  releaseProcess,
  releaseType,
} from "./api";
import { ApiError, limitScope, scopeKey, type Config, type Role, type Status, type Target } from "./contract";
import { errorText, fmt, levelLabel, locale, localizeEvent, t, windowLabel } from "./i18n";
import { Fragment, h, notify, useEffect, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from "./react";
import { decodeUpdateCache, fetchLatestUpdate, updateKey, type UpdateInfo } from "./update";
import { issueUrl, versionsText } from "./versions";

type Connection = "loading" | "online" | "lost" | "missing" | "incompatible";
type Screen = "overview" | "settings" | "details" | "update";
type TriggerKey = "optimizeWhenBackground" | "optimizeWhenMinimized" | "optimizeWhenHidden";
const TRIGGER_LABELS: Record<TriggerKey, string> = {
  optimizeWhenBackground: t.whenBackground,
  optimizeWhenMinimized: t.whenMinimized,
  optimizeWhenHidden: t.whenHidden,
};
const TRIGGER_KEYS = Object.keys(TRIGGER_LABELS) as TriggerKey[];

// Bar segments and role dots share these colours; key order is display order.
const ROLE_COLORS: Record<Role, string> = {
  Main: "#1ed760",
  Audio: "#159a8c",
  Renderer: "#4a7fc9",
  GPU: "#8b6fc7",
  Utility: "#c79a4b",
  Helper: "#c65d6e",
  Crashpad: "#8a8f98",
};
const ROLE_ORDER = Object.keys(ROLE_COLORS) as Role[];

function formatMB(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "—";
  return value.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
}
function num1(value: number | null, suffix = ""): string {
  return value === null
    ? "—"
    : `${value.toLocaleString(locale, { maximumFractionDigits: 1 })}${suffix}`;
}
function formatInt(value: number): string {
  return value.toLocaleString(locale);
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
function configuredLimit(target: Target): number {
  return target.limitMB ?? target.tagManualCapMB ?? target.roleManualCapMB ?? target.defaultCapMB;
}
function scopeTargets(targets: Target[], role: Role, tag?: string): Target[] {
  return targets.filter((x) => x.role === role && (!tag || x.subLabel === tag));
}
function targetName(role: Role, subLabel: string | null): string {
  return subLabel ? `${role} ${subLabel}` : role;
}
function sumMB(status: Status, targets: Target[]): number {
  return targets.reduce((sum, target) => sum + residentMB(status, target), 0);
}
function anchorBelow(el: { getBoundingClientRect: () => { right: number; bottom: number; top: number } }): MenuAnchor {
  const rect = el.getBoundingClientRect();
  return { x: rect.right, y: rect.bottom + 4, top: rect.top, rightAlign: true };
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
    props.children ?? props.label,
  );
}

function linkButton(
  href: string,
  label: string,
  primary = false,
  ...children: ReactNode[]
): ReactElement {
  return h(
    ExtLink,
    { className: primary ? "mss-btn mss-btn-primary" : "mss-btn", href, label },
    ...children,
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

type MenuAnchor = { x: number; y: number; top?: number; rightAlign?: boolean };
function MenuShell(props: {
  className: string;
  role: string;
  label: string;
  anchor: MenuAnchor;
  onClose: () => void;
  children?: ReactNode;
}): ReactElement {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ x: props.anchor.x, y: props.anchor.y });
  useLayoutEffect(() => {
    const fit = (): void => {
      const el = ref.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const page = el.closest(".mss-page")?.getBoundingClientRect();
      const left = Math.max(8, (page?.left ?? 0) + 8);
      const right = Math.min(innerWidth - 8, (page?.right ?? innerWidth) - 8);
      const bottom = innerHeight - 8;
      let x = props.anchor.rightAlign ? props.anchor.x - rect.width : props.anchor.x;
      if (x + rect.width > right) x = props.anchor.x - rect.width;
      x = Math.max(left, Math.min(x, right - rect.width));
      let y = props.anchor.y;
      if (y + rect.height > bottom) y = (props.anchor.top ?? props.anchor.y) - 4 - rect.height;
      y = Math.max(8, Math.min(y, bottom - rect.height));
      const dx = x - rect.left;
      const dy = y - rect.top;
      if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) setPos((p) => ({ x: p.x + dx, y: p.y + dy }));
    };
    fit();
  });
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
        tabIndex: -1,
        "aria-label": props.label,
        ref: (node: HTMLDivElement | null) => { ref.current = node; },
        style: { left: `${pos.x}px`, top: `${pos.y}px` },
        onClick: (event: { stopPropagation: () => void }) => event.stopPropagation(),
      },
      props.children,
    ),
  );
}
// Fixed like the menus, so it measures itself and corrects the same host
// offset MenuShell does; x/y are the desired viewport position.
function Tooltip(props: { x: number; y: number; below: boolean; children?: ReactNode }): ReactElement {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ x: props.x, y: props.y });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const wantTop = props.below ? props.y : props.y - rect.height;
    const y = Math.max(8, Math.min(wantTop, innerHeight - 8 - rect.height));
    const dx = props.x - rect.left;
    const dy = y - rect.top;
    if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) setPos((p) => ({ x: p.x + dx, y: p.y + dy }));
  });
  return h(
    "div",
    {
      className: "mss-tooltip",
      id: "mss-tooltip",
      role: "tooltip",
      ref: (node: HTMLDivElement | null) => { ref.current = node; },
      style: {
        left: `${pos.x}px`,
        top: `${pos.y}px`,
        transform: props.below ? "none" : "translateY(-100%)",
      },
    },
    props.children,
  );
}
// Moves focus by delta, wrapping; with none focused, delta 1 lands on the
// first match and delta -1 on the last.
function cycleFocus(selector: string, delta: number): void {
  const items = [...document.querySelectorAll<HTMLElement>(selector)];
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next = at < 0 ? (delta > 0 ? 0 : items.length - 1) : (at + delta + items.length) % items.length;
  items[next]?.focus();
}
function focusSoon(id: string): void {
  setTimeout(() => document.getElementById(id)?.focus(), 0);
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
    return localStorage.getItem(key) ?? "";
  } catch {
    return "";
  }
}
function store(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
  }
}

// Redacted: no token, paths, PIDs or track names.
function redactedDetails(status: Status | null): string {
  if (!status) return JSON.stringify({ app: "Memory Sentry", connected: false }, null, 2);
  return JSON.stringify(
    {
      app: "Memory Sentry",
      versions: versionsText(status.helper.version, status.helper.windowsVersion, status.spotify.version, status.helper.commit, status.helper.architecture),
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
      measurements: status.measurements,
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
  // One in-flight flag: saving a config and running an action exclude
  // each other and disable the same controls; activity names the work.
  const [busy, setBusy] = useState(false);
  const [activity, setActivity] = useState("");
  // sticky: a save/action error banner, which no toast may erase.
  const [message, setMessage] = useState<{ text: string; error: boolean; sticky?: boolean } | null>(null);
  const [manualInputs, setManualInputs] = useState<Record<string, string>>({});
  const [manualInvalid, setManualInvalid] = useState<Record<string, boolean>>({});
  const setInput = (key: string, value: string): void =>
    setManualInputs((prev) => ({ ...prev, [key]: value }));
  const setInvalid = (key: string, value: boolean): void =>
    setManualInvalid((prev) => ({ ...prev, [key]: value }));
  const [expandedRole, setExpandedRole] = useState<Role | null>(null);
  const [hover, setHover] = useState<{ pid: number; creation: string; el: HTMLElement } | null>(null);
  const suppressHover = useRef(false);
  const [warning, setWarning] = useState<Warning | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [screen, setScreen] = useState<Screen>("overview");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [dismissedUpdate, setDismissedUpdate] = useState(() => stored("mss.dismissedUpdate"));
  const [autoUpdateCheck, setAutoUpdateCheck] = useState(() => stored("mss.updateCheck") !== "0");
  const [debug, setDebug] = useState<boolean>(() => stored("mss.debugMode") === "1");
  const everConnected = useRef(false);
  const wasLost = useRef(false);
  const origins = useRef(new Map<string, string>());
  const [menu, setMenu] = useState<{ anchor: MenuAnchor; target: Target | null; role: Role } | null>(null);
  const [limitMenu, setLimitMenu] = useState<{ anchor: MenuAnchor; role: Role; tag?: string | undefined; pid: number; creation: string; custom: boolean } | null>(null);
  const menuTrigger = useRef<Element | null>(null);
  const closeMenu = (): void => {
    setMenu(null);
    setLimitMenu(null);
    (menuTrigger.current as HTMLElement | null)?.focus?.();
  };
  useEffect(() => {
    if (!menu) return;
    const items = ".mss-menu-item:not([aria-disabled=\"true\"])";
    if (!document.querySelector(items))
      document.querySelector<HTMLElement>(".mss-menu")?.focus();
    else cycleFocus(items, 1);
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") { event.preventDefault(); closeMenu(); }
      // Tab closes and keeps its default move from the refocused trigger.
      else if (event.key === "Tab") closeMenu();
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        cycleFocus(items, event.key === "ArrowDown" ? 1 : -1);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [menu !== null]);
  useEffect(() => {
    if (!limitMenu) return;
    if (!limitMenu.custom) cycleFocus(".mss-menu-choice", 1);
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") closeMenu();
      if (["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft"].includes(event.key)) {
        if (document.activeElement?.classList.contains("mss-menu-choice")) {
          event.preventDefault();
          cycleFocus(".mss-menu-choice", event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : -1);
        }
      }
      // Tab closes and keeps its default move from the refocused trigger.
      else if (event.key === "Tab") closeMenu();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [limitMenu !== null, limitMenu?.custom]);
  useEffect(() => {
    const targets = status?.memory.targets;
    if (!targets) return;
    const gone = (opened: { pid: number; creation: string }): boolean =>
      !targets.some((x) => x.pid === opened.pid && x.creation === opened.creation);
    // The role menu (no target) closes when the role's last process exits.
    if ((menu && (menu.target
          ? gone(menu.target)
          : !targets.some((x) => x.role === menu.role))) ||
        (limitMenu && gone(limitMenu))) {
      setMenu(null);
      setLimitMenu(null);
      (document.getElementById("mss-detail-back") ??
        document.getElementById(`mss-tab-${screen}`))?.focus();
    }
  }, [status]);
  useEffect(() => {
    if (!menu && !limitMenu && !hover) return;
    const openedAt = Date.now();
    const close = (event?: Event): void => {
      // Ignore the scroll that focusing the trigger/menu itself caused.
      if (Date.now() - openedAt < 100) return;
      if (event?.target instanceof Element && event.target.closest(".mss-menu")) return;
      setMenu(null); setLimitMenu(null); setHover(null);
      if (menu || limitMenu)
        (menuTrigger.current as HTMLElement | null)?.focus?.({ preventScroll: true });
    };
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") setHover(null);
    };
    addEventListener("resize", close);
    document.addEventListener("scroll", close, true);
    document.addEventListener("keydown", onKey);
    return () => {
      removeEventListener("resize", close);
      document.removeEventListener("scroll", close, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [menu, limitMenu, hover]);
  const lastSignature = useRef("");
  useEffect(() => {
    if (expandedRole) document.getElementById("mss-detail-back")?.focus();
  }, [expandedRole]);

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
        if (wasLost.current) announce(t.reconnected);
        wasLost.current = false;
        everConnected.current = true;
        failures = 0;
        setConnection("online");
        setErrorDetail("");
      } catch (err) {
        if (!alive) return;
        failures += 1;
        setErrorDetail(err instanceof Error ? err.message : String(err));
        if (err instanceof ApiError && err.kind === "incompatible") setConnection("incompatible");
        else if (everConnected.current) { if (failures >= 2) wasLost.current = true; setConnection("lost"); }
        else setConnection("missing");
      }
    }
    async function tick(): Promise<void> {
      if (inFlight) return;
      inFlight = true;
      if (timer) clearTimeout(timer);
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
      if (timer) clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [reloadNonce, config?.refreshIntervalMs]);

  useEffect(() => {
    function reportWindowState(): void {
      void sendWindowState(document.hasFocus(), document.visibilityState !== "hidden").catch(
        () => undefined,
      );
    }
    reportWindowState();
    addEventListener("focus", reportWindowState);
    addEventListener("blur", reportWindowState);
    document.addEventListener("visibilitychange", reportWindowState);
    return () => {
      removeEventListener("focus", reportWindowState);
      removeEventListener("blur", reportWindowState);
      document.removeEventListener("visibilitychange", reportWindowState);
    };
  }, []);

  function announce(text: string, error = false): void {
    // No toast, success or error, erases a save/action error banner;
    // it stays until the next save/action attempt.
    const shown = notify(text, error);
    setMessage((prev) => (prev?.sticky ? prev : shown ? null : { text, error }));
  }

  async function copyWithFeedback(text: string, success = t.copied): Promise<void> {
    const ok = await copyText(text);
    announce(ok ? success : t.copyFailed, !ok);
  }

  function cachedUpdate(installed: string, architecture: string, commit: string) {
    try {
      return decodeUpdateCache(JSON.parse(stored("mss.updateCache")), installed, architecture, Date.now(), commit);
    } catch {
      return null;
    }
  }

  async function checkUpdate(manual: boolean): Promise<void> {
    if (!status || checkingUpdate) return;
    if (!manual && !autoUpdateCheck) return;
    const installed = status.helper.version;
    const commit = status.helper.commit;
    const cached = cachedUpdate(installed, status.helper.architecture, commit);
    if (!manual && cached?.fresh) {
      setUpdate(cached.update);
      return;
    }
    setCheckingUpdate(true);
    try {
      const found = await fetchLatestUpdate(installed, status.helper.architecture, commit);
      setUpdate(found);
      store("mss.updateCache", JSON.stringify({ at: Date.now(), installed, commit, update: found }));
      if (manual) announce(found ? `${t.updateTitle}: v${found.version}.` : fmt(t.upToDate, { version: installed }));
    } catch {
      if (cached) setUpdate(cached.update);
      if (manual) announce(t.updateCheckFailed, true);
    } finally {
      setCheckingUpdate(false);
    }
  }

  const installedVersion = status?.helper.version;
  const installedCommit = status?.helper.commit;
  useEffect(() => {
    if (installedVersion) void checkUpdate(false);
  }, [installedVersion, installedCommit, autoUpdateCheck]);

  async function persist(next: Config, label = t.saving): Promise<boolean> {
    if (!status || busy) return false;
    const previous = status.config;
    setBusy(true);
    setActivity(label);
    setMessage(null);
    const setConfig = (config: Config): void =>
      setStatus((current) => (current ? { ...current, config } : current));
    setConfig(next);
    try {
      const saved = await saveConfig(next);
      setConfig(saved);
      if (label === t.saving) {
        setActivity(t.saved);
        setTimeout(() => setActivity((current) => current === t.saved ? "" : current), 1200);
      }
      return true;
    } catch (err) {
      setConfig(previous);
      setMessage({ text: `${t.saveFailed} ${errorText(err)}`, error: true, sticky: true });
      return false;
    } finally {
      setBusy(false);
      setActivity((current) => current === t.saved ? current : "");
    }
  }

  async function setMode(enabled: boolean): Promise<void> {
    if (!config || busy || connection !== "online" || config.enabled === enabled) return;
    setWarning(null);
    // Deactivation is not announced: the Disabled pill and the switch
    // already show it.
    if ((await persist({ ...config, enabled }, enabled ? t.activating : t.deactivating)) && enabled)
      announce(t.activated);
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
    label = t.saving,
  ): Promise<void> {
    if (busy) return;
    setBusy(true);
    setActivity(label);
    setMessage(null);
    try {
      const updated = await action();
      lastSignature.current = JSON.stringify(updated);
      setStatus(updated);
      announce(done(updated));
    } catch (err) {
      setMessage({ text: errorText(err), error: true, sticky: true });
    } finally {
      setBusy(false);
      setActivity("");
    }
  }

  function applyManual(role: Role, capMB: number, tag?: string): Promise<void> {
    const key = scopeKey(role, tag);
    return runAction(
      () => setManualCap(role, capMB, tag),
      (updated) => {
        setInput(key, String(capMB));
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
        setInput(key, "");
        return t.limitCleared;
      },
    );
  }

  function commitManual(scope: Target[], value: string, tag?: string): boolean {
    const first = scope[0]!;
    const role = first.role;
    const key = scopeKey(role, tag);
    const currentCap = tag ? first.tagManualCapMB : first.roleManualCapMB;
    if (!config || busy || connection !== "online" || !config.enabled) return false;
    const origin = origins.current.get(key) ?? (currentCap === null ? "" : String(currentCap));
    origins.current.delete(key);
    if (!value.trim()) {
      setInput(key, origin);
      setInvalid(key, false);
      return false;
    }
    const capMB = Number(value);
    if (!Number.isInteger(capMB) || capMB < config.policy.minMB || capMB > config.policy.maxMB) {
      setInvalid(key, true);
      return false;
    }
    setInvalid(key, false);
    if (capMB === currentCap) return true;
    // The warning compares against the scope's highest automatic floor,
    // so it does not depend on which process opened the menu.
    const defaultMB = Math.max(...scope.map((x) => x.defaultCapMB));
    if (capMB < defaultMB && stored("mss.skipLowLimit") !== "1") {
      setWarning({ role, tag, capMB, defaultMB, previousValue: origin, readyAt: performance.now() + 5000 });
      return true;
    }
    void applyManual(role, capMB, tag);
    return true;
  }

  const copyDetails = (): void => void copyWithFeedback(redactedDetails(status), t.detailsCopied);
  const copyVersions = (): void => {
    if (status) void copyWithFeedback(versionsText(status.helper.version, status.helper.windowsVersion, status.spotify.version, status.helper.commit, status.helper.architecture), t.versionsCopied);
  };
  const reportIssue = (): void => {
    if (!status) return;
    const versions = versionsText(status.helper.version, status.helper.windowsVersion, status.spotify.version, status.helper.commit, status.helper.architecture);
    const url = issueUrl(versions, redactedDetails(status));
    if (url) window.open(url, "_blank", "noopener");
    else {
      void copyWithFeedback(`${versions}\n\n${redactedDetails(status)}`, t.detailsCopied);
      window.open(`${ISSUES_URL}/new?template=plugin-bug.yml`, "_blank", "noopener");
    }
  };
  const visibleUpdate = update && dismissedUpdate !== updateKey(update) ? update : null;
  const effectiveScreen: Screen = screen === "update" && !update ? "overview" : screen;
  const header = h(Header, {
    connection,
    activity,
    enabled: status?.config.enabled,
    onEnable: () => {
      void setMode(true);
      // The pill unmounts once enabled; land focus on the mode switch, or
      // back on the current tab on screens without one.
      if (document.getElementById("mss-seg-enabled")) focusSoon("mss-seg-enabled");
      else focusSoon(`mss-tab-${effectiveScreen}`);
    },
    screen: effectiveScreen,
    updateAvailable: visibleUpdate !== null || effectiveScreen === "update",
    onScreen: setScreen,
  });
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
    h("main", { className: "mss-page" }, header,
      message ? banner(message.text, message.error ? "error" : "") : null, panel(content));

  if (connection === "incompatible" && !status) {
    return shell(
      h(NoticePanel, { title: t.incompatibleTitle, body: t.incompatibleBody, detail: errorDetail, onCopy: copyDetails }),
    );
  }
  if (connection === "missing") {
    return shell(
      h(OfflinePanel, {
        onCopy: copyDetails,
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
  const totalMB = sumMB(status, targets);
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
    debug,
    onToggle: () => setExpandedRole(entry.role),
    onMenu: (anchor: MenuAnchor, target: Target | null) => {
      menuTrigger.current = document.activeElement;
      setMenu({ anchor, target, role: entry.role });
    },
  });

  return h(
    "main",
    { className: "mss-page" },
    header,
    status.lastError ? banner(localizeEvent(status.lastError), "error") : null,
    message ? banner(message.text, message.error ? "error" : "") : null,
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
              store("mss.dismissedUpdate", updateKey(update));
              setDismissedUpdate(updateKey(update));
              setScreen("overview");
              focusSoon("mss-tab-overview");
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
            focusSoon(`mss-role-${detailEntry.role}`);
          },
          onLimitMenu: (anchor: MenuAnchor, target: Target, tag?: string) => {
            menuTrigger.current = document.activeElement;
            const { pinned, inherited } = limitScope(
              scopeTargets(targets, detailEntry.role, tag), tag);
            const key = scopeKey(detailEntry.role, tag);
            origins.current.delete(key);
            setInput(key, String(pinned ?? Math.max(...inherited)));
            setInvalid(key, false);
            setLimitMenu({
              anchor,
              role: detailEntry.role,
              tag,
              pid: target.pid,
              creation: target.creation,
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
      modeSwitch(config.enabled, busy || connection !== "online",
        (enabled: boolean) => void setMode(enabled)),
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
              .map((target, index) => {
                const mb = residentMB(status, target);
                const pct = Math.round((mb / totalMB) * 100);
                const show = (event: { currentTarget: HTMLElement }): void => {
                  if (suppressHover.current) { suppressHover.current = false; return; }
                  setHover({ pid: target.pid, creation: target.creation, el: event.currentTarget });
                };
                const hide = (): void => setHover(null);
                const open = (el: HTMLElement, anchor: MenuAnchor, byMouse = false): void => {
                  hide();
                  suppressHover.current = byMouse;
                  menuTrigger.current = el;
                  setMenu({ anchor, target, role: target.role });
                };
                return h("button", {
                  key: `${target.pid}:${target.creation}`,
                  className: "mss-seg",
                  style: {
                    width: `${Math.max(1.5, (mb / totalMB) * 100)}%`,
                    background: ROLE_COLORS[target.role],
                  },
                  tabIndex: index === 0 ? 0 : -1,
                  "aria-label": `${targetName(target.role, target.subLabel)} · ${formatMB(mb)} MB · ${pct}%`,
                  "aria-describedby": hover?.pid === target.pid && hover.creation === target.creation ? "mss-tooltip" : undefined,
                  onMouseEnter: show, onFocus: show, onMouseLeave: hide, onBlur: hide,
                  onClick: () => { hide(); setExpandedRole(target.role); },
                  onContextMenu: (event: { preventDefault: () => void; clientX: number; clientY: number; currentTarget: HTMLElement }) => {
                    event.preventDefault();
                    open(event.currentTarget, { x: event.clientX, y: event.clientY }, true);
                  },
                  onKeyDown: (event: { key: string; shiftKey: boolean; preventDefault: () => void; currentTarget: HTMLElement }) => {
                    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
                      event.preventDefault();
                      open(event.currentTarget, anchorBelow(event.currentTarget));
                    } else if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
                      event.preventDefault();
                      cycleFocus(".mss-seg", event.key === "ArrowRight" ? 1 : -1);
                    } else if (event.key === "Home" || event.key === "End") {
                      event.preventDefault();
                      const segs = document.querySelectorAll<HTMLElement>(".mss-seg");
                      segs[event.key === "Home" ? 0 : segs.length - 1]?.focus();
                    }
                  },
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
          { className: "mss-roles", "aria-labelledby": "mss-types-title" },
          h(
            "div",
            { className: "mss-roles-head" },
            h("h2", { id: "mss-types-title", className: "mss-h2" }, t.typesTitle),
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
          )
      : null,
    effectiveScreen === "settings"
      ? panel(
    h(Settings, {
      config,
      disabled: busy || connection !== "online" || !config.enabled,
      onTrigger: setTrigger,
      onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) =>
        void persist({ ...config, [key]: value }),
    }),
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
      onCheck: () => void checkUpdate(true),
      onOpenUpdate: () => { setScreen("update"); focusSoon("mss-tab-update"); },
      onCopy: copyDetails,
      onCopyVersions: copyVersions,
      onReport: reportIssue,
      autoCheck: autoUpdateCheck,
      onAutoCheck: (next: boolean) => {
        setAutoUpdateCheck(next);
        store("mss.updateCheck", next ? "1" : "0");
      },
    }),
          )
      : null,
    effectiveScreen === "details"
      ? panel(
          h(Details, { status, debug, onDebug: (next: boolean) => { setDebug(next); store("mss.debugMode", next ? "1" : "0"); }, onCopy: (text: string, msg?: string) => void copyWithFeedback(text, msg) }),
        )
      : null,
    hover && hover.el.isConnected
      ? (() => {
          const target = targets.find((x) => x.pid === hover.pid && x.creation === hover.creation);
          if (!target) return null;
          const mb = residentMB(status, target);
          const limit = configuredLimit(target);
          const manual = target.tagManualCapMB ?? target.roleManualCapMB;
          const state = !config.enabled ? t.disabled : target.capped ? t.capped : shouldCap(status) ? t.notApplied : manual !== null ? t.manual : t.automatic;
          const r = hover.el.getBoundingClientRect();
          const page = hover.el.closest(".mss-page")?.getBoundingClientRect();
          const below = r.top < 130;
          const x = Math.max((page?.left ?? 0) + 8, Math.min(r.left + r.width / 2 - 132, (page?.right ?? innerWidth) - 272));
          return h(Tooltip, { x, y: below ? r.bottom + 8 : r.top - 8, below },
            h("div", { className: "mss-tooltip-title" }, targetName(target.role, target.subLabel)),
            [[t.memoryColumn, `${formatMB(mb)} MB · ${Math.round((mb / totalMB) * 100)}%`],
             [t.cpu, num1(target.cpuPercent, "%")],
             [t.limit, `${limit} MB · ${state}`]].map(([label, value]) =>
              h("div", { className: "mss-tooltip-row", key: label }, h("span", null, label), h("span", { className: "mss-num" }, value))),
          );
        })()
      : null,
    limitMenu
      ? (() => {
          const target = targets.find((x) => x.pid === limitMenu.pid && x.creation === limitMenu.creation && x.role === limitMenu.role);
          if (!target) return null;
          const tag = limitMenu.tag;
          const key = scopeKey(limitMenu.role, tag);
          const scopeList = scopeTargets(targets, limitMenu.role, tag);
          const { pinned, inherited } = limitScope(scopeList, tag);
          const inheritedLabel = tag && target.roleManualCapMB !== null ? t.fromType : t.automatic;
          const scope = tag ?? t.allRoleProcesses;
          const invalid = manualInvalid[key] ?? false;
          const value = manualInputs[key] ?? String(pinned ?? Math.max(...inherited));
          const choice = (checked: boolean, label: string, onClick: () => void, extra?: ReactElement): ReactElement =>
            h(
              "button",
              {
                className: "mss-menu-item mss-menu-choice",
                role: "radio", "aria-checked": checked,
                tabIndex: checked ? 0 : -1,
                onClick,
              },
              h("span", { className: "mss-menu-check" }, checked ? icon("check") : null),
              h("span", null, label),
              extra ?? null,
            );
          const apply = (): void => {
            if (!value.trim()) {
              setInvalid(key, true);
              return;
            }
            if (commitManual(scopeList, value, tag)) closeMenu();
          };
          return h(
            MenuShell,
            {
              className: "mss-menu mss-limit-menu",
              role: "dialog",
              label: fmt(t.limitFor, { scope }),
              anchor: limitMenu.anchor,
              onClose: closeMenu,
            },
              h("div", { className: "mss-menu-head" }, fmt(t.limitFor, { scope })),
              h("div", { role: "radiogroup" },
                choice(pinned === null && !limitMenu.custom, inheritedLabel, () => {
                  if (pinned !== null) void clearManual(limitMenu.role, tag);
                  closeMenu();
                }, h("span", { className: "mss-num mss-muted" }, `${inherited.join(" / ")} MB`)),
                choice(pinned !== null || limitMenu.custom, t.customLimit,
                  () => setLimitMenu({ ...limitMenu, custom: true })),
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
                          setInput(key, event.target.value);
                          setInvalid(key, false);
                        },
                        onKeyDown: (event: { key: string; preventDefault: () => void }) => {
                          if (event.key === "Enter") { event.preventDefault(); apply(); }
                        },
                      }),
                      h("span", { className: "mss-muted" }, "MB"),
                    ),
                    h(
                      "button",
                      { className: "mss-btn mss-btn-primary mss-btn-small", onClick: apply },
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
      ? (() => {
          const opened = menu.target;
          const found = opened
            ? targets.find((x) => x.pid === opened.pid && x.creation === opened.creation)
            : undefined;
          const rows = opened ? (found ? [found] : []) : targets.filter((x) => x.role === menu.role);
          const cpu = rows.length && rows.every((x) => x.cpuPercent !== null)
            ? num1(rows.reduce((sum, x) => sum + (x.cpuPercent ?? 0), 0), "%")
            : "—";
          const usage = rows.length ? `${formatMB(sumMB(status, rows))} MB · ${t.cpu} ${cpu}` : "—";
          const head = targetName(menu.role, opened?.subLabel ?? null);
          return h(
            MenuShell,
            {
              className: "mss-menu",
              role: "menu",
              label: `${head} · ${usage}`,
              anchor: menu.anchor,
              onClose: closeMenu,
            },
            h("div", { className: "mss-menu-head" },
              h("div", null, head),
              h("div", { className: "mss-menu-usage mss-num" }, usage)),
            ...(opened
              ? [[t.releaseThis, () => releaseProcess(opened.pid, opened.creation)] as const]
              : []
            ).concat([[fmt(t.releaseAllType, { type: menu.role }), () => releaseType(menu.role)] as const])
              .map(([label, action]) =>
                h("button", { key: label, role: "menuitem", tabIndex: -1,
                  className: `mss-menu-item${editable ? "" : " mss-disabled"}`,
                  "aria-disabled": !editable || undefined,
                  onClick: () => { if (!editable) return; void runAction(action, () => t.releaseDone, t.releasing); closeMenu(); } }, label)),
            menu.target
              ? h("button", { role: "menuitem", tabIndex: -1, className: "mss-menu-item mss-num",
                  onClick: () => { void copyWithFeedback(String(menu.target!.pid)); closeMenu(); } }, `${t.copyPid} ${menu.target.pid}`)
              : null,
          );
        })()
      : null,
    warning
      ? h(WarningDialog, {
          warning,
          onCancel: () => {
            setInput(scopeKey(warning.role, warning.tag), warning.previousValue);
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
function icon(name: IconName, size = 16): ReactElement {
  return h(
    "svg",
    {
      className: "mss-icon",
      width: size,
      height: size,
      viewBox: name === "github" ? "0 0 24 24" : "0 0 16 16",
      fill: "currentColor",
      "aria-hidden": "true",
      focusable: "false",
    },
    ICON_PATHS[name].map((d) => h("path", { key: d, d })),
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

// Enabled/disabled radiogroup; the white thumb slides in CSS (style.css).
function modeSwitch(enabled: boolean, disabled: boolean, onChange: (enabled: boolean) => void): ReactElement {
  const options = [
    { value: true, label: t.enabled },
    { value: false, label: t.disabled },
  ];
  const move = (from: number, delta: number): void => {
    if (disabled) return;
    const next = options[(from + delta + options.length) % options.length];
    if (!next) return;
    onChange(next.value);
    focusSoon(`mss-seg-${next.value ? "enabled" : "disabled"}`);
  };
  return h(
    "div",
    {
      className: "mss-mode",
      role: "radiogroup",
      "aria-label": t.modeLabel,
      "aria-disabled": disabled || undefined,
    },
    options.map((option, index) =>
      h(
        "button",
        {
          key: option.label,
          role: "radio",
          "aria-checked": enabled === option.value,
          "aria-disabled": disabled || undefined,
          tabIndex: enabled === option.value ? 0 : -1,
          id: `mss-seg-${option.value ? "enabled" : "disabled"}`,
          className: `mss-seg-btn${enabled === option.value ? " mss-on" : ""}${disabled ? " mss-disabled" : ""}`,
          onClick: () => {
            if (!disabled) onChange(option.value);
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
  { screen: "details", label: t.navDetails },
];

function Header(props: {
  connection: Connection;
  activity?: string;
  enabled?: boolean | undefined;
  onEnable: () => void;
  screen: Screen;
  updateAvailable: boolean;
  onScreen: (screen: Screen) => void;
}): ReactElement {
  const label = props.activity && props.connection === "online"
    ? props.activity
    : props.connection === "online" && props.enabled === false
    ? t.disabled
    : { online: "", lost: t.reconnecting, loading: t.waiting, missing: t.unavailable, incompatible: t.unavailable }[props.connection];
  const tone = props.activity === t.saved && props.connection === "online" ? "saved" : props.activity && props.connection === "online" ? "busy" : label === t.disabled ? "disabled" : props.connection === "lost" || props.connection === "loading" ? "warn" : "error";
  return h(
    "header",
    { className: "mss-header" },
    h(
      "nav",
      {
        className: "mss-nav",
        role: "tablist",
        "aria-label": t.title,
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
          focusSoon(`mss-tab-${item.screen}`);
        };
        return items.map((item, index) =>
          h(
            "button",
            {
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
              tone === "disabled" ? "button" : "span",
              {
                className: `mss-status mss-status-${tone}`,
                role: tone === "disabled" ? undefined : "status",
                title: tone === "disabled" ? t.enableAction : undefined,
                "aria-label": tone === "disabled" ? `${t.disabled}. ${t.enableAction}` : undefined,
                onClick: tone === "disabled" ? props.onEnable : undefined,
              },
              tone === "busy"
                ? h("span", { className: "mss-spinner mss-spinner-small", "aria-hidden": "true" })
                : h("span", { className: "mss-dot", "aria-hidden": "true" }),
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
          icon("github", 20),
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
  const published = new Date(update.publishedAt).toLocaleDateString(locale);
  const [notesRef, notesOverflow] = useOverflow([update.notes.length]);
  const downloadLabel =
    update.architecture === "unknown"
      ? t.downloadSetup
      : fmt(t.downloadUpdate, { arch: update.architecture });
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
          `v${props.current} → v${update.version} · ${published}`,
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
      linkButton(update.downloadUrl, downloadLabel, true, icon("download"), downloadLabel),
      linkButton(update.url, t.viewRelease, false, icon("link-external"), t.viewRelease),
      h("button", { className: "mss-link-btn", onClick: props.onLater }, t.updateLater),
    ),
  );
}

function About(props: {
  version: string;
  update: UpdateInfo | null;
  checking: boolean;
  autoCheck: boolean;
  onAutoCheck: (next: boolean) => void;
  onCheck: () => void;
  onOpenUpdate: () => void;
  onCopy: () => void;
  onCopyVersions: () => void;
  onReport: () => void;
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
        h(
          "button",
          {
            className: `mss-link-btn${props.update ? " mss-num" : props.checking ? " mss-disabled" : ""}`,
            "aria-disabled": (!props.update && props.checking) || undefined,
            onClick: () => {
              if (props.update) props.onOpenUpdate();
              else if (!props.checking) props.onCheck();
            },
          },
          props.update ? t.viewUpdate : props.checking ? t.checkingUpdates : t.checkUpdates,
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
          icon("link-external"),
          REPO_URL.replace("https://github.com/", ""),
        ),
      ),
      row(
        t.contact,
        h(
          "span",
          { className: "mss-sup" },
          copyDetailsButton(props.onCopy),
          copyButton(t.copyVersions, props.onCopyVersions),
          copyButton(t.reportIssue, props.onReport, "link-external"),
        ),
      ),
    ),
  );
}

function copyButton(label: string, onCopy: () => void, iconName: IconName = "copy"): ReactElement {
  return h("button", { className: "mss-btn", onClick: onCopy }, icon(iconName), label);
}
function copyDetailsButton(onCopy: () => void): ReactElement {
  return copyButton(t.copyDetails, onCopy);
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
      linkButton(RELEASES_URL, t.downloadSetup, true),
      linkButton(ISSUES_URL, t.contact),
      props.onCopy ? copyDetailsButton(props.onCopy) : null,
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
        { className: "mss-btn mss-btn-primary", onClick: props.onRetry },
        t.retry,
      ),
      linkButton(RELEASES_URL, t.downloadSetup),
      linkButton(INSTALL_GUIDE_URL, t.installGuide),
      copyDetailsButton(props.onCopy),
    ),
  );
}

interface RoleRowProps {
  status: Status;
  role: Role;
  processes: Target[];
  editable: boolean;
  debug: boolean;
  menuPid: number | null;
  menuOpen: boolean;
  openLimit: string | null;
  onToggle: () => void;
  onMenu: (anchor: MenuAnchor, target: Target | null) => void;
}

function kebab(label: string, expanded: boolean, onOpen: (anchor: MenuAnchor) => void): ReactElement {
  return h(
    "button",
    {
      className: "mss-menu-btn",
      "aria-label": label,
      "aria-haspopup": "menu",
      "aria-expanded": expanded,
      onClick: (event: { currentTarget: HTMLElement }) => onOpen(anchorBelow(event.currentTarget)),
    },
    icon("kebab-horizontal"),
  );
}

function RoleRow(props: RoleRowProps): ReactElement {
  const total = sumMB(props.status, props.processes);
  const state = roleState(props.processes, props.status.config.enabled, shouldCap(props.status));
  const tags = [...new Set(props.processes.map((p) => p.subLabel).filter(Boolean))] as string[];
  const shown = [...new Set(props.processes.map(configuredLimit))];
  const anyManual = props.processes.some((p) => (p.tagManualCapMB ?? p.roleManualCapMB) !== null);
  const limitText = `${anyManual ? t.manual : t.automatic} · ${shown.join(" / ")} MB`;
  return h(
    "div",
    { className: "mss-role" },
    h(
      "button",
      {
        id: `mss-role-${props.role}`,
        className: "mss-role-row",
        "aria-label": `${props.role} · ${formatMB(total)} MB · ${limitText}`,
        onClick: props.onToggle,
        onContextMenu: (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
          event.preventDefault();
          props.onMenu({ x: event.clientX, y: event.clientY }, null);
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
        state.tone === "warn" ? `${state.text} · ${limitText}` : limitText),
      h("span", { className: "mss-chevron", "aria-hidden": "true" }, icon("chevron-right")),
    ),
  );
}

function RoleDetail(props: RoleRowProps & {
  onBack: () => void;
  onLimitMenu: (anchor: MenuAnchor, target: Target, tag?: string) => void;
}): ReactElement {
  const first = props.processes[0];
  if (!first) return h(Fragment, null);
  const total = sumMB(props.status, props.processes);
  const state = roleState(props.processes, props.status.config.enabled, shouldCap(props.status));
  const controlsDisabled = !props.editable;
  const openMenu = (target: Target | null) =>
    (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
      event.preventDefault();
      props.onMenu({ x: event.clientX, y: event.clientY }, target);
    };
  const limitButton = (target: Target, tag?: string): ReactElement => {
    const { pinned, inherited } = limitScope(scopeTargets(props.processes, props.role, tag), tag);
    const valueMB = pinned !== null ? String(pinned) : inherited.join(" / ");
    const sourceText = pinned !== null ? t.manual : tag && target.roleManualCapMB !== null ? t.fromType : t.automatic;
    const label = tag ? fmt(t.tagLimit, { type: props.role, tag }) : fmt(t.manualLimit, { type: props.role });
    return h(
      "button",
      {
        className: `mss-limit-value-btn${controlsDisabled ? " mss-disabled" : ""}`,
        "aria-label": `${label}: ${sourceText} ${valueMB} MB`,
        "aria-haspopup": "dialog",
        "aria-expanded": props.openLimit === scopeKey(props.role, tag),
        "aria-disabled": controlsDisabled || undefined,
        onClick: (event: { currentTarget: HTMLElement }) => {
          if (!controlsDisabled) props.onLimitMenu(anchorBelow(event.currentTarget), target, tag);
        },
      },
      h("span", { className: "mss-limit-source" }, sourceText),
      h("span", { className: "mss-num mss-strong" }, `${valueMB} MB`),
      icon("chevron-right"),
    );
  };
  return h(
    "section",
    { className: "mss-detail", "aria-labelledby": "mss-detail-title" },
    h(
      "nav",
      { className: "mss-breadcrumb", "aria-label": t.typesTitle },
      h(
        "button",
        { id: "mss-detail-back", className: "mss-back-btn", onClick: props.onBack },
        icon("arrow-left"),
        t.backToTypes,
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
      kebab(`${t.processActions} · ${props.role}`, props.menuOpen && props.menuPid === null,
        (anchor: MenuAnchor) => props.onMenu(anchor, null)),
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
                  `${t.cpu} ${num1(process.cpuPercent, "%")}`)
              : null,
            !process.capped && shouldCap(props.status) ? h("span", { className: "mss-state mss-state-warn" }, t.notApplied) : null,
          ),
          h("span", { className: "mss-num mss-role-resident" }, `${formatMB(mb)} MB`),
          process.subLabel
            ? h("span", { className: "mss-process-limit" }, limitButton(process, process.subLabel))
            : h("span", { className: "mss-num mss-role-limit-text" },
                `${configuredLimit(process)} MB`),
          kebab(`${t.processActions} · ${targetName(props.role, process.subLabel)}`,
            props.menuOpen && props.menuPid === process.pid,
            (anchor: MenuAnchor) => props.onMenu(anchor, process)),
        );
      }),
    ),
  );
}

function Settings(props: {
  config: Config;
  disabled: boolean;
  onTrigger: (key: TriggerKey, value: boolean) => void;
  onField: (key: "hiddenDelaySeconds" | "refreshIntervalMs", value: number) => void;
}): ReactElement {
  const active = TRIGGER_KEYS.filter((key) => props.config[key]).length;
  return h(
    "section",
    { className: "mss-section", "aria-labelledby": "mss-settings-title" },
    h(
      "div",
      { className: "mss-section-head" },
      h("h2", { id: "mss-settings-title", className: "mss-sr-only" }, t.settingsTitle),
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
        TRIGGER_KEYS.map((key) => {
          const on = props.config[key];
          const locked = props.disabled || (on && active <= 1);
          return h(
            "button",
            {
              key,
              className: `mss-chip${on ? " mss-chip-on" : ""}${props.disabled ? " mss-disabled" : ""}`,
              role: "checkbox",
              "aria-checked": on,
              "aria-disabled": locked || undefined,
              onClick: () => {
                if (!locked) props.onTrigger(key, !on);
              },
            },
            TRIGGER_LABELS[key],
          );
        }),
      ),
    ),
    h(
      SettingRow,
      { id: "delay", label: t.delay, description: t.delayDesc },
      h(Slider, {
        label: t.delay,
        id: "delay",
        // Server clamps: 0.5-60 s and 250-10000 ms (Runtime.rs).
        min: 0.5,
        max: 60,
        step: 0.5,
        value: props.config.hiddenDelaySeconds,
        disabled: props.disabled,
        format: (value: number) => fmt(value === 1 ? t.second : t.seconds, { value: formatInt(value) }),
        onChange: (value: number) => props.onField("hiddenDelaySeconds", value),
      }),
    ),
    h(
      SettingRow,
      { id: "refresh", label: t.refresh, description: t.refreshDesc },
      h(Slider, {
        label: t.refresh,
        id: "refresh",
        min: 250,
        max: 10000,
        step: 50,
        value: props.config.refreshIntervalMs,
        disabled: props.disabled,
        format: (value: number) => fmt(t.refreshValue, { value: formatInt(value) }),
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
  id: string;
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
  const end = (value: number): ReactElement =>
    h("span", { className: "mss-slider-end mss-num", "aria-hidden": "true" }, props.format(value));
  return h(
    "div",
    { className: "mss-slider" },
    end(props.min),
    h("input", {
      className: `mss-range${props.disabled ? " mss-disabled" : ""}`,
      type: "range",
      min: props.min,
      max: props.max,
      step: props.step,
      value: draft,
      "aria-disabled": props.disabled || undefined,
      "aria-label": props.label,
      "aria-describedby": `mss-setting-${props.id}-desc`,
      "aria-valuetext": props.format(draft),
      onChange: (event: { target: { value: string } }) => {
        if (!props.disabled) setDraft(Number(event.target.value));
      },
      onPointerUp: commit,
      onKeyUp: commit,
      onBlur: commit,
    }),
    end(props.max),
    h("span", { className: "mss-slider-value mss-num" }, props.format(draft)),
  );
}

function Details(props: {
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
  const measurements = status.measurements;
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
  const [tableRef, tableOverflow] = useOverflow([shown.length, filter]);
  // First column is the name; the rest are numeric.
  const columns: [string, (target: Target) => string][] = [
    [t.typeColumn, (x) => targetName(x.role, x.subLabel)],
    ["PID", (x) => String(x.pid)],
    [t.memoryColumn, (x) => `${formatMB(residentMB(status, x))} MB`],
    [t.limitColumn, (x) => `${configuredLimit(x)} MB`],
    [t.cpu, (x) => num1(x.cpuPercent, "%")],
    [t.faultsPerSec, (x) => num1(x.pageFaultsPerSec)],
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
          h("h3", { className: "mss-h3" }, t.measurements),
          h(
            "div",
            { className: "mss-fields" },
            field(t.pageFaultRate, num1(measurements.pageFaultsPerSecond)),
            field(t.restoreDuration, num1(measurements.lastRestoreDurationMs, " ms")),
            field(t.restored, formatInt(measurements.lastRestoreRestored)),
            field(t.restoreFailures, formatInt(measurements.lastRestoreFailures)),
          ),
          h("h3", { className: "mss-h3" }, t.serverAndWindow),
          h(
            "div",
            { className: "mss-fields" },
            field(t.started, time(status.helper.startedAt)),
            field(t.windowState, windowLabel(status.spotify.windowState)),
            field(t.hiddenFor, `${formatInt(status.spotify.hiddenSeconds)} s`),
            field(
              t.clientFocus,
              status.spotify.clientStateAgeSeconds === null
                ? "—"
                : `${status.spotify.clientForeground ? t.on : t.off} · ${formatInt(status.spotify.clientStateAgeSeconds)} s`,
            ),
            field(
              t.systemRam,
              `${formatInt(Math.round(status.memory.systemAvailableMB))} / ${formatInt(Math.round(status.memory.systemTotalMB))} MB`,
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
                      columns.map(([label], index) =>
                        h("th", { key: label, scope: "col", className: index ? "mss-num" : undefined }, label),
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
                        columns.map(([label, value], index) =>
                          h("td", { key: label, className: index ? "mss-num" : undefined }, value(target)),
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
          h("p", { className: "mss-hint" }, t.debugCopyNote),
          h(
            "div",
            { className: "mss-actions" },
            copyDetailsButton(() => props.onCopy(redactedDetails(status), t.detailsCopied)),
            copyButton(t.copyStatus, () => props.onCopy(JSON.stringify(status, null, 2))),
            copyButton(t.copyEvents, () =>
              props.onCopy(
                status.recentEvents.map((e) => `${e.time} [${e.level}] ${e.message}`).join("\n"),
              ),
            ),
          ),
        )
      : h(
          "div",
          { className: "mss-actions" },
          copyDetailsButton(() => props.onCopy(redactedDetails(status), t.detailsCopied)),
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
    const timer = setInterval(update, 250);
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
      clearInterval(timer);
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
        fmt(t.lowLimitTitle, { type: props.warning.role }),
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
          { id: "mss-wcancel", className: "mss-btn", onClick: props.onCancel },
          t.cancel,
        ),
      ),
    ),
  );
}
