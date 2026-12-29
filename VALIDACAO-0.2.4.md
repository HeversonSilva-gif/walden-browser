# Validação do Walden 0.2.4 alpha

Este registro descreve a [revisão da 0.2.4](https://github.com/HeversonSilva-gif/walden-browser/tree/c9e1592a434d1c3b4f58853df49e0efcfafc89a7). Veja também a [validação atual](VALIDACAO.md).

A versão foi compilada em modo otimizado para Windows x64. Os testes usam perfis descartáveis, documentos de teste e os dois clipes locais do projeto. Os [resultados da versão 0.1.0](VALIDACAO-0.1.0.md) ficam separados porque aquela versão executava o conteúdo no processo da interface.

## Testes automatizados

| Componente | Casos aprovados | O que foi conferido |
| --- | ---: | --- |
| Blood | 13 | Abas, limite de PiP, espaços, leitura de uma seleção, visibilidade, ritmo de desenho e intervalo de atualização. |
| Aplicativo Rust | 27 | Integração com a DLL Blood, entrada de texto e cliques em egui, notas, permissões, filtro de rede, compatibilidade do perfil, DPAPI, agente local, leituras de RAM e CPU do aplicativo e do computador, e painel de atualização. |
| Quadros de vídeo | 2 | Fila limitada a um envio por vez, entrega do último quadro após uma pausa e descarte de respostas relativas a imagens substituídas. |
| Canais do Windows | 2 | Fechamento com leituras pendentes e liberação das imagens e dos canais de resposta. |
| Armazenamento | 1 | Versão do SQLite incorporado, confirmação de uma gravação e cancelamento da operação seguinte. |
| Atualizador Rust | 13 | Canal, assinatura, expiração, arquivos alterados, tamanho e origem, concorrência e recuperação. As respostas de rede são simuladas nesses casos. |
| Medições Python | 26 | Grupos de processos e GPU, intervalos de mídia, páginas de teste, pausa com tela desligada, descarte de amostras interrompidas e reconstrução do relatório. |
| Privacidade Python | 6 | Caminhos pessoais em JSON e UTF-16, arquivos locais, alertas sem o conteúdo do segredo, tabelas do motor, identidade da DLL do GIO e leitura dos objetos que realmente entrarão no commit. |
| Portátil Python | 3 | Integridade dos arquivos, recusa de itens extras, ausência de datas locais e proteção contra sobrescrita do ZIP. |

O ensaio de Blood foi executado com motor nativo, otimização e cache de resultados desativado. A verificação de tipos e o lint passaram. Em Rust, o código de terceiros do Servo emite avisos durante a compilação.

## Dependências

A verificação local de 28 de dezembro de 2026 usou cargo-audit 0.23.0 e a [base RustSec dessa data](https://github.com/RustSec/advisory-db/tree/488409539a41dad06af92ce9b896740d80d25e19) para Windows x64. Nenhum aviso de vulnerabilidade correspondeu às versões resolvidas no arquivo principal do Cargo, com 893 entradas, ou no do atualizador, com 104. O relatório principal apontou nove avisos de falta de manutenção para `bincode`, `chrono`, `paste`, `ttf-parser` e cinco componentes `unic`. O do atualizador ficou sem avisos.

A [correção do SQLite](SECURITY.md#correção-de-dependência-na-024) cobre o cache e o armazenamento do motor. O [teste de armazenamento](tests/storage.rs) confirmou SQLite 3.54.1 em execução e recuperou o valor gravado depois de cancelar a exclusão. A análise de dependências conhece apenas os avisos cadastrados e não cobre todo o código nativo distribuído. Veja [como repetir a verificação](docs/DESENVOLVIMENTO.md#verificar-dependências).

## Encerramento dos processos

Na preparação da versão, um processo de conteúdo falhou ao encerrar canais de comunicação durante a troca de sessão. O processo principal continuou respondendo. O [teste isolado](tests/ipc_windows.rs) reproduziu o erro com a versão original da biblioteca. Com o [ajuste local](scripts/motor.py), 25 execuções do mesmo teste completaram os 400 encerramentos de conjuntos de canais, sem falha.

No ensaio de 256 mensagens, cada envio transporta 64 KiB de dados sintéticos e um canal de resposta. Antes da correção, o processo ficou com 512 identificadores adicionais e 16 MiB de memória compartilhada comprometida. Depois da correção, os dois contadores terminaram nos valores iniciais. A série de 25 execuções consecutivas com o binário de testes da 0.2.4 totalizou 6.400 mensagens medidas e terminou sem aumento em nenhum dos contadores. O caso cobre a entrega a um canal do próprio processo. A prova com o navegador usa processos separados.

O [verificador nativo](bench/check_native.py) também passou a procurar mensagens de pânico na saída dos processos filhos. Um término normal do iniciador por si só não garante a aprovação do teste.

## Ensaio nativo

Em 28 de dezembro de 2026, no Windows 11 x64, o executável otimizado com as bibliotecas do portátil concluiu `--check --network` e encerrou normalmente. A verificação externa identificou processos de conteúdo com as três políticas de mitigação ativas. O teste conferiu os seguintes comportamentos.

- A primeira página de demonstração abriu uma janela flutuante. O teste redimensionou a janela para 512 × 288, abriu outra em paralelo e devolveu o segundo vídeo à aba.
- O comando `Shift+Esc` abriu o painel com leituras válidas do Walden e do computador. O teste de interface em janela estreita abriu e recolheu a seção de uso do computador. A repetição da tecla manteve o painel aberto e `Esc` fechou o painel. Em apresentação, o mesmo atalho não expôs títulos nem saiu da apresentação. O ensaio invoca o tratamento de teclas do aplicativo diretamente.
- A nota do vídeo de Saturno guardou o ponto de **2,03 s**. Ao retomar, o relógio do vídeo respondeu **2,03 s**. A [captura das notas](https://github.com/HeversonSilva-gif/walden-browser/blob/c9e1592a434d1c3b4f58853df49e0efcfafc89a7/docs/interface/notas.png) foi obtida nesse ensaio.
- Com o clipe de órbita pausado na janela flutuante, o teste pediu o instante de 1 segundo e depois o de 8 segundos. Conferiu os dois relógios e comparou os pixels da região central. A imagem mudou sem retomar a reprodução.
- A sessão reabriu as páginas na ordem correta. Somente a selecionada carregou imediatamente. O programa leu uma seleção autorizada uma vez e descartou o texto no modo apresentação.
- A página HTTPS de `example.org` informou o título esperado. O escudo bloqueou um anúncio sintético ao carregar a página e outro pedido feito depois. O painel apresentou a mesma contagem do motor nas duas etapas. Após a exceção por site, o recurso carregou e ambos voltaram a zero.
- O teste enviou cinco endereços ao mesmo método que trata os argumentos da linha de comando. A interface abriu as cinco abas na ordem esperada. A suspensão removeu as quatro páginas de fundo, preservou a selecionada e recarregou somente a página solicitada ao voltar.

A seleção do item de PiP no menu de contexto é feita por código após localizar o elemento sob o ponto do clique. O teste cria janelas reais, ocultas. A escolha manual do menu e o arraste físico das bordas não fazem parte da automação.

## Suspensão de abas

Nos cinco ensaios após extrair o ZIP, o Walden abriu cinco páginas de teste da mesma origem, suspendeu quatro e retomou uma delas. A página ativa permaneceu carregada. Ao voltar para a primeira aba, o teste conferiu o endereço, o título definido pelo JavaScript e a chegada de um quadro. As outras três abas permaneceram em espera.

| Etapa | Mediana de RAM privada | Mínimo a máximo | Mediana de processos |
| --- | ---: | ---: | ---: |
| Cinco páginas carregadas | 244 MiB | 242 a 245 MiB | 7 |
| Quatro suspensas | 112 MiB | 108 a 113 MiB | 2 |
| Uma das quatro reaberta | 131 MiB | 126 a 135 MiB | 3 |

A redução mediana por rodada foi de **132 MiB**. As leituras vêm do mesmo medidor do painel **Recursos**, três segundos após cada etapa, sem incluir o iniciador. Cada ensaio começa com os testes de mídia e navegação. Um processo anterior ainda pode estar encerrando quando a primeira leitura é feita. Os dados mostram a mudança no conjunto do aplicativo, sem atribuir um custo fixo a cada aba.

Essas páginas têm pouco conteúdo. A suspensão fecha a página e perde alterações não enviadas. [Salve o trabalho antes de suspender](docs/GUIA.md#quando-o-computador-ficar-lento).

[Cinco leituras por etapa](resultados/0.2.4/suspensao.jsonl) · [Como repetir](bench/README.md#ensaios-adicionais-da-versão-02)

## Reprodução simultânea

No executável de desenvolvimento, as etapas de 1, 4, 8, 12, 16 e 25 janelas passaram com 12 segundos de observação em cada etapa. Depois da extração do ZIP, o portátil passou por mais cinco ensaios com HTTPS e pelos testes de 30 segundos abaixo. Cada linha representa uma execução independente. As páginas alternam os dois clipes locais em VP9, 800 × 450, 24 quadros por segundo e sem som.

| Janelas PiP | RAM privada | Memória privada comprometida | CPU | GPU 3D | Menor número de redesenhos por janela |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 122 MiB | 361 MiB | 1,46% | 3,05% | 742 |
| 4 | 282 MiB | 831 MiB | 7,00% | 12,64% | 725 |
| 25 | 1.558 MiB | 3.892 MiB | 34,52% | 34,31% | 224 |

A RAM e o comprometimento são medianas de cerca de 26 segundos, com o iniciador e os processos de conteúdo incluídos. A CPU é a média da fração da máquina usada pelo grupo nesse intervalo. A GPU mostra a mediana do motor 3D mais ocupado. O contador de decodificação de vídeo da GPU teve mediana zero nos três casos. A memória comprometida indica o volume de alocações privadas que o Windows precisa sustentar com RAM ou arquivo de paginação. As duas colunas de memória se sobrepõem.

Todos os 25 relógios avançaram entre **1,85 e 2,53 s** nos dois segundos finais. O painel mostrou 26 processos e 1.537 MiB na conferência pontual. A ferramenta externa mediu 27 processos e 1.543 MiB pouco depois, incluindo o iniciador. Durante a observação, a soma das leituras de memória compartilhada por processo variou −4,33 MiB entre as medianas do primeiro e do último segundo. Esse indicador pode contar uma mesma região mais de uma vez.

A janela menos redesenhada no teste de 25 vídeos recebeu, em média, 7,5 redesenhos por segundo. **Não há garantia de 24 quadros por segundo em todas as janelas.** A contagem inclui o trabalho de desenho e não identifica quadros únicos entregues ao monitor. O ensaio usou janelas ocultas, clipes pequenos e nenhum serviço de transmissão, DRM ou chamada de vídeo. Para um PC com pouca folga, comece com uma janela e acompanhe o painel de recursos.

[Leituras do portátil](resultados/0.2.4/pip.jsonl) · [Como repetir o teste](bench/README.md#ensaios-adicionais-da-versão-02)

## Atualização e recuperação

O ZIP local foi aberto e extraído em uma pasta vazia. A árvore extraída tem os mesmos **307 arquivos** e hashes do portátil de origem. O inventário assinado da versão cobre **300 arquivos**. O aplicativo principal, as bibliotecas e os avisos ficam dentro dessa pasta versionada. Os demais arquivos incluem o iniciador, a configuração do canal, a documentação da primeira instalação e o manifesto-base.

- O iniciador de uma cópia temporária do Walden 0.2.3 verificou o pacote assinado 0.2.4 por meio do canal de pasta local. O teste conferiu a versão ativa, a marca de inicialização e a recuperação da 0.2.3 ao retirar o executável ativo somente da cópia descartável.
- O teste nativo do novo iniciador autenticou o manifesto do pacote, usou uma chave descartável para os estados simulados e ativou a 0.2.4 a partir de uma base de teste 0.0.0. Em seguida, uma candidata anunciava 0.2.5, mas executava a 0.2.4. A divergência impediu a ativação e uma segunda tentativa automática.
- No portátil 0.2.4, a alteração de um byte do arquivo de instruções da versão, mantendo o mesmo tamanho, impediu a abertura. Os testes Rust também cobriram alterações no executável e nas DLLs, inclusive com uma segunda cópia inválida como opção de recuperação.
- O teste do canal local reconheceu a pasta vazia e a própria versão. A configuração sem assinatura foi recusada. A primeira consulta automática ocorreu **30,4 s** após a abertura do perfil de teste. Ao reabrir, nenhuma outra consulta ocorreu nos 35 segundos observados. O intervalo de 12 horas foi verificado em testes de relógio do Blood.
- O canal configurado consultou a API pública do GitHub sem credenciais. A resposta foi de canal sem versão disponível. As transferências remotas com conteúdo usaram respostas simuladas. Nenhuma release foi publicada.

A atualização de conteúdo mantém o iniciador instalado. A verificação de integridade em cada abertura depende do iniciador. Para garantir que ele também está atualizado, use o **Walden.exe** da raiz do portátil 0.2.4. A soma SHA-256 do ZIP ajuda a detectar alterações. Esse arquivo ainda não possui uma assinatura de distribuição independente, e o executável não tem certificado Authenticode. Veja o [guia de distribuição](ATUALIZACOES.md).

## Onde o Walden gastou tempo

Os ensaios a seguir usam só o Walden 0.2.4. Eles dividem o trabalho em etapas e acrescentam instrumentação. Os números devem ser analisados separadamente da comparação entre navegadores.

### Criação e atualização da página

Em cinco execuções, a tarefa de 20 ciclos demorou de **140,51 a 176,00 ms**, com mediana de **157,31 ms**. Cada ciclo ordena 3.600 números, cria 192 itens, troca o conteúdo da página, muda a classe e consulta estilo e altura.

| Etapa | Mediana do tempo acumulado nos 20 ciclos |
| --- | ---: |
| Transformar e ordenar os números | 4,11 ms |
| Criar os elementos | 27,91 ms |
| Trocar o conteúdo da página | 8,93 ms |
| Trocar a classe e ler a cor calculada | 103,26 ms |
| Ler a altura | 11,61 ms |

A leitura do estilo correspondeu a **66,8%** do tempo total na mediana das proporções por execução. O motor pode adiar trabalho até uma leitura que precisa do resultado. O próximo passo é separar o custo da invalidação de estilos, do recálculo e do layout. As medianas das etapas são calculadas independentemente. [Dados de JavaScript e layout](resultados/0.2.4/script.jsonl)

### Abas em segundo plano

Em uma observação de 60 segundos, cada uma das cinco páginas solicitava animações e alterava um texto por temporizador. A aba visível relatou 2.030 chamadas de animação e 290 do temporizador. Cada aba oculta relatou zero chamadas de animação e 60 do temporizador. Ao minimizar por seis segundos, as cinco ficaram ocultas e a CPU do grupo passou de 1,245% para 0,174%. Ao restaurar, a página ativa retomou a animação. [Leituras de atividade](resultados/0.2.4/atividade.jsonl)

**Limitação desta versão.** A RAM privada passou de 232 para 329 MiB no primeiro minuto de atualizações contínuas. No ensaio curto de controle, com as animações e os avisos periódicos ao medidor desligados, atualizar um texto nas quatro abas ocultas ainda acrescentou 33 MiB em cerca de 22 segundos. Um ensaio de dez minutos mostrou crescimento persistente e precisou de encerramento pelo grupo de teste. Esse ensaio foi excluído dos resultados comparativos. O comportamento exige uma correção antes do uso prolongado.

### Reprodução e GPU

Em três execuções com um clipe VP9 local de 800 × 450, o GStreamer registrou o decodificador `vp9dec0`. A mediana de CPU do grupo foi **2,056%** com o diagnóstico ligado. A mediana das três leituras centrais do motor 3D foi **6,968%**. O contador de decodificação de vídeo por GPU teve mediana zero nas três execuções.

A saída `appsink` registrou respectivamente 205, 176 e 174 entregas, sem descartes nessa etapa. Esses registros não medem quantos quadros chegaram à tela. O ensaio com [até 25 janelas](VALIDACAO.md#reprodução-simultânea) mostra a diferença entre o avanço do relógio e o ritmo de desenho. [Leituras do vídeo](resultados/0.2.4/video.jsonl)

## Como repetir

Depois de [preparar o ambiente](docs/DESENVOLVIMENTO.md), use o PowerShell na raiz do projeto.

```powershell
.\scripts\compilar.ps1 -Release -Testes -Rede
cargo fmt --package walden --check
cargo fmt --manifest-path updater\Cargo.toml --check
python -B -m unittest discover -s bench -p "test_*.py"
python -B -m unittest discover -s scripts -p "test_*.py"
```

A opção `-Rede` acrescenta uma consulta HTTPS a `example.org`. Acrescente `-Carga` para testar até 25 janelas de vídeo se houver memória disponível. O comando acima usa o executável de desenvolvimento.

Para medir o pacote portátil, use as instruções de [empacotamento e ativação](ATUALIZACOES.md#empacotamento-local) e os [ensaios adicionais](bench/README.md#ensaios-adicionais-da-versão-02). O teste de ativação é separado da suíte padrão porque precisa de um arquivo de atualização já assinado.

## Limites

- O componente gráfico `surfman` avisou que o executável não declara preferência entre placa integrada e dedicada. A escolha em máquinas com duas GPUs e o consumo de bateria ainda precisam de verificação.
- Os testes de notas, sessões e vídeos não interagem com o perfil pessoal. As imagens de documentação são produzidas pelas superfícies do próprio aplicativo. No painel de notas, o teste reúne a janela da interface e o conteúdo desenhado pelo Servo nas mesmas coordenadas físicas.
- O teste do agente simula o protocolo do Ollama em loopback com dados fictícios. Não avalia a qualidade de um modelo.
- Os testes de bloqueio de anúncios cobrem regras específicas e exceções por site. A lista local é reduzida.
- As verificações de isolamento não são uma auditoria. Os processos de conteúdo ainda executam sob a conta do Windows. O gerenciamento de senhas permanece desativado. Consulte [Segurança](SECURITY.md).
