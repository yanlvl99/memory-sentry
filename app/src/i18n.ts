// Typed UI strings. English is the shape; Portuguese must match it key for key,
// so a missing translation is a compile error instead of a fallback at runtime.

import type { Role, WindowState } from "./contract";

const en = {
  title: "Memory Sentry",
  subtitle: "Spotify RAM tool for Windows",
  connected: "Server connected",
  waiting: "Waiting for server",
  reconnecting: "Reconnecting…",
  unavailable: "Server unavailable",
  contact: "Report a problem",
  issues: "GitHub issues",
  copyDiagnostic: "Copy diagnostic",
  diagnosticCopied: "Diagnostic copied. It has no token, file paths or track names.",
  loading: "Contacting the local server…",
  connectionLost:
    "Connection to the server was lost. The values below are the last known state; retrying automatically.",
  incompatibleTitle: "App and server versions do not match",
  incompatibleBody:
    "This dashboard cannot read the local server's replies. Reinstall the official Memory Sentry setup so both sides update together, then reopen this page.",
  tokenMissingTitle: "Memory Sentry was not finished installing",
  tokenMissingBody:
    "The installer did not substitute the access token in this app. Reinstall the official Memory Sentry setup, then reopen this page.",
  offlineTitle: "Memory Sentry server is not connected",
  offlineLead:
    "Memory Sentry runs as a small local server that applies Spotify memory limits on Windows. Spicetify cannot change working-set limits from inside the app, so a separate per-user process does it — and it could not be reached just now.",
  offlineStep1: "Install or repair the server using the official setup from GitHub Releases.",
  offlineStep2:
    "Memory Sentry starts with Windows and keeps running in the background; if it is not running, open the install folder (%LOCALAPPDATA%\\Programs\\MemorySentryForSpicetify) and run MemorySentry.exe there.",
  offlineStep3:
    "If it still fails, open the installation guide or check startup.log in the Memory Sentry logs folder.",
  retry: "Retry now",
  retrying: "Reconnecting…",
  downloadSetup: "Download official setup",
  installGuide: "Installation guide",
  totalResident: "Spotify resident memory",
  processes: "{count} processes",
  withLimit: "{count} with limit",
  modeLabel: "Memory mode",
  enabled: "Enabled",
  disabled: "Disabled",
  disabledNote:
    "Memory Sentry is off. Limits are released and no automatic or manual limits will be applied.",
  disabledRestoring:
    "Memory Sentry is off. It is retrying releasing the limits on {count} process(es); no new limits will be applied.",
  activated: "Memory Sentry activated",
  deactivated: "Memory Sentry deactivated",
  composition: "Memory by process",
  compositionHint: "Click a segment to open its role.",
  noProcesses:
    "No eligible processes detected. Open Spotify and wait for process discovery. Memory Sentry will not guess at unknown process identities.",
  roleColumn: "Role",
  memoryColumn: "Resident",
  stateColumn: "State",
  limitColumn: "Limit per process",
  automatic: "Automatic",
  manual: "Manual",
  manualLimit: "Limit for {role} (MB)",
  limitRange: "Enter a whole number from {min} to {max} MB.",
  limitApplied: "Fixed limit applied to this role.",
  limitSaved: "Fixed limit saved for this role; it applies in the next background episode.",
  limitCleared: "Role limit removed; the automatic floor applies again.",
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
  saveFailed: "Could not save settings.",
  optimizeWhen: "Optimize when",
  optimizeWhenDesc: "Which window states start optimization. At least one stays on.",
  whenBackground: "Window behind",
  whenMinimized: "Minimized",
  whenHidden: "Hidden",
  delay: "Delay",
  delayDesc: "How long Spotify must stay out of the foreground before limits apply.",
  refresh: "Refresh",
  refreshDesc:
    "How often this page re-reads memory while it is open; the server samples at the same rate.",
  second: "{value} second",
  seconds: "{value} seconds",
  refreshValue: "{value} ms",
  lowLimitTitle: "Low limit warning · {role}",
  lowLimitWarning:
    "The requested {capMB} MB limit is below this role's automatic floor ({defaultMB} MB) and may cause slowdowns, glitches, or failures. Review the risk before continuing.",
  lowLimitWait: "You can proceed in {countdown}.",
  lowLimitReady: "You can apply the limit now.",
  ackLowLimit: "I understand this can cause problems; do not show this warning again.",
  waitBeforeApply: "Wait {seconds}s…",
  confirmLowLimit: "Apply lower limit",
  cancel: "Cancel",
  safetySummary: "How limits and risks work",
  intro:
    "Memory Sentry trims Spotify once per background episode, caps each role in every selected trigger state, and lets you set a fixed limit per role. The Disabled mode turns memory management off; caps are released back to the Windows default limits when management is disabled or Spotify returns to the foreground.",
  safety:
    "Each background episode trims every process once and, in every selected trigger state, pins it at its role floor even when memory is plentiful; a process with active audio caps at 46 MB (36 MB when memory is scarce), and limits release when Spotify returns to the foreground. A manual limit sets the cap value for a whole role, and a low one can cause failures. A working-set limit does not necessarily reduce resident memory immediately; this changes resident working-set memory, not committed memory. Very low-end PCs may briefly show a black window on restore; that alone does not prove a reload if the previous UI state returns. Input may take a few seconds to respond.",
  privateNote: "Excludes shared pages; comparable to Task Manager memory.",
  sharedNote: "Includes shared pages and can exceed Task Manager memory.",
  debugMode: "Debug mode",
  debugDesc: "Measurements, the process table and recent activity from the local server.",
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
  manualRange: "Manual limit range",
  server: "Server",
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
  created: "Created",
  pin: "Manual pin",
  faults: "Faults",
  faultsPerSec: "Faults/s",
  cpu: "CPU",
  activity: "Recent activity",
  noEvents: "No activity recorded yet.",
  copyStatus: "Copy status JSON",
  copyEvents: "Copy activity log",
  debugPrivacy: "These values come from the local server on this PC; diagnostics stay on this PC.",
  lastAction: "Last episode action: {count} action(s) applied.",
  footer:
    "Windows 10/11 desktop only · Diagnostics stay on this PC. A separate process is required to call Win32 working-set APIs.",
  serverError: "The local server returned an error.",
  statusError:
    "Could not connect to the local Memory Sentry server. Check startup.log in %LOCALAPPDATA%\\MemorySentryForSpicetify\\logs.",
} as const;

export type Strings = { [K in keyof typeof en]: string };

const pt: Strings = {
  title: "Memory Sentry",
  subtitle: "Ferramenta de RAM para o Spotify no Windows",
  connected: "Servidor conectado",
  waiting: "Aguardando servidor",
  reconnecting: "Reconectando…",
  unavailable: "Servidor indisponível",
  contact: "Relatar um problema",
  issues: "Issues no GitHub",
  copyDiagnostic: "Copiar diagnóstico",
  diagnosticCopied: "Diagnóstico copiado. Ele não tem token, caminhos de arquivo nem nomes de faixas.",
  loading: "Contatando o servidor local…",
  connectionLost:
    "A conexão com o servidor foi perdida. Os valores abaixo são o último estado conhecido; tentando reconectar automaticamente.",
  incompatibleTitle: "As versões do app e do servidor não combinam",
  incompatibleBody:
    "Este painel não consegue ler as respostas do servidor local. Reinstale o instalador oficial do Memory Sentry para os dois lados atualizarem juntos e reabra esta página.",
  tokenMissingTitle: "A instalação do Memory Sentry não foi concluída",
  tokenMissingBody:
    "O instalador não substituiu o token de acesso neste app. Reinstale o instalador oficial do Memory Sentry e reabra esta página.",
  offlineTitle: "O servidor do Memory Sentry não está conectado",
  offlineLead:
    "O Memory Sentry roda como um pequeno servidor local que aplica os limites de memória do Spotify no Windows. O Spicetify não consegue alterar limites de working set por dentro do app, então um processo separado por usuário faz isso — e ele não pôde ser contatado agora.",
  offlineStep1: "Instale ou repare o servidor usando o instalador oficial em GitHub Releases.",
  offlineStep2:
    "O Memory Sentry inicia com o Windows e continua rodando em segundo plano; se ele não estiver rodando, abra a pasta de instalação (%LOCALAPPDATA%\\Programs\\MemorySentryForSpicetify) e execute o MemorySentry.exe nela.",
  offlineStep3:
    "Se ainda falhar, abra o guia de instalação ou consulte o startup.log na pasta de logs do Memory Sentry.",
  retry: "Tentar novamente",
  retrying: "Reconectando…",
  downloadSetup: "Baixar instalador oficial",
  installGuide: "Guia de instalação",
  totalResident: "Memória residente do Spotify",
  processes: "{count} processos",
  withLimit: "{count} com limite",
  modeLabel: "Modo de memória",
  enabled: "Ativado",
  disabled: "Desativado",
  disabledNote:
    "O Memory Sentry está desativado. Os limites foram liberados e nenhum limite automático ou manual será aplicado.",
  disabledRestoring:
    "O Memory Sentry está desativado. Tentando liberar os limites de {count} processo(s); nenhum novo limite será aplicado.",
  activated: "Memory Sentry ativado",
  deactivated: "Memory Sentry desativado",
  composition: "Memória por processo",
  compositionHint: "Clique num segmento para abrir o papel dele.",
  noProcesses:
    "Nenhum processo elegível detectado. Abra o Spotify e aguarde a descoberta dos processos. O Memory Sentry não tenta adivinhar identidades de processos desconhecidos.",
  roleColumn: "Papel",
  memoryColumn: "Residente",
  stateColumn: "Estado",
  limitColumn: "Limite por processo",
  automatic: "Automático",
  manual: "Manual",
  manualLimit: "Limite para {role} (MB)",
  limitRange: "Digite um número inteiro de {min} a {max} MB.",
  limitApplied: "Limite fixo aplicado a este papel.",
  limitSaved: "Limite fixo salvo para este papel; aplica no próximo episódio em segundo plano.",
  limitCleared: "Limite do papel removido; o piso automático volta a valer.",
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
  saveFailed: "Não foi possível salvar as configurações.",
  optimizeWhen: "Otimizar quando",
  optimizeWhenDesc: "Quais estados da janela iniciam a otimização. Ao menos um fica ativo.",
  whenBackground: "Janela atrás",
  whenMinimized: "Minimizado",
  whenHidden: "Oculto",
  delay: "Atraso",
  delayDesc: "Tempo que o Spotify precisa ficar fora do primeiro plano antes de aplicar os limites.",
  refresh: "Atualização",
  refreshDesc:
    "Com que frequência esta página rele a memória enquanto está aberta; o servidor amostra na mesma taxa.",
  second: "{value} segundo",
  seconds: "{value} segundos",
  refreshValue: "{value} ms",
  lowLimitTitle: "Aviso de limite baixo · {role}",
  lowLimitWarning:
    "O limite solicitado de {capMB} MB é menor que o piso automático deste papel ({defaultMB} MB) e pode causar lentidão, falhas visuais ou erros. Revise o risco antes de continuar.",
  lowLimitWait: "Você poderá prosseguir em {countdown}.",
  lowLimitReady: "Você já pode aplicar o limite.",
  ackLowLimit: "Entendo que isso pode causar problemas; não mostrar mais este aviso.",
  waitBeforeApply: "Aguarde {seconds}s…",
  confirmLowLimit: "Aplicar limite menor",
  cancel: "Cancelar",
  safetySummary: "Como os limites e riscos funcionam",
  intro:
    "O Memory Sentry faz um trim por episódio em segundo plano, limita cada papel em qualquer estado de gatilho selecionado e permite definir um limite fixo por papel. O modo Desativado desliga o gerenciamento; os tetos são liberados de volta aos limites padrão do Windows ao desativar o gerenciamento ou quando o Spotify volta ao primeiro plano.",
  safety:
    "Cada episódio em segundo plano faz um trim em cada processo e, em qualquer estado de gatilho selecionado, fixa o limite no piso do papel mesmo com memória sobrando; processo com áudio ativo é limitado a 46 MB (36 MB com memória escassa), e os limites são liberados quando o Spotify volta ao primeiro plano. Um limite manual define o valor para o papel inteiro, e um valor baixo pode causar falhas. Um limite de working set não reduz necessariamente a memória residente de imediato; ele muda a memória residente de working set, não a memória commitada. PCs muito fracos podem mostrar uma janela preta breve ao restaurar; isso por si só não prova um reload se o estado anterior da interface voltar. A entrada pode levar alguns segundos para responder.",
  privateNote: "Exclui páginas compartilhadas; comparável à memória do Gerenciador de Tarefas.",
  sharedNote: "Inclui páginas compartilhadas e pode superar o valor do Gerenciador de Tarefas.",
  debugMode: "Modo debug",
  debugDesc: "Medições, tabela de processos e atividade recente do servidor local.",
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
  manualRange: "Faixa do limite manual",
  server: "Servidor",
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
  created: "Criação",
  pin: "Trava manual",
  faults: "Falhas",
  faultsPerSec: "Falhas/s",
  cpu: "CPU",
  activity: "Atividade recente",
  noEvents: "Ainda não há atividade registrada.",
  copyStatus: "Copiar status JSON",
  copyEvents: "Copiar registro de atividade",
  debugPrivacy: "Estes valores vêm do servidor local neste PC; os diagnósticos ficam neste PC.",
  lastAction: "Última ação de episódio: {count} ação(ões) aplicada(s).",
  footer:
    "Somente Windows 10/11 desktop · Os diagnósticos ficam neste PC. Um processo separado é necessário para chamar as APIs Win32 de working set.",
  serverError: "O servidor local retornou um erro.",
  statusError:
    "Não foi possível conectar ao servidor local do Memory Sentry. Consulte startup.log em %LOCALAPPDATA%\\MemorySentryForSpicetify\\logs.",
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

/** Rewrite only the one message shape the server emits in English. */
export function localizeEvent(message: string): string {
  if (locale !== "pt-BR") return message;
  return message.replace(/^Settings updated: /, "Configurações atualizadas: ");
}
