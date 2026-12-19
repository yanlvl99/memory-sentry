// Typed UI strings. English is the shape; Portuguese must match it key for key,
// so a missing translation is a compile error instead of a fallback at runtime.

import { ApiError, type EventLevel, type WindowState } from "./contract";

const en = {
  title: "Memory Sentry",
  waiting: "Waiting for server",
  reconnecting: "Reconnecting…",
  unavailable: "Server unavailable",
  contact: "Report a problem",
  issues: "Issues",
  copyDiagnostic: "Copy diagnostics",
  diagnosticCopied: "Diagnostic copied, without access keys, file paths or track names.",
  loading: "Contacting the local server…",
  connectionLost:
    "Connection lost. Values below are the last known state; retrying automatically.",
  incompatibleTitle: "Update Memory Sentry to continue",
  incompatibleBody:
    "The dashboard and the local server are from different versions. Run the latest installer, then reopen Spotify.",
  tokenMissingTitle: "Finish installing Memory Sentry",
  tokenMissingBody:
    "The installer did not finish setting up the dashboard. Run the latest installer again, then reopen Spotify.",
  offlineTitle: "Memory Sentry server is not connected",
  offlineLead:
    "The local Memory Sentry server is not answering, so no limits can be applied right now.",
  offlineStep1: "Install or repair the server with the latest installer from GitHub Releases.",
  offlineStep2:
    "It starts with Windows and runs in the background; if it is not running, run MemorySentry.exe from %LOCALAPPDATA%\Programs\MemorySentryForSpicetify.",
  offlineStep3:
    "If it still fails, open the installation guide or startup.log in the logs folder.",
  retry: "Retry now",
  downloadSetup: "Download installer",
  installGuide: "Installation guide",
  totalResident: "Resident",
  modeLabel: "Memory mode",
  enabled: "Enabled",
  disabled: "Disabled",
  disabledNote:
    "Memory Sentry is off; limits are released and none will be applied.",
  disabledRestoringOne:
    "Memory Sentry is off and still releasing the limit on 1 process; no new limits will be applied.",
  disabledRestoring:
    "Memory Sentry is off and still releasing limits on {count} processes; no new limits will be applied.",
  activated: "Memory Sentry activated",
  deactivated: "Memory Sentry deactivated",
  composition: "By process",
  noProcesses:
    "Spotify processes have not appeared yet. Open Spotify and wait a moment.",
  roleColumn: "Role",
  memoryColumn: "Resident",
  limitColumn: "Limit / process",
  rolesTitle: "Roles",
  automatic: "Automatic",
  manual: "Manual",
  manualLimit: "{role} role limit (MB)",
  limitRange: "{min}–{max} MB, whole numbers.",
  limitApplied: "Limit applied.",
  limitSaved: "Limit saved. It applies while Spotify is in the background.",
  limitCleared: "Manual limit removed.",
  fromRole: "From role",
  capped: "Capped",
  notApplied: "Not applied",
  partlyApplied: "Partly applied",
  showProcesses: "Processes",
  copyPid: "Copy PID",
  tagLimit: "{role} {tag} limit (MB)",
  trimThis: "Free memory in this process",
  trimAllRole: "Free memory in all {role} processes",
  trimDone: "Memory freed; no limit was applied.",
  processActions: "Process actions",
  backToRoles: "Roles",
  allRoleProcesses: "All processes",
  customLimit: "Custom limit",
  applyLimit: "Apply",
  limitFor: "Limit · {scope}",
  settingsTitle: "Background",
  saving: "Saving…",
  saveFailed: "Could not save.",
  optimizeWhen: "Optimize when",
  optimizeWhenDesc: "One always stays on.",
  whenBackground: "Out of focus",
  whenMinimized: "Minimized",
  whenHidden: "System tray",
  delay: "Delay",
  delayDesc: "Time in background before limits apply.",
  refresh: "Refresh",
  refreshDesc: "How often memory use is checked.",
  second: "{value} second",
  seconds: "{value} seconds",
  refreshValue: "{value} ms",
  lowLimitTitle: "Low limit warning · {role}",
  lowLimitWarning:
    "The {capMB} MB limit is below the usual automatic limit for this role ({defaultMB} MB) and may cause slowdowns or failures.",
  lowLimitWait: "You can proceed in {countdown}.",
  lowLimitReady: "You can apply the limit now.",
  ackLowLimit: "I understand; do not show this warning again.",
  waitBeforeApply: "Wait {seconds}s…",
  confirmLowLimit: "Apply lower limit",
  cancel: "Cancel",
  safetySummary: "Limits and risks",
  intro:
    "Limits apply only in the background states you selected. Bringing Spotify to the front, or turning Memory Sentry off, releases them.",
  safety:
    "Very low limits can make Spotify slow or unstable. They limit resident memory, not committed memory, so resident use may not drop right away. On slower PCs, Spotify may briefly show a black window when it comes back.",
  debugMode: "Debug mode",
  on: "On",
  off: "Off",
  telemetry: "Measurements",
  serverAndWindow: "Server and window",
  pageFaultRate: "Page faults per second",
  restoreDuration: "Limit restoration duration",
  restored: "Processes restored",
  restoreFailures: "Restore failures",
  started: "Started",
  windowState: "Window state",
  hiddenFor: "Hidden for",
  clientFocus: "Spotify focus signal",
  systemRam: "System RAM (free / total)",
  pressure: "Memory pressure",
  pressureScarce: "Scarce",
  pressureNormal: "Normal",
  pressurePlentiful: "Plentiful",
  filterPlaceholder: "Filter by PID or role…",
  showing: "Showing {shown} of {total}",
  noMatch: "No process matches the filter.",
  faultsPerSec: "Faults/s",
  cpu: "CPU",
  activity: "Recent activity",
  noEvents: "No activity recorded yet.",
  copyStatus: "Copy status JSON",
  copyEvents: "Copy activity log",
  navOverview: "Overview",
  navSettings: "Settings",
  navDiagnostics: "Diagnostics",
  github: "Repository",
  updateAvailable: "Update",
  updateTitle: "Version {version} is available",
  updateBody: "Download the installer, run it, then reopen Spotify.",
  updateNotes: "What changed",
  downloadUpdate: "Download installer ({arch})",
  viewRelease: "View release",
  updateLater: "Later",
  checkUpdates: "Check now",
  checkingUpdates: "Checking…",
  upToDate: "Version {version} is the latest.",
  updateCheckFailed: "Could not check for updates. Check your connection.",
  currentVersion: "Installed version",
  latestVersion: "Latest version",
  updates: "Updates",
  copied: "Copied.",
  copyFailed: "Could not copy; clipboard access was blocked.",
  opensNewTab: "opens in a new tab",
  updateAutoCheck: "Automatic check",
  updateAutoCheckDesc: "When this page opens; nothing downloads by itself.",
  levelInfo: "Info",
  levelWarn: "Warning",
  levelError: "Error",
  errorBadRequest: "The server rejected that value. Check it and try again.",
  errorRestoreIncomplete: "Some limits could not be released yet; the server keeps retrying.",
  errorUnavailable: "The server is unavailable right now. Try again soon.",
  serverError: "The local server returned an error.",
  statusError:
    "Could not connect to the local server. Check startup.log in %LOCALAPPDATA%\MemorySentryForSpicetify\logs.",
} as const;

export type Strings = { [K in keyof typeof en]: string };

const pt: Strings = {
  title: "Memory Sentry",
  waiting: "Aguardando servidor",
  reconnecting: "Reconectando…",
  unavailable: "Servidor indisponível",
  contact: "Relatar um problema",
  issues: "Issues",
  copyDiagnostic: "Copiar diagnóstico",
  diagnosticCopied: "Diagnóstico copiado, sem chaves de acesso, caminhos nem faixas.",
  loading: "Contatando o servidor local…",
  connectionLost:
    "Conexão perdida. Os valores abaixo são o último estado conhecido; tentando reconectar.",
  incompatibleTitle: "Atualize o Memory Sentry para continuar",
  incompatibleBody:
    "O painel e o servidor local são de versões diferentes. Execute o instalador mais recente e reabra o Spotify.",
  tokenMissingTitle: "Termine de instalar o Memory Sentry",
  tokenMissingBody:
    "O instalador não terminou de configurar o painel. Execute o instalador mais recente de novo e reabra o Spotify.",
  offlineTitle: "O servidor do Memory Sentry não está conectado",
  offlineLead:
    "O servidor local do Memory Sentry não está respondendo, então nenhum limite pode ser aplicado agora.",
  offlineStep1: "Instale ou repare o servidor com o instalador mais recente em GitHub Releases.",
  offlineStep2:
    "Ele inicia com o Windows e roda em segundo plano; se não estiver rodando, execute o MemorySentry.exe em %LOCALAPPDATA%\Programs\MemorySentryForSpicetify.",
  offlineStep3:
    "Se ainda falhar, abra o guia de instalação ou o startup.log na pasta de logs.",
  retry: "Tentar novamente",
  downloadSetup: "Baixar instalador",
  installGuide: "Guia de instalação",
  totalResident: "Residente",
  modeLabel: "Modo de memória",
  enabled: "Ativado",
  disabled: "Desativado",
  disabledNote:
    "O Memory Sentry está desativado; os limites foram liberados e nenhum será aplicado.",
  disabledRestoringOne:
    "O Memory Sentry está desativado e ainda liberando o limite de 1 processo; nenhum novo limite será aplicado.",
  disabledRestoring:
    "O Memory Sentry está desativado e ainda liberando limites de {count} processos; nenhum novo limite será aplicado.",
  activated: "Memory Sentry ativado",
  deactivated: "Memory Sentry desativado",
  composition: "Por processo",
  noProcesses:
    "Os processos do Spotify ainda não apareceram. Abra o Spotify e aguarde um instante.",
  roleColumn: "Papel",
  memoryColumn: "Residente",
  limitColumn: "Limite / processo",
  rolesTitle: "Papéis",
  automatic: "Automático",
  manual: "Manual",
  manualLimit: "Limite do papel {role} (MB)",
  limitRange: "{min}–{max} MB, números inteiros.",
  limitApplied: "Limite aplicado.",
  limitSaved: "Limite salvo. Ele vale enquanto o Spotify estiver em segundo plano.",
  limitCleared: "Limite manual removido.",
  fromRole: "Do papel",
  capped: "Limitado",
  notApplied: "Não aplicado",
  partlyApplied: "Parcial",
  showProcesses: "Processos",
  copyPid: "Copiar PID",
  tagLimit: "Limite de {role} {tag} (MB)",
  trimThis: "Liberar memória deste processo",
  trimAllRole: "Liberar memória de todos · {role}",
  trimDone: "Memória liberada; nenhum limite foi aplicado.",
  processActions: "Ações do processo",
  backToRoles: "Papéis",
  allRoleProcesses: "Todos os processos",
  customLimit: "Limite personalizado",
  applyLimit: "Aplicar",
  limitFor: "Limite · {scope}",
  settingsTitle: "Segundo plano",
  saving: "Salvando…",
  saveFailed: "Não foi possível salvar.",
  optimizeWhen: "Otimizar quando",
  optimizeWhenDesc: "Um sempre fica ligado.",
  whenBackground: "Fora de foco",
  whenMinimized: "Minimizado",
  whenHidden: "Bandeja",
  delay: "Atraso",
  delayDesc: "Tempo em segundo plano antes dos limites.",
  refresh: "Atualização",
  refreshDesc: "De quanto em quanto tempo o uso de memória é conferido.",
  second: "{value} segundo",
  seconds: "{value} segundos",
  refreshValue: "{value} ms",
  lowLimitTitle: "Aviso de limite baixo · {role}",
  lowLimitWarning:
    "O limite de {capMB} MB é menor que o limite automático usual deste papel ({defaultMB} MB) e pode causar lentidão ou falhas.",
  lowLimitWait: "Você poderá prosseguir em {countdown}.",
  lowLimitReady: "Você já pode aplicar o limite.",
  ackLowLimit: "Entendo; não mostrar mais este aviso.",
  waitBeforeApply: "Aguarde {seconds}s…",
  confirmLowLimit: "Aplicar limite menor",
  cancel: "Cancelar",
  safetySummary: "Limites e riscos",
  intro:
    "Os limites valem só nos estados em segundo plano que você selecionou. Trazer o Spotify para a frente, ou desativar o Memory Sentry, libera todos.",
  safety:
    "Limites muito baixos podem deixar o Spotify lento ou instável. Eles limitam a memória residente, não a commitada, então o uso residente pode não cair na hora. Em PCs mais fracos, o Spotify pode mostrar uma janela preta breve ao voltar.",
  debugMode: "Modo debug",
  on: "Ligado",
  off: "Desligado",
  telemetry: "Medições",
  serverAndWindow: "Servidor e janela",
  pageFaultRate: "Falhas de página por segundo",
  restoreDuration: "Duração da restauração dos limites",
  restored: "Processos restaurados",
  restoreFailures: "Falhas de restauração",
  started: "Iniciado em",
  windowState: "Estado da janela",
  hiddenFor: "Oculto há",
  clientFocus: "Sinal de foco do Spotify",
  systemRam: "RAM do sistema (livre / total)",
  pressure: "Pressão de memória",
  pressureScarce: "Escassa",
  pressureNormal: "Normal",
  pressurePlentiful: "Sobrando",
  filterPlaceholder: "Filtrar por PID ou papel…",
  showing: "Mostrando {shown} de {total}",
  noMatch: "Nenhum processo corresponde ao filtro.",
  faultsPerSec: "Falhas/s",
  cpu: "CPU",
  activity: "Atividade recente",
  noEvents: "Ainda não há atividade registrada.",
  copyStatus: "Copiar status JSON",
  copyEvents: "Copiar registro de atividade",
  navOverview: "Visão geral",
  navSettings: "Configurações",
  navDiagnostics: "Diagnóstico",
  github: "Repositório",
  updateAvailable: "Atualização",
  updateTitle: "Versão {version} disponível",
  updateBody: "Baixe o instalador, execute e reabra o Spotify.",
  updateNotes: "O que mudou",
  downloadUpdate: "Baixar instalador ({arch})",
  viewRelease: "Ver release",
  updateLater: "Depois",
  checkUpdates: "Verificar agora",
  checkingUpdates: "Verificando…",
  upToDate: "A versão {version} é a mais recente.",
  updateCheckFailed: "Não foi possível verificar atualizações. Confira a conexão.",
  currentVersion: "Versão instalada",
  latestVersion: "Última versão",
  updates: "Atualizações",
  copied: "Copiado.",
  copyFailed: "Não foi possível copiar; o acesso à área de transferência foi bloqueado.",
  opensNewTab: "abre em uma nova guia",
  updateAutoCheck: "Verificação automática",
  updateAutoCheckDesc: "Ao abrir esta página; nada baixa sozinho.",
  levelInfo: "Info",
  levelWarn: "Aviso",
  levelError: "Erro",
  errorBadRequest: "O servidor rejeitou esse valor. Confira e tente de novo.",
  errorRestoreIncomplete: "Alguns limites ainda não puderam ser liberados; o servidor continua tentando.",
  errorUnavailable: "O servidor está indisponível agora. Tente de novo em instantes.",
  serverError: "O servidor local retornou um erro.",
  statusError:
    "Não foi possível conectar ao servidor local. Consulte startup.log em %LOCALAPPDATA%\MemorySentryForSpicetify\logs.",
};

export const locale =
  typeof navigator !== "undefined" && /^pt(?:-|$)/i.test(navigator.language || "")
    ? "pt-BR"
    : "en-US";
export const t: Strings = locale === "pt-BR" ? pt : en;

export function fmt(template: string, vars: Record<string, string | number>): string {
  let out = template;
  for (const [name, value] of Object.entries(vars)) out = out.replaceAll(`{${name}}`, String(value));
  return out;
}

export function windowLabel(state: WindowState): string {
  const labels: Record<WindowState, string> =
    locale === "pt-BR"
      ? {
          foreground: "Spotify em primeiro plano",
          "background-visible": "Spotify visível em segundo plano",
          minimized: "Spotify minimizado",
          hidden: "Janela do Spotify oculta",
          "not-running": "Spotify não está aberto",
          "window-not-found": "Spotify detectado; janela não localizada",
          "not-detected": "Aguardando detecção",
        }
      : {
          foreground: "Spotify in foreground",
          "background-visible": "Spotify visible in background",
          minimized: "Spotify minimized",
          hidden: "Spotify window hidden",
          "not-running": "Spotify is not running",
          "window-not-found": "Spotify found; window not located",
          "not-detected": "Waiting for detection",
        };
  return labels[state];
}

export function levelLabel(level: EventLevel): string {
  return level === "error" ? t.levelError : level === "warn" ? t.levelWarn : t.levelInfo;
}

/** Localized message for a typed API failure; never the raw server string. */
export function errorText(err: unknown): string {
  if (err instanceof ApiError) {
    if (err.kind === "network") return t.errorUnavailable;
    if (err.code === "bad_request" || err.code === "unknown_action") return t.errorBadRequest;
    if (err.code === "restore_incomplete") return t.errorRestoreIncomplete;
    if (err.code === "state_unavailable") return t.errorUnavailable;
  }
  return t.serverError;
}

/** Rewrite the message shapes the server emits in English. */
export function localizeEvent(message: string): string {
  if (locale !== "pt-BR") return message;
  return message
    .replace(/^Settings updated: enabled=(\w+), hiddenDelaySeconds=([\d.]+), optimizeWhen\(bg\/min\/hidden\)=(\w+)\/(\w+)\/(\w+)$/,
      "Configurações atualizadas: ativado=$1, atraso=$2s, otimizar (fora de foco/minimizado/bandeja)=$3/$4/$5")
    .replace(/^Memory Sentry ([\w.-]+) started\..*$/, "Memory Sentry $1 iniciado.")
    .replace(/^(Startup|Shutdown) recovery: (\d+) restored\/gone, (\d+) pending\.$/,
      "Recuperação: $2 restaurados/encerrados, $3 pendentes.")
    .replace(/^Applied (\w+) limit to PID (\d+) at (\d+) MB(.*)\.$/, "Limite de $1 aplicado ao PID $2 em $3 MB$4.")
    .replace(/^Released working-set cap for PID (\d+) \((.*)\)\.$/, "Teto liberado do PID $1 ($2).")
    .replace(/^Removed recovery for exited PID (\d+) \((.*)\)\.$/, "Recuperação removida do PID encerrado $1 ($2).")
    .replace(/^PID (\d+) was reused;.*\((.*)\)\.$/, "PID $1 reutilizado; novo processo não tocado ($2).")
    .replace(/^Memory Sentry is disabled; retrying restoration of (\d+).*$/, "Desativado; tentando restaurar $1 limite(s) restante(s).")
    .replace(/^Spotify window state: ([a-z-]+) \((.*)\)$/, "Estado da janela: $1 ($2)")
    .replace(/^Process discovery failed: /, Não foi possível encontrar os processos do Spotify: ")
    .replace(/^Could not persist recovery data: /, "Não foi possível persistir a recuperação: ")
    .replace(/; recovery was preserved\.$/, "; recuperação preservada.")
    .replace(/^Limits applied to (\d+) processes$/, "Limites aplicados a $1 processos");
}
