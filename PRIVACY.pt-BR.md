# Privacidade

English: [PRIVACY.md](PRIVACY.md)

O Memory Sentry roda no seu PC e não envia dado de uso pra lugar nenhum: sem analytics, sem
relatório de erro, sem log remoto.

O único pedido automático pra fora do seu PC é a checagem de atualização abaixo, e dá pra
desligar ela. O painel também conversa com o programa de memória neste PC (`127.0.0.1`).

## O que ele lê

Pra achar os processos do Spotify e limitar eles, o programa lê detalhes de processo do
Windows: quais processos são do Spotify, quanta memória cada um mantém na RAM, uma estimativa
de uso de CPU e checagens de identidade pra nunca tocar no processo errado.

O painel mostra tipos de processo, memória em uso, estimativas de CPU e estado da janela, tudo
vindo do programa local. Taxas de falha de página e atividade recente só aparecem com o modo
Debug ligado em Detalhes. IDs de processo só aparecem no menu do processo e na tabela do modo
Debug.

Credenciais da conta do Spotify, nomes de música, dados de playlist e histórico do que você
ouviu não são lidos nem guardados.

## O que fica no seu PC

Configurações, o segredo criado na sua instalação, um arquivo de recuperação listando os
processos limitados no momento e logs ficam em `%LOCALAPPDATA%\MemorySentryForSpicetify`. Um
arquivo de log que passa de 512 KB é renomeado pra um `.previous.log` com data e hora antes da
próxima escrita; logs rotacionados não são apagados automaticamente, então a pasta pode crescer
com o tempo.

Desinstalar mantém a pasta de dados e os logs, então reinstalar mantém eles — menos o segredo,
que é apagado junto com as cópias de configuração que podem guardar ele. Um arquivo de
configuração que não dá pra ler é apagado em vez de mantido.

## Checagem de atualização e armazenamento do navegador

Quando o painel abre, ele pergunta à API pública de releases do GitHub se existe um Memory
Sentry mais novo (quem está numa pré-release também vê pré-releases mais novas). O GitHub vê seu
endereço IP e seu user agent, como em qualquer pedido na web.

Nenhuma configuração, dado de processo ou identificador vai junto, e nada é baixado ou instalado
automaticamente. Em Configurações → Sobre tem um interruptor pra desligar a checagem automática;
a checagem manual continua disponível lá.

O painel guarda cinco coisas no armazenamento do navegador dentro do Spotify: modo debug
ligado/desligado, a versão de atualização dispensada, se o aviso de limite baixo foi confirmado,
o interruptor da checagem automática e o último resultado da checagem (versão, notas e hora,
reaproveitado por 24 horas; se uma checagem posterior falhar, o último resultado é mostrado).
Nada além disso fica guardado lá.

Botões de copiar só escrevem na área de transferência quando clicados. **Copiar detalhes** e
**Copiar versões** são limpos pra compartilhar (sem segredo, caminhos ou IDs de processo); as
cópias do modo Debug em Detalhes (**Copiar JSON de status**, **Copiar log de atividade**) são
cruas, com IDs de processo, então confira antes. **Relatar problema** abre um formulário de
issue do GitHub já preenchido no seu navegador, levando as versões e os detalhes no endereço;
você confere e edita lá, e nada é enviado até você mandar o formulário.

## Conexão local

O programa só escuta neste PC (`127.0.0.1`), confere se os pedidos vêm mesmo do Spotify e exige
o segredo criado na sua instalação. Ele não foi feito pra ficar exposto numa rede.

## Dependências e instalação

O programa é em Rust, feito sobre a biblioteca MemLeash fixada num commit. Ele não baixa nada
enquanto roda; a checagem de atualização acima é o painel perguntando às releases do GitHub.

Node.js não é necessário, exceto que o Node.js 22+ pode ser pedido uma vez pra restaurar
limites registrados por uma instalação antiga baseada em Node. O código e o instalador são
públicos. O instalador não pede direitos de administrador e não desativa proteções do sistema
operacional.

## Seu controle

Selecione **Desativado** no painel pra desligar a limitação; veja
[quando os limites valem](docs/SERVER.pt-BR.md#quando-os-limites-valem). O pacote inclui
desinstalador e um procedimento de recuperação.

Uma parada forçada ou travamento do sistema pode interromper a limpeza, então os limites são
registrados antes de valer e a recuperação é tentada na próxima partida.
