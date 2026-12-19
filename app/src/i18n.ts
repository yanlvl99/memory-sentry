// Typed UI strings. English is the shape; Portuguese must match it key for key,
// so a missing translation is a compile error instead of a fallback at runtime.

import { ApiError, type EventLevel, type Role, type WindowState } from "./contract";

const en = {
  title: "Memory Sentry",
  connected: "Server connected",
  waiting: "Waiting for server",
  reconnecting: "Reconnecting…",
  unavailable: "Server unavailable",
  contact: "Report a problem",
  issues: "GitHub issues",
  copyDiagnostic: "Copy diagnostics",
  diagnosticCopied: "Diagnostic copied (no token, paths or track names).",
  loading: "Contacting the local server…",
  connectionLost:
    "Connection lost. Values below are the last known state; retrying automatically.",
  incompatibleTitle: "App and server versions do not match",
  incompatibleBody:
    "This dashboard cannot read the local server. Reinstall the official setup so both sides update together, then reopen this page.",
  tokenMissingTitle: "Memory Sentry was not finished installing",
  tokenMissingBody:
    "The installer did not substitute the access token. Reinstall the official setup, then reopen this page.",
  offlineTitle: "Memory Sentry server is not connected",
  offlineLead:
    "Memory Sentry runs as a small local server that applies Spotify memory limits on Windows; Spicetify cannot do that from inside the app, and the server could not be reached.",
  offlineStep1: "Install or repair the server with the official setup from GitHub Releases.",
  offlineStep2:
    "It starts with Windows and runs in the background; if it is not running, run MemorySentry.exe from %LOCALAPPDATA%\Programs\MemorySentryForSpicetify.",
  offlineStep3:
    "If it still fails, open the installation guide or startup.log in the logs folder.",
  retry: "Retry now",
  downloadSetup: "Download official setup",
  installGuide: "Installation guide",
  totalResident: "Spotify resident",
  processes: "{count} processes",
  withLimit: "{count} with limit",
  modeLabel: "Memory mode",
  enabled: "Enabled",
  disabled: "Disabled",
  disabledNote:
    "Memory Sentry is off; limits are released and none will be applied.",
  disabledRestoring:
    "Memory Sentry is off and still releasing limits on {count} process(es); no new limits will be applied.",
  activated: "Memory Sentry activated",
  deactivated: "Memory Sentry deactivated",
  composition: "By process",
  noProcesses:
    "No eligible processes detected. Open Spotify and wait for discovery; unknown process identities are never guessed.",
  roleColumn: "Role",
  memoryColumn: "Resident",
  stateColumn: "State",
  limitColumn: "Role limit",
  rolesTitle: "Roles",
  rolesHint: "Resident is each role's total. The limit is set per role, not per process group.",
  roleLimit: "{role} limit",
  roleLimitHint: "One limit for the {role} role; each {role} process is capped at it.",
  automatic: "Automatic",
  manual: "Manual",
  manualLimit: "{role} role limit (MB)",
  limitRange: "Enter a whole number from {min} to {max} MB.",
  limitApplied: "Fixed limit applied to this role.",
  limitSaved: "Fixed limit saved; it applies in the next background episode.",
  limitCleared: "Role limit removed; the automatic floor applies.",
  capped: "Capped",
  overLimit: "Over limit",
  notApplied: "Not applied",
  partlyApplied: "Partly applied",
  processCount: "×{count}",
  showProcesses: "Processes",
  copyPid: "Copy PID",
  pidColumn: "PID",
  limitRangeHint: "{min}–{max}",
  settingsTitle: "Background optimization",
  savedAutomatically: "Saved automatically",
  saving: "Saving…",
  saveFailed: "Could not save.",
  optimizeWhen: "Optimize when",
  optimizeWhenDesc: "At least one stays on.",
  whenBackground: "Out of focus",
  whenMinimized: "Minimized",
  whenHidden: "System tray",
  delay: "Delay",
  delayDesc: "Time in background before limits apply.",
  refresh: "Refresh",
  refreshDesc:
    "Page and server sampling rate.",
  second: "{value} second",
  seconds: "{value} seconds",
  refreshValue: "{value} ms",
  lowLimitTitle: "Low limit warning · {role}",
  lowLimitWarning:
    "The {capMB} MB limit is below this role's automatic floor ({defaultMB} MB) and may cause slowdowns or failures.",
  lowLimitWait: "You can proceed in {countdown}.",
  lowLimitReady: "You can apply the limit now.",
  ackLowLimit: "I understand; do not show this warning again.",
  waitBeforeApply: "Wait {seconds}s…",
  confirmLowLimit: "Apply lower limit",
  cancel: "Cancel",
  safetySummary: "Limits and risks",
  intro:
    "Memory Sentry trims Spotify once per background episode, caps each role in every selected window state, and lets you set a fixed limit per role. Disabled turns management off and releases caps to the Windows defaults, as does returning to the foreground.",
  safety:
    "A manual limit is one cap set for a role, applied to each process in that role, and a low one can cause failures. It changes resident working-set memory, not committed memory, and may not lower resident memory immediately. Very low-end PCs may briefly show a black window on restore; input may take a few seconds to respond.",
  debugMode: "Debug mode",
  debugDesc: "Measurements, process table and recent activity.",
  on: "On",
  off: "Off",
  telemetry: "Measurements",
  serverAndWindow: "Server and window",
  pageFaults: "Page faults since last sample",
  pageFaultRate: "Page faults per second",
  restoreDuration: "Limit restoration duration",
  restored: "Processes restored",
  restoreFailures: "Restore failures",
  sampleInterval: "Sample interval",
  manualRange: "Role limit range",
  started: "Started",
  rootPid: "Root PID",
  windowState: "Window state",
  hiddenFor: "Hidden for",
  clientFocus: "Client focus beacon",
  lastRestore: "Last restore",
  systemRam: "System RAM (free / total)",
  pressure: "Memory pressure",
  pressureScarce: "Scarce",
  pressureNormal: "Normal",
  pressurePlentiful: "Plentiful",
  reason: "Reason",
  filterPlaceholder: "Filter by PID or role…",
  showing: "Showing {shown} of {total}",
  noMatch: "No process matches the filter.",
  faultsPerSec: "Faults/s",
  cpu: "CPU",
  activity: "Recent activity",
  noEvents: "No activity recorded yet.",
  copyStatus: "Copy status JSON",
  copyEvents: "Copy activity log",
  debugPrivacy: "Values come from the local server. Only page preferences (debug, dismissed update, warning, update check) are kept in local storage; the update check asks GitHub Releases and can be turned off in Settings > About.",
  lastAction: "Last episode action: {count} action(s) applied.",
  navOverview: "Overview",
  navSettings: "Settings",
  navDiagnostics: "Diagnostics",
  github: "GitHub",
  updateAvailable: "Update available",
  updateTitle: "Memory Sentry {version} is available",
  updateBody: "You have {current}. Download the installer, run it, then reopen Spotify. Settings and limits stay.",
  updateNotes: "What changed",
  downloadUpdate: "Download MSI ({arch})",
  viewRelease: "View release",
  updateLater: "Later",
  checkUpdates: "Check now",
  checkingUpdates: "Checking…",
  upToDate: "Memory Sentry {version} is up to date.",
  updateCheckFailed: "Could not check for updates. Check your connection.",
  currentVersion: "Installed version",
  latestVersion: "Latest version",
  updates: "Updates",
  about: "About",
  copied: "Copied.",
  copyFailed: "Could not copy; clipboard access was blocked.",
  opensNewTab: "opens in a new tab",
  updateAutoCheck: "Check for updates automatically",
  updateAutoCheckDesc: "Asks GitHub Releases when this page opens; nothing downloads automatically.",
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
  connected: "Servidor conectado",
  waiting: "Aguardando servidor",
  reconnecting: "Reconectando…",
  unavailable: "Servidor indisponível",
  contact: "Relatar um problema",
  issues: "Issues no GitHub",
  copyDiagnostic: "Copiar diagnóstico",
  diagnosticCopied: "Diagnóstico copiado (sem token, caminhos nem faixas).",
  loading: "Contatando o servidor local…",
  connectionLost:
    "Conexão perdida. Os valores abaixo são o último estado conhecido; tentando reconectar.",
  incompatibleTitle: "As versões do app e do servidor não combinam",
  incompatibleBody:
    "Este painel não consegue ler o servidor local. Reinstale o instalador oficial para os dois lados atualizarem juntos e reabra esta página.",
  tokenMissingTitle: "A instalação do Memory Sentry não foi concluída",
  tokenMissingBody:
    "O instalador não substituiu o token de acesso. Reinstale o instalador oficial e reabra esta página.",
  offlineTitle: "O servidor do Memory Sentry não está conectado",
  offlineLead:
    "O Memory Sentry roda como um pequeno servidor local que aplica os limites de memória do Spotify no Windows; o Spicetify não consegue fazer isso por dentro do app, e o servidor não pôde ser contatado.",
  offlineStep1: "Instale ou repare o servidor com o instalador oficial em GitHub Releases.",
  offlineStep2:
    "Ele inicia com o Windows e roda em segundo plano; se não estiver rodando, execute o MemorySentry.exe em %LOCALAPPDATA%\Programs\MemorySentryForSpicetify.",
  offlineStep3:
    "Se ainda falhar, abra o guia de instalação ou o startup.log na pasta de logs.",
  retry: "Tentar novamente",
  downloadSetup: "Baixar instalador oficial",
  installGuide: "Guia de instalação",
  totalResident: "Residente do Spotify",
  processes: "{count} processos",
  withLimit: "{count} com limite",
  modeLabel: "Modo de memória",
  enabled: "Ativado",
  disabled: "Desativado",
  disabledNote:
    "O Memory Sentry está desativado; os limites foram liberados e nenhum será aplicado.",
  disabledRestoring:
    "O Memory Sentry está desativado e ainda liberando limites de {count} processo(s); nenhum novo limite será aplicado.",
  activated: "Memory Sentry ativado",
  deactivated: "Memory Sentry desativado",
  composition: "Por processo",
  noProcesses:
    "Nenhum processo elegível detectado. Abra o Spotify e aguarde a descoberta; identidades desconhecidas nunca são adivinhadas.",
  roleColumn: "Papel",
  memoryColumn: "Residente",
  stateColumn: "Estado",
  limitColumn: "Limite do papel",
  rolesTitle: "Papéis",
  rolesHint: "Residente é o total de cada papel. O limite é definido por papel, não por grupo de processos.",
  roleLimit: "Limite de {role}",
  roleLimitHint: "Um limite para o papel {role}; cada processo {role} é limitado a ele.",
  automatic: "Automático",
  manual: "Manual",
  manualLimit: "Limite do papel {role} (MB)",
  limitRange: "Digite um número inteiro de {min} a {max} MB.",
  limitApplied: "Limite fixo aplicado a este papel.",
  limitSaved: "Limite fixo salvo; aplica no próximo episódio em segundo plano.",
  limitCleared: "Limite removido; o piso automático volta a valer.",
  capped: "Limitado",
  overLimit: "Acima do limite",
  notApplied: "Não aplicado",
  partlyApplied: "Parcial",
  processCount: "×{count}",
  showProcesses: "Processos",
  copyPid: "Copiar PID",
  pidColumn: "PID",
  limitRangeHint: "{min}–{max}",
  settingsTitle: "Otimização em segundo plano",
  savedAutomatically: "Salvo automaticamente",
  saving: "Salvando…",
  saveFailed: "Não foi possível salvar.",
  optimizeWhen: "Otimizar quando",
  optimizeWhenDesc: "Ao menos um fica ativo.",
  whenBackground: "Fora de foco",
  whenMinimized: "Minimizado",
  whenHidden: "Bandeja do sistema",
  delay: "Atraso",
  delayDesc: "Tempo em segundo plano antes dos limites.",
  refresh: "Atualização",
  refreshDesc:
    "Taxa de amostragem da página e do servidor.",
  second: "{value} segundo",
  seconds: "{value} segundos",
  refreshValue: "{value} ms",
  lowLimitTitle: "Aviso de limite baixo · {role}",
  lowLimitWarning:
    "O limite de {capMB} MB é menor que o piso automático deste papel ({defaultMB} MB) e pode causar lentidão ou falhas.",
  lowLimitWait: "Você poderá prosseguir em {countdown}.",
  lowLimitReady: "Você já pode aplicar o limite.",
  ackLowLimit: "Entendo; não mostrar mais este aviso.",
  waitBeforeApply: "Aguarde {seconds}s…",
  confirmLowLimit: "Aplicar limite menor",
  cancel: "Cancelar",
  safetySummary: "Limites e riscos",
  intro:
    "O Memory Sentry faz um trim por episódio em segundo plano, limita cada papel em qualquer estado selecionado e permite um limite fixo por papel. Desativado desliga o gerenciamento e libera os tetos aos padrões do Windows, como ao voltar ao primeiro plano.",
  safety:
    "Um limite manual é um teto definido para um papel, aplicado a cada processo desse papel, e um valor baixo pode causar falhas. Ele muda a memória residente de working set, não a commitada, e pode não reduzir a residente de imediato. PCs muito fracos podem mostrar uma janela preta breve ao restaurar; a entrada pode levar alguns segundos.",
  debugMode: "Modo debug",
  debugDesc: "Medições, tabela de processos e atividade recente.",
  on: "Ligado",
  off: "Desligado",
  telemetry: "Medições",
  serverAndWindow: "Servidor e janela",
  pageFaults: "Falhas de página desde a amostra",
  pageFaultRate: "Falhas de página por segundo",
  restoreDuration: "Duração da restauração dos limites",
  restored: "Processos restaurados",
  restoreFailures: "Falhas de restauração",
  sampleInterval: "Intervalo de amostragem",
  manualRange: "Faixa do limite por papel",
  started: "Iniciado em",
  rootPid: "PID raiz",
  windowState: "Estado da janela",
  hiddenFor: "Oculto há",
  clientFocus: "Beacon de foco do cliente",
  lastRestore: "Última restauração",
  systemRam: "RAM do sistema (livre / total)",
  pressure: "Pressão de memória",
  pressureScarce: "Escassa",
  pressureNormal: "Normal",
  pressurePlentiful: "Sobrando",
  reason: "Motivo",
  filterPlaceholder: "Filtrar por PID ou papel…",
  showing: "Mostrando {shown} de {total}",
  noMatch: "Nenhum processo corresponde ao filtro.",
  faultsPerSec: "Falhas/s",
  cpu: "CPU",
  activity: "Atividade recente",
  noEvents: "Ainda não há atividade registrada.",
  copyStatus: "Copiar status JSON",
  copyEvents: "Copiar registro de atividade",
  debugPrivacy: "Os valores vêm do servidor local. Só preferências da página (debug, atualização dispensada, aviso, verificação) ficam no armazenamento local; a verificação consulta o GitHub Releases e pode ser desligada em Configurações > Sobre.",
  lastAction: "Última ação de episódio: {count} ação(ões) aplicada(s).",
  navOverview: "Visão geral",
  navSettings: "Configurações",
  navDiagnostics: "Diagnóstico",
  github: "GitHub",
  updateAvailable: "Atualização disponível",
  updateTitle: "Memory Sentry {version} disponível",
  updateBody: "Você está na {current}. Baixe o instalador, execute e reabra o Spotify. Configurações e limites ficam.",
  updateNotes: "O que mudou",
  downloadUpdate: "Baixar MSI ({arch})",
  viewRelease: "Ver release",
  updateLater: "Depois",
  checkUpdates: "Verificar agora",
  checkingUpdates: "Verificando…",
  upToDate: "Memory Sentry {version} está atualizado.",
  updateCheckFailed: "Não foi possível verificar atualizações. Confira a conexão.",
  currentVersion: "Versão instalada",
  latestVersion: "Última versão",
  updates: "Atualizações",
  about: "Sobre",
  copied: "Copiado.",
  copyFailed: "Não foi possível copiar; o acesso à área de transferência foi bloqueado.",
  opensNewTab: "abre em uma nova guia",
  updateAutoCheck: "Verificar atualizações automaticamente",
  updateAutoCheckDesc: "Consulta o GitHub Releases ao abrir esta página; nada baixa automaticamente.",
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

export function roleLabel(role: Role): string {
  if (locale !== "pt-BR") return role;
  const labels: Record<Role, string> = {
    Main: "Principal",
    GPU: "GPU",
    Renderer: "Renderização",
    Utility: "Utilitário",
    Crashpad: "Relatório de falhas",
    Helper: "Auxiliar",
    Audio: "Áudio",
  };
  return labels[role];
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

export function reasonLabel(reason: string): string {
  if (locale !== "pt-BR") return reason;
  return reason
    .replace("no-processes", "sem processos")
    .replace("foreground-window", "janela em primeiro plano")
    .replace("visible-window", "janela visível")
    .replace("iconic-window", "janela minimizada")
    .replace("window-off-screen", "janela fora da tela")
    .replace("no-titled-window", "sem janela com título")
    .replace(/onScreen=/g, "naTela=")
    .replace(/iconic=/g, "minimizada=")
    .replace(/foreground=/g, "primeiroPlano=");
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
    .replace(/^Process discovery failed: /, "Falha na descoberta de processos: ")
    .replace(/^Could not persist recovery data: /, "Não foi possível persistir a recuperação: ")
    .replace(/; recovery was preserved\.$/, "; recuperação preservada.")
    .replace(/^Limits applied to (\d+) processes$/, "Limites aplicados a $1 processos");
}
