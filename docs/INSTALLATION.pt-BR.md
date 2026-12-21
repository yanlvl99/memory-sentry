# Guia de instalação

English: [INSTALLATION.md](INSTALLATION.md)

**Funciona em: Windows 10 e Windows 11 desktop, x64 ou ARM64.**

Não sabe qual é o seu PC? Em Configurações → Sistema → Sobre aparece o tipo do sistema
("sistema operacional de 64 bits, processador baseado em x64" ou "processador baseado em ARM").

Você também precisa do [Spotify Desktop](https://open.spotify.com/download) e do
[Spicetify CLI](https://spicetify.app/), instalados pro mesmo usuário do Windows. Os controles
ficam dentro do Spotify, como um Custom App do Spicetify; um programa pequeno e separado faz o
trabalho de memória.

## Instalar

1. Abra a [página de releases](https://github.com/yanlvl99/memory-sentry/releases).
2. Baixe o instalador do seu PC (`-x64.msi` ou `-arm64.msi`) anexado à release.
3. Rode como o mesmo usuário do Windows que usa o Spotify e o Spicetify. Não rode como
   Administrador.
4. Não precisa fechar o Spotify. O instalador para qualquer Memory Sentry que esteja rodando
   antes.
5. Espere a etapa de configuração terminar. Ela registra o Memory Sentry no Spicetify e roda
   `spicetify apply`, que modifica o Spotify, checa atualização dele mesmo e pode reiniciar o
   Spotify. Essa é a parte demorada, mesmo com arquivos pequenos. A janela de progresso mostra
   a etapa e esconde o Cancelar enquanto roda, porque não dá pra interromper com segurança. O
   que aconteceu fica registrado em `logs\setup.log`.
6. Quando o Spotify voltar, abra **Memory Sentry** na barra lateral dele. Ele também fica
   configurado pra iniciar quando você entra no Windows.

Esses MSIs são o único jeito suportado de instalar. Os arquivos de código-fonte que o GitHub
gera servem pra ler o código, não pra instalar.

## Atualizar

Rode o MSI novo do mesmo jeito. O programa que está rodando é parado e, quando o novo começa,
ele primeiro solta qualquer limite que o antigo tinha registrado.

Vindo da versão antiga em Node.js: se ela deixou um `working-set-backup.json` pra trás, o
instalador para só aquele programa antigo e tenta o comando de restauração dele. Ele pode pedir
o Node.js 22+ uma vez, só pra isso. Nunca apague um backup de recuperação na mão pra forçar uma
atualização.

## Reparar

Rode o mesmo MSI de novo e escolha Reparar. Ele restaura os arquivos que vêm no instalador e
roda a configuração de novo; suas configurações ficam.

## Desinstalar

Use Configurações do Windows → Aplicativos → Aplicativos instalados → Memory Sentry →
Desinstalar.

Antes de apagar os arquivos, o Memory Sentry solta os limites que aplicou (o Spotify volta ao
padrão do Windows), tira a entrada de iniciar ao entrar no Windows e se desregistra do
Spicetify. O Spotify pode atualizar ou reiniciar nisso; você não precisa fechar ele na mão.

Se soltar os limites falhar, a desinstalação para e mantém o programa e os dados de
recuperação, pra nada ficar limitado sem caminho de volta.

Logs e configurações ficam em `%LOCALAPPDATA%\MemorySentryForSpicetify` depois de desinstalar,
então reinstalar mantém sua configuração. O segredo criado na sua instalação é apagado, junto
com as cópias de configuração que podem guardar ele; um arquivo de configuração que não dá pra
ler é apagado em vez de mantido. Reinstalar cria um segredo novo.

## Segurança e sistemas não suportados

O instalador é por usuário e não deve pedir direitos de administrador. Ele não desativa
antivírus, SmartScreen, firewall nem outras proteções do Windows.

O instalador não é assinado, então o Windows pode mostrar um aviso de reputação. Confira se o
download veio da página oficial de releases em vez de passar pelos avisos no escuro.

Não suportado: Windows Server, Windows 7/8/8.1, macOS e Linux.
