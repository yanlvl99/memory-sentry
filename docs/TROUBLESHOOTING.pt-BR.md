# Solução de problemas

English: [TROUBLESHOOTING.md](TROUBLESHOOTING.md)

O Memory Sentry funciona no Windows 10 e no Windows 11 desktop, x64 ou ARM64.

## O painel diz que o Memory Sentry não está rodando

Siga primeiro os passos daquela tela. Se em vez disso ela disser que as versões não combinam, o
painel e o programa de memória vieram de releases diferentes — rode o MSI mais recente pra
instalar os dois juntos.

A única instalação suportada é o MSI das
[releases do GitHub](https://github.com/yanlvl99/memory-sentry/releases). Não tem versão
portátil nem separada.

Pra ver por que ele não iniciou, abra o PowerShell e rode:

```powershell
& "$env:LOCALAPPDATA\Programs\MemorySentryForSpicetify\MemorySentry.exe" --launch
Get-Content "$env:LOCALAPPDATA\MemorySentryForSpicetify\logs\startup.log" -Tail 40
```

O primeiro comando mostra o erro se ele não conseguir iniciar; o segundo mostra o log de
partida, se um foi criado.

- Se o próprio `MemorySentry.exe` sumiu, rode o MSI de novo e escolha Reparar.
- Pra eventos depois da partida, veja o `helper.log` na mesma pasta `logs`.
- "Could not bind local API on 127.0.0.1:38472" quer dizer que outro programa já está escutando
  nessa porta.
- "Invalid local token" quer dizer que o painel e o programa foram configurados com segredos
  diferentes. Rode o MSI de novo pra configurar os dois juntos.

Os logs ficam no seu PC; eles não são enviados pra lugar nenhum.

## Desinstalar com o Spotify aberto

Pode, sem problema — não precisa fechar o Spotify antes.

Desinstalar solta os limites, tira a entrada de iniciar ao entrar no Windows, desregistra do
Spicetify e roda `spicetify apply`, que pode atualizar o Spotify. Se não der pra confirmar que
os limites foram soltos, a desinstalação para e mantém os arquivos de recuperação em vez de
apagar eles.

## Duas entradas do Memory Sentry em Programas e Recursos

Uma instalação atual é uma entrada só, por usuário. Uma segunda entrada fixa `1.0.0.0` é resto
de uma versão pré-release instalada antes de existir o MSI por usuário, num lugar da máquina
inteira que o instalador atual não alcança. Ela aponta pra um produto que não está mais
registrado, então a linha não faz nada. Deixar ela lá não faz mal; o único `MemorySentry.exe`
deve estar em `%LOCALAPPDATA%\Programs\MemorySentryForSpicetify`.

Pra remover a linha morta (opcional, e só em máquinas que tiveram aquela versão antiga), rode o
PowerShell como administrador:

```powershell
reg.exe delete "HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\{11504C42-5CF2-4B7F-B357-1562AFBD1561}" /f
```

## O Spotify reinicia durante a configuração

Isso é esperado. A configuração não precisa que você feche o Spotify na mão; o
`spicetify apply` pode reiniciar ele sozinho.

## A configuração diz que não achou o Spicetify

O Memory Sentry nunca baixa o Spicetify por você. Instale o
[Spicetify CLI](https://spicetify.app/) pro mesmo usuário do Windows que usa o Spotify e rode a
configuração de novo.

## O Spotify demora pra responder quando volta

Um pouco de atraso é o custo: as páginas que foram tiradas da RAM voltam quando o Spotify
retoma.

Em PCs mais fracos, a janela pode ficar preta por um instante enquanto a interface volta. **Só
isso não quer dizer que o Spotify recarregou ou perdeu seu lugar** — confira se a página e o
estado voltaram como estavam. A entrada pode levar alguns segundos.

Tela preta que não sai, estado perdido, travamento, música interrompida ou atraso muito longo
não é normal. Coloque o Memory Sentry em **Desativado** pra parar todos os limites e, se
continuar, relate com seus logs e mais ou menos quanto tempo levou até responder de novo.

O número **Tempo para liberar limites** em Detalhes mede só soltar os limites, não quando o
Spotify aceita entrada de novo.

## A memória em uso caiu, mas o tamanho de commit não

Isso é esperado. O Memory Sentry limita a memória que cada processo do Spotify mantém na RAM
(o working set dele). Ele não libera a memória comprometida do Spotify, então a coluna
**Tamanho de commit** do Gerenciador de Tarefas pode ficar igual enquanto **Memória** cai.

Páginas tiradas da RAM podem ficar em cache nela e voltar rápido. Se as falhas de página
graves, a atividade do arquivo de paginação ou o atraso pra voltar dispararem num PC com pouca
memória, os limites podem estar agressivos demais pra essa máquina: coloque o Memory Sentry em
**Desativado** e inclua as medições num relato.

## A desinstalação para porque a recuperação falhou

Isso é uma parada de segurança de propósito, pra limites não ficarem aplicados sem registro
deles. Tente de novo depois de ler o erro. Se o programa sumiu mas os registros de recuperação
ficaram, reinstale a mesma release pra ele conseguir ler os registros e restaurar.

Não apague `working-set-backup.tsv`, `working-set-backup.previous` nem o antigo
`working-set-backup.json` na mão.

## Aviso do SmartScreen ou do antivírus

Um programa novo e sem assinatura pode disparar um aviso mesmo com o código aberto. Confira se
o download veio do repositório oficial. Nunca desative o Defender ou o SmartScreen pra instalar.

Se você acha que é falso positivo, abra uma issue normal com o nome do antivírus, o nome exato
da detecção e sua versão do Memory Sentry (veja [SECURITY.pt-BR.md](../SECURITY.pt-BR.md)).

## Logs

Os logs ficam em `%LOCALAPPDATA%\MemorySentryForSpicetify\logs` e continuam lá depois de
desinstalar. Eles não são enviados pra lugar nenhum. Confira se não tem caminhos pessoais de
arquivo neles antes de anexar numa issue pública.
