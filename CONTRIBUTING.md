# Contribuir com o Walden

Queremos que uma pessoa consiga abrir o navegador, encontrar uma aba e continuar o que estava fazendo, mesmo em uma máquina com pouca memória. Uma mudança precisa preservar a clareza da interface, os dados do usuário e a capacidade de resposta.

**Encontrou uma falha de segurança?** Use o [relato privado](https://github.com/HeversonSilva-gif/walden-browser/security/advisories/new). Siga [SECURITY.md](SECURITY.md) e evite publicar detalhes em uma issue ou em um pull request.

## Antes de começar

1. Confira o [roteiro](docs/ROTEIRO.md) e as [issues abertas](https://github.com/HeversonSilva-gif/walden-browser/issues). Se alguém já estiver trabalhando no problema, combine o escopo na própria discussão.
2. Correções pequenas, testes e documentação podem vir direto em um pull request. Para um recurso novo, mudança visual ampla, dependência, alteração de formato ou de permissão, **aguarde o aceite do mantenedor na proposta**. Descreva o problema, quem ele afeta e como vamos verificar a solução.
3. Crie um fork e um ramo com um objetivo. Siga o [guia de desenvolvimento](docs/DESENVOLVIMENTO.md). Não misture uma correção com formatação geral, mudanças de arquitetura ou atualizações de dependências sem relação.

## O que a revisão exige

| Área alterada | Evidência para revisar |
| --- | --- |
| Correção | Passos reproduzíveis, resultado esperado e teste de regressão. Quando a automação for inviável, inclua a verificação manual. |
| Interface | Antes e depois com dados fictícios, barra compacta e expandida, janela estreita e escala de tela. Verifique teclado, foco visível, contraste, acentos, textos longos e modo apresentação. |
| Desempenho | Compare a base e a mudança na mesma máquina e com a mesma carga. Informe versões, rodadas e variação. Inclua o custo em RAM privada, CPU e tempo da operação afetada. Use o [protocolo](bench/README.md). |
| Núcleo e motor | Mantenha as regras de abas, PiP e permissões em [Blood](core) e confira a interface C em [model.rs](src/model.rs). Alterações do Servo devem ser reproduzíveis por [motor.py](scripts/motor.py). |
| Perfil, rede, IA e atualização | Descreva quais dados entram e saem, permissões, recusas e recuperação. Teste em pasta descartável. Preserve os formatos consumidos pelas versões em uso ou forneça uma migração testada. |
| Dependências e recursos visuais | Explique a necessidade, origem, licença, impacto no pacote e forma de atualização. Registre os avisos em [TERCEIROS.md](TERCEIROS.md). |

Uma otimização que perde dados, desativa proteção ou prejudica uma tarefa comum fica bloqueada. Se o resultado piorar de forma repetível além da variação observada, explique o custo e discuta a decisão antes da integração. Não use uma rodada isolada para anunciar um ganho.

## Antes de pedir revisão

Execute os testes das áreas afetadas. Para mudanças no aplicativo, a sequência de referência é

```powershell
.\scripts\compilar.ps1 -Release -Testes
cargo fmt --package walden --check
cargo fmt --manifest-path updater\Cargo.toml --check
python -B -m unittest discover -s bench -p "test_*.py"
python -B -m unittest discover -s scripts -p "test_*.py"
```

Use `-Rede` para incluir HTTPS em `example.org`. Reserve `-Carga` para uma máquina com memória disponível para 25 vídeos. Faça medições separadas da compilação. Para testar o [atualizador](ATUALIZACOES.md), use apenas chaves de teste descartáveis e respostas simuladas.

Revise o que sairá da sua máquina, incluindo os metadados de imagens e de commits.

```powershell
git diff --cached --check
git diff --cached --stat
python -B scripts\revisar.py --indice
```

- O verificador cobre padrões conhecidos. Leia o diff. Exclua perfis, histórico, logs pessoais, tokens, chaves privadas, credenciais, binários gerados e ferramentas locais.
- Descreva o que testou, o que ficou sem testar e como desfazer a mudança. Não marque uma verificação que você não executou.
- Você responde pelo código que envia, inclusive pelo que usou de IA. Leia, entenda, teste e confirme a origem do material. Não envie dados privados a serviços externos.
- O código próprio usa a [MPL-2.0](LICENSE). Envie apenas material que você tenha o direito de compartilhar e preserve os avisos de terceiros.

## Fluxo de pull request

Toda mudança de código abre um pull request. Nada entra direto em `main`. O merge é do Heverson.

Quem constrói a mudança não revisa o próprio trabalho. Outra pessoa ou outro agente faz a revisão, no máximo duas rodadas. A revisão só bloqueia com uma reprodução.

O pull request fica pronto para revisão depois que as checagens que aquela máquina consegue executar tiverem passado. O que a máquina não conseguiu executar fica escrito, com as limitações.

Vários pull requests podem seguir em paralelo. Cada um entra por conta própria, depois da própria revisão.

Regras mecânicas ficam em testes e na integração contínua. A prosa sozinha não as substitui.

Uma mudança de código preserva as metas do produto: velocidade, pouco uso de recursos, pelo menos 60% do código de produção próprio em Blood, e segurança antes do uso diário. O Heverson se distrai na internet, então isolamento, permissão e certificado vêm antes desse uso.

## Como uma contribuição entra na main

Pull requests de colaboradores precisam da aprovação do [responsável pelo código](.github/CODEOWNERS). Mudanças de código após a aprovação exigem nova revisão. Resolva as conversas pendentes e explique como tratou os comentários. Uma aprovação de proposta permite trabalhar na ideia. A decisão de incorporar o código vem depois dos testes e da revisão.

O proprietário mantém acesso direto para manutenção. Apenas o mantenedor prepara distribuições oficiais. A integração na `main` não publica uma versão.

## Convivência e moderação

Discuta o comportamento do produto e mostre exemplos. Respeite quem está aprendendo. Não publique dados de terceiros, ataques pessoais, assédio, discriminação, spam ou material sem autorização.

O mantenedor pode pedir ajustes, fechar duplicatas e propostas fora do escopo, encerrar envios em massa sem revisão e restringir interações abusivas. Se uma contribuição for encerrada, apresente novas evidências no mesmo tópico ou indique a discussão anterior ao propor outra solução.
