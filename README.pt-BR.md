# Memory Sentry

[![Release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&sort=semver&label=release)](https://github.com/yanlvl99/memory-sentry/releases)
[![Validation](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![License](https://img.shields.io/github/license/yanlvl99/memory-sentry?label=license)](LICENSE)
![Status](https://img.shields.io/badge/status-experimental-orange)

[English](README.md) · Português (Brasil)

O Memory Sentry foi feito para reduzir o uso de RAM residente do Spotify Desktop enquanto ele roda em segundo plano. A [política de episódio](docs/SERVER.md#current-behavior) está descrita no guia do servidor (em inglês).

O custo: o Spotify pode demorar mais para voltar a responder quando você traz ele para o primeiro plano.

O painel é integrado ao Spotify pelo Spicetify. Um processo Rust separado, por usuário, cuida das operações de memória do Windows. O Memory Sentry é um projeto independente da comunidade, não é um produto oficial do Spotify nem do Spicetify.

![Painel do Memory Sentry dentro do Spotify, mostrando os papéis de memória por processo e os limites manuais, e o grupo de processos do Spotify no Gerenciador de Tarefas do Windows.](assets/readme-banner.png)

*Captura do painel de uma sessão. Não é um benchmark controlado de antes e depois.*

> **Experimental:** a versão atual é um release candidate, não uma versão estável. A matriz completa de testes no desktop Windows ainda está incompleta. Resultados e tempos de restauração variam conforme hardware, carga e configuração do Windows.

## O que ele faz

- **Limites por processo:** monitora a árvore de processos do Spotify em vez de tratar o aplicativo como um processo só.
- **Controle por episódio:** veja a [política de episódio](docs/SERVER.md#current-behavior).
- **Gatilhos de segundo plano:** escolha se a otimização roda com o Spotify atrás de outra janela, minimizado, na bandeja, ou em qualquer combinação desses estados.

## Requisitos

- Windows 10 ou Windows 11, edição desktop.
- Arquitetura x64. Um instalador ARM64 também é publicado, mas não foi testado em hardware ARM64 real e ARM64 não é uma configuração suportada; use por sua conta e risco.
- Spotify Desktop e [Spicetify CLI](https://spicetify.app/) instalados para o mesmo usuário do Windows.

Windows Server, macOS e Linux não são suportados.

## Instalação

1. Abra a [página de releases no GitHub](https://github.com/yanlvl99/memory-sentry/releases).
2. Baixe o MSI **Memory Sentry** `x64` junto com o checksum `.sha256`. (O MSI `arm64` é publicado sem teste em hardware real; veja Requisitos.)
3. Verifique o checksum antes de rodar o instalador.
4. Rode o MSI como o mesmo usuário do Windows que roda o Spotify e o Spicetify. **Não rode como Administrador.**
5. Quando a instalação terminar e o Spotify recarregar, abra **Memory Sentry** na barra lateral do Spotify.

Veja o [guia de instalação](docs/INSTALLATION.md) (em inglês) para instruções detalhadas de instalação, atualização e desinstalação.

O MSI oficial por usuário, baixado das releases do GitHub, é o único método de instalação suportado.

**Aviso sobre as releases:** os instaladores atuais não são assinados e podem mostrar avisos de reputação do Windows SmartScreen. Um checksum SHA-256 confirma a integridade do arquivo, não a identidade de quem publicou. Não desative ferramentas de segurança do Windows nem ignore avisos sem conferir.

## Usando o Memory Sentry

Abra o Memory Sentry na barra lateral do Spotify.

O modo principal de memória tem dois estados:

- **Ativado:** roda a política de episódio e permite limites manuais por papel ou por tag de processo.
- **Desativado:** para de aplicar novos limites e libera os limites já aplicados.

Em **Otimizar quando**, selecione os estados da janela do Spotify que disparam a otimização e escolha o atraso de segundo plano.

## Como ele gerencia a memória

O Spotify roda vários processos para tarefas diferentes, como áudio, renderização, GPU e serviços utilitários. O Memory Sentry descobre essa árvore de processos e classifica cada um pelo papel.

Quando os limites se aplicam é a [política de episódio](docs/SERVER.md#current-behavior).

No Windows, o Memory Sentry aplica limites de working set por processo através de [`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

### O que working set significa

O **working set** de um processo é a parte da memória dele que está residente na RAM física.

Mudar um limite de working set não descomita a memória do processo nem reduz diretamente o tamanho de commit. As páginas podem precisar voltar a ficar residentes quando o Spotify retoma, o que pode aumentar page faults e atrasar a interação.

O Memory Sentry gerencia só a árvore de processos do Spotify. Não é um limpador de RAM do sistema inteiro e não promete uma quantidade ou porcentagem fixa de economia.

Para uma forma repetível de medir mudanças de memória e tempo de restauração, veja o [guia de benchmarking](docs/BENCHMARKING.md) (em inglês).

### Comportamento de recuperação

Antes de aplicar um limite, o servidor registra o processo afetado para o limite poder ser liberado depois, de volta aos limites padrão (soft) do Windows.

Se a restauração não puder ser confirmada, os dados de recuperação são mantidos para outra tentativa. Não apague arquivos de recuperação manualmente.

## Privacidade e segurança

O Memory Sentry foi feito para rodar localmente.

- Sem telemetria, SDK de analytics, serviço de crash report ou log remoto.
- Quando o painel abre, ele verifica nas releases do GitHub se há uma versão mais nova. Essa verificação automática pode ser desligada em Configurações > Sobre, e nada baixa ou instala sozinho.
- A API do servidor escuta só em `127.0.0.1` e exige um token interno por instalação.
- Configurações, dados de recuperação e logs de diagnóstico ficam no PC.
- Metadados de processo são lidos para descobrir e monitorar a árvore do Spotify. Credenciais da conta do Spotify, nomes de faixas, playlists e histórico de escuta não são lidos nem armazenados.
- O instalador roda por usuário e não exige privilégios de administrador.

Veja [PRIVACY.md](PRIVACY.md) e [SECURITY.md](SECURITY.md) para mais detalhes (em inglês). O contato é pelas [issues do GitHub](https://github.com/yanlvl99/memory-sentry/issues); vulnerabilidades vão pelo [relato privado](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Desenvolvimento

O projeto usa Rust no servidor Windows e TypeScript no Custom App do Spicetify.

Requisitos:
- Toolchain Rust estável.
- Node.js 22+ para o build do Custom App.

Os comandos de validação estão no [guia de desenvolvimento](docs/DEVELOPMENT.md#validate) (em inglês).

O CI também builda os pacotes Windows x64 e ARM64. O pacote ARM64 não foi rodado em hardware ARM64 real. Verificações automatizadas não substituem testar o aplicativo completo com o Spotify num desktop Windows.

Veja o [guia de desenvolvimento](docs/DEVELOPMENT.md) (em inglês) para detalhes de build, empacotamento e testes.

## Documentação

A documentação detalhada é em inglês:

- [Guia de instalação](docs/INSTALLATION.md)
- [Guia do servidor](docs/SERVER.md)
- [Guia do frontend](docs/FRONTEND.md)
- [Solução de problemas](docs/TROUBLESHOOTING.md)
- [Guia de benchmarking](docs/BENCHMARKING.md)
- [Guia de desenvolvimento](docs/DEVELOPMENT.md)
- [Política de privacidade](PRIVACY.md)
- [Política de segurança](SECURITY.md)
- [Changelog](CHANGELOG.md)

## Licença

O Memory Sentry é licenciado sob a [MPL-2.0](LICENSE). Releases publicadas antes dessa mudança continuam sob a licença com que foram distribuídas.
