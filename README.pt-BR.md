<div align="center">

<img src="assets/logo.png" alt="Logo do Memory Sentry" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)
[![CI](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![Última release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&display_name=tag)](https://github.com/yanlvl99/memory-sentry/releases)

[English](README.md) · Português (Brasil)

</div>

O Memory Sentry reduz quanta RAM o Spotify Desktop mantém em uso enquanto roda em segundo plano
no Windows. Os controles ficam dentro do Spotify, pelo Spicetify; um programa pequeno e
separado faz o trabalho de memória.

O custo: o Spotify pode demorar um pouco mais para responder quando você traz ele de volta.

É um projeto independente da comunidade, não um produto oficial do Spotify nem do Spicetify.
Ainda está em testes (release candidate, ainda não é a versão estável), mas a versão x64 já
roda no dia a dia faz tempo. Retorno de quem usa é bem-vindo.

<div align="center">

![Painel do Memory Sentry dentro do Spotify, ao lado do Gerenciador de Tarefas do Windows mostrando o grupo de processos do Spotify em 67,7 MB.](assets/readme-banner.png)

*Uma sessão, não um benchmark controlado de antes e depois.*

</div>

## Requisitos

- Windows 10 ou 11 desktop, x64 ou ARM64.
- Spotify Desktop e [Spicetify CLI](https://spicetify.app/) para o mesmo usuário do Windows.

Num PC ARM64, retorno de hardware real é especialmente bem-vindo: uma
[issue](https://github.com/yanlvl99/memory-sentry/issues) curta contando se funcionou ajuda.

## Instalação

1. Baixe o MSI do seu PC (`x64` ou `arm64`) nas
   [releases do GitHub](https://github.com/yanlvl99/memory-sentry/releases).
2. Rode como o mesmo usuário que roda o Spotify e o Spicetify. **Não rode como Administrador.**
3. Quando o Spotify recarregar, abra **Memory Sentry** na barra lateral dele.

Esses MSIs são a única instalação suportada. Os instaladores não são assinados e podem disparar
avisos do SmartScreen; não desative ferramentas de segurança do Windows para contornar um aviso.

Atualização e desinstalação: [guia de instalação](docs/INSTALLATION.md).

## Uso

- **Ativado** limita a memória do Spotify em segundo plano. **Desativado** para de aplicar
  novos limites e libera os já aplicados.
- **Otimizar quando** escolhe quando a limitação começa: minimizado, na bandeja ou visível
  fora de foco. Pelo menos um fica selecionado; instalação nova seleciona minimizado e
  bandeja. Há um atraso curto antes de limitar.
- Você pode definir limites próprios (4–256 MB) por tipo de processo ou por tag. Eles só valem
  nos estados de segundo plano selecionados, nunca com o Spotify na sua frente. Limites
  automáticos nunca passam de 46 MB.

Regras completas: [quando os limites se aplicam](docs/SERVER.md#when-limits-apply) (em inglês).

## Como funciona

O Spotify roda vários processos (áudio, renderização, GPU, utilitários). O Memory Sentry
acha esses processos, separa cada um por tipo e limita a memória que cada um mantém na RAM —
o **working set** — através de
[`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

Working set menor não é memória liberada de vez. A memória comprometida do Spotify não cai, e
as páginas podem voltar quando ele retoma — é daí que vem o atraso curto.

O Memory Sentry só mexe nos processos do Spotify e não promete economia fixa.

## Privacidade e segurança

Tudo roda no seu PC. Nenhum dado de uso, analytics, crash report ou log remoto é enviado para
lugar nenhum.

A única requisição externa automática é verificar nas releases do GitHub se há versão nova ao
abrir o painel; o resultado é reaproveitado por 24 horas. Dá para desligar em Configurações,
e nada baixa ou instala sozinho.

O painel fala com o programa de memória só neste PC (`127.0.0.1`), com um segredo criado para a
sua instalação.

Detalhes: [PRIVACY.md](PRIVACY.md) e [SECURITY.md](SECURITY.md) (em inglês).

Sugestões e relatos de erro são bem-vindos nas
[issues do GitHub](https://github.com/yanlvl99/memory-sentry/issues). O painel copia as versões
e os detalhes para você revisar antes de enviar. Vulnerabilidades vão pelo
[relato privado](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Documentação

A documentação detalhada é em inglês.

Para usuários: [Instalação](docs/INSTALLATION.md) · [Quando os limites se aplicam](docs/SERVER.md) ·
[Solução de problemas](docs/TROUBLESHOOTING.md) · [Privacidade](PRIVACY.md) ·
[Segurança](SECURITY.md) · [Changelog](CHANGELOG.md)

Para quem contribui: [Como contribuir](CONTRIBUTING.md) · [Desenvolvimento](docs/DEVELOPMENT.md) · [Frontend](docs/FRONTEND.md) ·
[Benchmarking](docs/BENCHMARKING.md) · [Checklist de release](docs/RELEASE_CHECKLIST.md)

## Licença

[MPL-2.0](LICENSE). Releases publicadas antes dessa mudança continuam sob a licença com que
foram distribuídas. Os avisos de crates de terceiros estão em
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), incluído na pasta docs do instalador.
