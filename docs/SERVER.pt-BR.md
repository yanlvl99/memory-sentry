# Como o Memory Sentry limita o Spotify

English: [SERVER.md](SERVER.md)

Um programa pequeno, por usuário, faz o trabalho de memória no Windows; o painel dentro do
Spotify é só o controle. Pra instalar, veja [INSTALLATION.pt-BR.md](INSTALLATION.pt-BR.md).

Achar os processos do Spotify, ler a memória deles e aplicar os limites vem da biblioteca
MemLeash, fixada num commit em `server/Cargo.toml`. As regras abaixo, a conexão local com o
painel e as configurações salvas são do próprio Memory Sentry.

## Quando os limites valem

- Pelo menos uma situação de segundo plano fica sempre selecionada: minimizado, escondido na
  bandeja ou visível fora de foco. Numa instalação nova vem minimizado e bandeja; fora de foco
  é você quem liga. Configurações existentes mantêm as escolhas delas.
- Depois do atraso de segundo plano numa situação selecionada, cada processo do Spotify tem a
  memória solta uma vez e aí recebe um limite. Isso acontece mesmo com memória livre de sobra
  no PC. Quando a memória livre aperta, valem os limites menores da coluna de escassez.
- Com o Spotify na sua frente, os limites são soltos e nenhum é aplicado. O mesmo acontece
  quando não dá pra saber o estado da janela, quando você seleciona **Desativado** e na partida,
  pra qualquer coisa que uma execução anterior deixou pra trás.
- Processo tocando áudio recebe o limite de áudio — 46 MB, ou 36 MB com memória escassa —,
  seja qual for o tipo dele. Nenhum limite automático passa de 46 MB.
- Seus limites próprios vão de 4 a 256 MB, por tipo de processo ou por tag (como `#7` ou
  `network`). Limite por tag vence o por tipo, e os dois vencem os automáticos. Eles só definem
  o valor usado numa situação de segundo plano selecionada. Limpar o limite de uma tag volta pro
  limite do tipo, ou pro automático se não houver um.
- **Liberar memória agora**, no menu de um processo, solta a memória daquele processo uma vez.
  Não define limite e não precisa de situação de segundo plano.

Limites automáticos:

| Tipo de processo | Normal | Memória escassa |
| --- | ---: | ---: |
| Main, Renderer | 32 MB | 8 MB |
| GPU | 16 MB | 8 MB |
| Utility | 12 MB | 4 MB |
| Helper | 8 MB | 4 MB |
| Crashpad | 4 MB | 4 MB |
| Áudio | 46 MB | 36 MB |

Helper e Crashpad são os processinhos de segundo plano do Spotify; você vê esses nomes na lista
de processos do painel.

## Segurança

- Antes de mudar ou soltar um limite, o programa confere se o processo ainda é o mesmo que ele
  registrou, então um ID de processo reaproveitado nunca é tocado.
- Todo limite é escrito num arquivo de recuperação antes de ser aplicado. Soltar devolve o
  processo ao padrão do Windows. Se soltar falhar, o registro de recuperação fica, ele tenta de
  novo e pode bloquear atualização ou desinstalação em vez de deixar um limite pra trás.
- Se não der pra listar os processos do Spotify por completo, nenhum limite novo é aplicado até
  uma listagem limpa funcionar, e limites existentes não são soltos no chute.
- A conexão do painel só escuta neste PC (`127.0.0.1`), exige o segredo criado na sua
  instalação e confere se os pedidos vêm mesmo do Spotify.
- O painel nunca baixa nem roda o programa sozinho; ele só conversa com ele localmente. A tela
  de atualização mostra o link do instalador do seu PC pra você rodar.
- A configuração é por usuário: sem direitos de administrador e sem desligar ferramentas de
  segurança do Windows.
- Os logs ficam em `%LOCALAPPDATA%\MemorySentryForSpicetify\logs`, que a desinstalação mantém.

Selecionar **Desativado** para limites novos e continua tentando qualquer liberação que não
terminou.

## Instalador e assinatura

O instalador é um MSI WiX v5 por usuário. Atualizações substituem a versão anterior, Reparar
restaura os arquivos que vêm no instalador e nenhum dos dois precisa de administrador.

A release atual não é assinada e pode mostrar avisos do SmartScreen ou do antivírus. Confira a
origem do download em vez de desligar ferramentas de segurança.

## Estado do projeto

O projeto ainda está em testes. Relatos de quem roda em PCs Windows de verdade é o que leva ele
a uma versão estável: música tocando sem interrupção, voltar pra frente, recuperação na
partida, atualizar e desinstalar no Windows 10 e 11 com Spotify e Spicetify instalados.
Relatos de PCs ARM64 são especialmente bem-vindos.
