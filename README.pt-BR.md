<div align="center">

<img src="assets/logo.png" alt="Logo do Memory Sentry" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)

[English](README.md) · Português (Brasil)

</div>

O Memory Sentry reduz a RAM residente do Spotify Desktop enquanto ele roda em segundo plano no Windows. O painel fica dentro do Spotify, pelo Spicetify; um processo Rust separado, por usuário, faz o trabalho de memória no Windows.

O custo: o Spotify pode demorar mais para responder quando você traz ele de volta ao primeiro plano. É um projeto independente da comunidade, não um produto oficial do Spotify nem do Spicetify. Ainda está em testes (release candidate, ainda não é a versão estável), mas já roda no dia a dia faz tempo. Retorno de quem usa é bem-vindo.

<div align="center">

![Painel do Memory Sentry dentro do Spotify, ao lado do Gerenciador de Tarefas do Windows mostrando o grupo de processos do Spotify em 67,7 MB.](assets/readme-banner.png)

*Uma sessão, não um benchmark controlado de antes e depois.*

</div>

## Requisitos

- Windows 10 ou 11 desktop, x64.
- Spotify Desktop e [Spicetify CLI](https://spicetify.app/) para o mesmo usuário do Windows.

Um instalador ARM64 também é publicado, mas não foi testado em hardware ARM64 real e não é suportado; use por sua conta e risco. Se testar, [abra uma issue](https://github.com/yanlvl99/memory-sentry/issues) contando se funcionou ou qual erro apareceu — esse retorno é o único jeito de ele ser testado.

## Instalação

1. Baixe o MSI `x64` nas [releases do GitHub](https://github.com/yanlvl99/memory-sentry/releases).
2. Rode o MSI como o mesmo usuário que roda o Spotify e o Spicetify. **Não rode como Administrador.**
3. Quando o Spotify recarregar, abra **Memory Sentry** na barra lateral dele.

O MSI por usuário das releases do GitHub é a única instalação suportada. Os instaladores não são assinados e podem disparar avisos do SmartScreen. Não desative ferramentas de segurança do Windows para contornar um aviso.

Atualização e desinstalação: [guia de instalação](docs/INSTALLATION.md).

## Uso

- **Ativado** aplica limites em segundo plano; **Desativado** para de aplicar novos limites e libera os já aplicados.
- **Otimizar quando** escolhe os estados da janela que disparam a limitação: minimizado, na bandeja ou visível fora de foco. Pelo menos um fica selecionado; instalação nova seleciona minimizado e bandeja, com fora de foco desligado por padrão. Há um atraso antes de a limitação começar.
- Limites manuais (4–256 MB) por papel ou por tag de processo; eles só definem o valor do teto quando um gatilho selecionado se aplica, nunca em primeiro plano. Tetos automáticos nunca passam de 46 MB.

Regras completas de quando os limites se aplicam: [política de episódio](docs/SERVER.md#current-behavior).

## Como funciona

O Spotify roda vários processos (áudio, renderização, GPU, utilitários). O Memory Sentry encontra essa árvore, classifica cada processo pelo papel e limita o **working set** dele — a memória residente na RAM física — através de [`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

Working set menor não é memória liberada: o commit não cai, e as páginas podem voltar com page faults quando o Spotify retoma, que é de onde vem o atraso ao voltar ao primeiro plano. Ele gerencia só a árvore do Spotify e não promete economia fixa.

## Privacidade e segurança

Tudo roda localmente: sem telemetria, analytics, crash report ou log remoto. A única requisição externa automática é o painel verificar nas releases do GitHub se há versão nova ao abrir; dá para desligar em Configurações, e nada baixa ou instala sozinho. A API do servidor escuta só em `127.0.0.1` e exige um token por instalação.

Detalhes: [PRIVACY.md](PRIVACY.md) e [SECURITY.md](SECURITY.md). Sugestões e relatos de erro são bem-vindos nas [issues do GitHub](https://github.com/yanlvl99/memory-sentry/issues) — o painel copia as versões ou abre o formulário de issue pré-preenchido com elas e o diagnóstico redigido, para você revisar antes de enviar. Vulnerabilidades vão pelo [relato privado](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Documentação

A documentação detalhada é em inglês: [Instalação](docs/INSTALLATION.md) · [Servidor](docs/SERVER.md) · [Frontend](docs/FRONTEND.md) · [Solução de problemas](docs/TROUBLESHOOTING.md) · [Benchmarking](docs/BENCHMARKING.md) · [Desenvolvimento](docs/DEVELOPMENT.md) · [Privacidade](PRIVACY.md) · [Segurança](SECURITY.md) · [Changelog](CHANGELOG.md)

## Licença

[MPL-2.0](LICENSE). Releases publicadas antes dessa mudança continuam sob a licença com que foram distribuídas.
