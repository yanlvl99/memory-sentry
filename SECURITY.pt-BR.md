# Política de segurança

English: [SECURITY.md](SECURITY.md)

## Relatar uma vulnerabilidade

Não publique detalhes de exploração de um problema ativo antes de quem mantém o projeto ter
chance de investigar. Relate vulnerabilidades em privado pelo relato privado de
vulnerabilidades do GitHub:
[Relatar uma vulnerabilidade](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

Pra todo o resto, use as [issues do GitHub](https://github.com/yanlvl99/memory-sentry/issues).
Num relato de bug, cole os detalhes copiados do painel (**Copiar detalhes** e **Copiar
versões** pro bloco de versões). Eles não têm segredo, caminhos de arquivo, IDs de processo,
nomes de música nem texto cru de erro. As cópias do modo Debug em Detalhes (**Copiar JSON de
status**, **Copiar log de atividade**) são cruas, com IDs de processo. Confira essas, e qualquer
arquivo de log, você mesmo antes de anexar numa issue pública.

## Falso positivo de antivírus

Uma detecção falso positivo não é vulnerabilidade e não precisa de relato privado. Abra uma
[issue](https://github.com/yanlvl99/memory-sentry/issues) normal com o nome do antivírus, o nome
exato da detecção e sua versão do Memory Sentry. Não desative seu antivírus nem o SmartScreen
pra instalar.

## Desenho de segurança

- Roda sem direitos de administrador.
- A conexão do painel só escuta neste PC, exige o segredo criado na sua instalação e só aceita
  pedidos vindos do Spotify.
- Confere se um processo ainda é o mesmo antes de mudar ou soltar o limite dele.
- Registra cada limite antes de ele valer, então o desligamento e a próxima partida conseguem
  soltar ele de volta ao padrão do Windows.
- Só limita processos do Spotify; veja
  [quando os limites valem](docs/SERVER.pt-BR.md#quando-os-limites-valem).
- Não envia dado de uso pra lugar nenhum.
- Não desativa antivírus, SmartScreen, Firewall do Windows nem controles de política de
  execução.

## Confiança nas releases

As releases hoje não são assinadas: ainda não tem assinatura de código nem atestado de origem,
então o Windows pode mostrar avisos do SmartScreen. Baixe só da página oficial de releases do
GitHub. Só a release mais recente tem suporte; relate problemas nela, não em versões antigas.
