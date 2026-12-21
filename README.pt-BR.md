<div align="center">

<img src="assets/logo.png" alt="Logo do Memory Sentry" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)
[![CI](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![Última release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&display_name=tag)](https://github.com/yanlvl99/memory-sentry/releases)

[English](README.md) · Português (Brasil)

</div>

Deixe o Spotify aberto em segundo plano e ele continua segurando um pedaço bom da RAM, mesmo
quando você não está ouvindo nada. O Memory Sentry faz ele segurar menos enquanto fica em
segundo plano no Windows, pra essa memória ficar livre pro que você está fazendo de verdade.

Você controla tudo de dentro do próprio Spotify, pelo Spicetify (a ferramenta que permite
customizar o Spotify). Um programa pequeno e separado faz o trabalho de memória.

Sua música continua tocando sem interrupções com o Memory Sentry ligado. O custo aparece
quando você abre a janela do Spotify de novo: ele pode demorar um instante a mais pra
responder. Se você minimiza o Spotify e troca de música pela miniatura ou pelo miniplayer,
esse é exatamente o caso pra que ele foi feito.

É um projeto independente da comunidade, não um produto oficial do Spotify nem do Spicetify.
Ainda está em testes — é um release candidate, ainda não é a versão estável —, mas a versão
x64 já roda no dia a dia faz tempo. Se testar, contar como foi ajuda bastante.

<div align="center">

![Painel do Memory Sentry dentro do Spotify, ao lado do Gerenciador de Tarefas do Windows mostrando o grupo de processos do Spotify em 67,7 MB.](assets/readme-banner.png)

*Uma sessão, não um benchmark controlado de antes e depois.*

</div>

## Requisitos

- Windows 10 ou 11 desktop, x64 ou ARM64.
- Spotify Desktop e [Spicetify CLI](https://spicetify.app/) para o mesmo usuário do Windows.

Se o seu PC é ARM64, a gente quer muito saber como foi: uma
[issue](https://github.com/yanlvl99/memory-sentry/issues) curta contando se funcionou já ajuda
bastante.

## Instalação

1. Baixe o MSI do seu PC (`x64` ou `arm64`) nas
   [releases do GitHub](https://github.com/yanlvl99/memory-sentry/releases).
2. Rode como o mesmo usuário que roda o Spotify e o Spicetify. **Não rode como Administrador.**
3. Quando o Spotify recarregar, abra **Memory Sentry** na barra lateral dele.

Esses MSIs são o único jeito suportado de instalar. Eles não são assinados, então o
SmartScreen do Windows pode mostrar um aviso. Não desligue as ferramentas de segurança do
Windows pra passar por esse aviso.

Atualização e desinstalação: [guia de instalação](docs/INSTALLATION.pt-BR.md).

## Uso

- **Ativado** mantém a memória do Spotify baixa em segundo plano. **Desativado** para de
  aplicar limites e solta os que já estavam valendo.
- **Otimizar quando** é onde você escolhe quando isso começa: com o Spotify minimizado,
  escondido na bandeja ou na tela, mas sem ser a janela que você está usando. Pelo menos uma
  opção fica ligada; numa instalação nova, vem minimizado e bandeja. Tem um atrasinho antes de
  começar a limitar.
- Se os limites automáticos não servirem pra você, defina os seus (4–256 MB) pra cada tipo de
  processo do Spotify, ou pra um processo específico pela tag dele. Seus limites só valem nas
  situações de segundo plano que você escolheu — nunca com o Spotify na sua frente. Os limites
  automáticos nunca passam de 46 MB.

Regras completas: [quando os limites valem](docs/SERVER.pt-BR.md#quando-os-limites-valem).

## Como funciona

O Spotify não é um programa só, são vários rodando lado a lado: um toca o áudio, outro desenha
a janela, outro conversa com a GPU, e por aí vai. O Memory Sentry encontra cada um deles e
limita quanta RAM cada um guarda pra si — o que o Windows chama de **working set** — usando
[`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

Isso não libera a memória do Spotify de vez. A memória que ele reservou continua reservada, e
quando você volta, parte dela precisa ser trazida de volta pra RAM — é daí que vem aquele
atrasinho que você pode notar.

O Memory Sentry só mexe nos processos do próprio Spotify, e quanto você economiza depende da
sua máquina. Não tem um número fixo pra prometer.

## Privacidade e segurança

Tudo roda no seu PC. Nada sobre o seu uso é enviado pra lugar nenhum: sem dados de uso, sem
analytics, sem relatório de erro, sem log.

O único pedido automático pra fora é a checagem de versão nova nas releases do GitHub quando
você abre o painel, e a resposta é reaproveitada por 24 horas. Dá pra desligar isso em
Configurações. Nada baixa nem se instala sozinho.

O painel e o programa de memória só conversam entre si no seu próprio PC (`127.0.0.1`),
usando um segredo criado na instalação.

Detalhes: [PRIVACY.pt-BR.md](PRIVACY.pt-BR.md) e [SECURITY.pt-BR.md](SECURITY.pt-BR.md).

Achou um bug ou teve uma ideia? Abra uma
[issue no GitHub](https://github.com/yanlvl99/memory-sentry/issues). O painel copia os dados
das suas versões pra você conferir antes de enviar. Problema de segurança vai pelo
[relato privado](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Code signing policy

A assinatura de código ainda não está configurada, e os downloads atuais não são assinados. Depois que o projeto for aprovado:

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

- Authors: [yanlvl99](https://github.com/yanlvl99)
- Reviewers: [yanlvl99](https://github.com/yanlvl99)
- Approvers: [yanlvl99](https://github.com/yanlvl99)
- Privacy policy: [PRIVACY.pt-BR.md](PRIVACY.pt-BR.md) — o Memory Sentry não coleta dados de uso.

Só builds de release feitos a partir do código-fonte deste repositório serão enviados para
assinatura, e cada release é aprovada manualmente. Downloads publicados antes da assinatura
estar configurada podem continuar sem assinatura.

## Documentação

A documentação pra quem contribui é em inglês.

Para usuários: [Instalação](docs/INSTALLATION.pt-BR.md) · [Quando os limites valem](docs/SERVER.pt-BR.md) ·
[Solução de problemas](docs/TROUBLESHOOTING.pt-BR.md) · [Privacidade](PRIVACY.pt-BR.md) ·
[Segurança](SECURITY.pt-BR.md) · [Changelog](CHANGELOG.md) (em inglês)

Para quem contribui: [Como contribuir](CONTRIBUTING.md) · [Desenvolvimento](docs/DEVELOPMENT.md) · [Frontend](docs/FRONTEND.md) ·
[Benchmarking](docs/BENCHMARKING.md) · [Checklist de release](docs/RELEASE_CHECKLIST.md)

## Licença

[MPL-2.0](LICENSE). Releases antigas continuam sob a licença com que foram distribuídas. Os
avisos das crates de terceiros que ele usa estão em
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), que também vem na pasta docs do instalador.
