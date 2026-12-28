# Walden Névoa em comparação com Zen, Firefox, Brave e Chrome

> **Arquivo da versão 0.1.0 alpha.** Os comandos e resultados abaixo correspondem à primeira versão. Consulte [a versão atual](COMPARATIVO.md) para o protocolo atualizado.

**28 de dezembro de 2026 · Windows 11 Pro x64.** [Abrir o painel interativo](resultados/Comparativo.html) · [Reproduzir o ensaio](bench/README.md) · [Ver os testes do Walden](VALIDACAO-0.1.0.md)

O Walden foi o que menos usou RAM privada com uma página e com um vídeo. Com cinco páginas, o Chrome usou 9,58 MiB a menos. Uma aba abriu em **572 ms** no Walden, atrás de Chrome e Brave e à frente de Zen e Firefox. O ponto mais fraco foi a tarefa que combina JavaScript e recálculo da página. O Walden levou quase três vezes o tempo do Zen.

## Velocidade

Medianas de cinco aberturas por navegador e cenário na bateria com controle de CPU durante a inicialização. Valores em milissegundos. A abertura vai da criação do processo até o sinal de carga da página com layout calculado. Com cinco abas, o relógio para quando a última responde.

| Navegador | Uma aba | Cinco abas | JavaScript e layout | CPU acumulada até carregar uma aba |
| --- | ---: | ---: | ---: | ---: |
| Walden | 572 | 743 | 157,9 | 1.297 |
| Zen | 979 | 6.646¹ | **54,0** | 2.188 |
| Firefox | 1.294 | 2.170 | 106,0 | 4.297 |
| Brave | 381 | **487** | 76,4 | 1.313 |
| Chrome | **317** | 1.249 | 69,4 | **1.250** |

O tempo acumulado de CPU soma o trabalho nos núcleos da máquina. Pode superar o tempo de relógio. A tarefa de JavaScript começa após a carga de uma página. São 20 ciclos de ordenação de 3.600 números, reconstrução de 192 itens e leitura da geometria. Os cinco navegadores chegaram ao mesmo resultado numérico e à mesma altura acumulada.

¹ **O valor de cinco abas do Zen é particularmente instável.** As cinco observações selecionadas foram 1.051, 6.646, 12.885, 8.996 e 1.053 ms. Na bateria de recursos, a mediana foi de 1.481 ms. Não é possível atribuir esses picos ao navegador com este ensaio. Também houve uma abertura do Chrome de 20.463 ms com uma aba e outra de 295 ms. Ambas entram na amostra.

### Quanto o filtro de CPU mudou o resultado

Recalculei a mediana usando a primeira tentativa completa de cada rodada, inclusive quando a atividade externa ultrapassou o limite. Isso dá o mesmo peso a cada rodada. É uma segunda leitura dos mesmos registros. Em **Abertura** no painel, marque a opção de primeira tentativa para conferir cada valor.

| Navegador | Uma aba com filtro | Uma aba na primeira tentativa | Cinco abas com filtro | Cinco abas na primeira tentativa |
| --- | ---: | ---: | ---: | ---: |
| Walden | 572 | 633 | 743 | 754 |
| Zen | 979 | 979 | 6.646 | 1.419 |
| Firefox | 1.294 | 1.253 | 2.170 | 1.624 |
| Brave | 381 | 381 | 487 | 519 |
| Chrome | 317 | 340 | 1.249 | 1.435 |

O Walden ficou em terceiro lugar com uma aba e em segundo com cinco nas duas leituras da bateria de abertura. Há interferência possível de armazenamento, caches e outros programas. Os resultados não permitem prever a velocidade em sites específicos.

## RAM e CPU

Medianas de cinco execuções da bateria de recursos. A RAM abaixo é a memória privada residente da árvore de processos em MiB. A CPU é a fração da capacidade da máquina inteira. Uma e cinco abas representam páginas em repouso. O vídeo é um WebM VP9 local de 800 × 450 a 24 quadros por segundo, sem áudio.

| Navegador | RAM · 1 aba | RAM · 5 abas | RAM · vídeo | CPU · 1 aba | CPU · 5 abas | CPU · vídeo |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Walden | **121,49** | 194,46 | **107,72** | **0,00%** | **0,00%** | 1,46% |
| Zen | 397,73 | 433,75 | 388,44 | 0,13% | 0,21% | 1,38% |
| Firefox | 430,20 | 467,58 | 431,34 | 0,57% | 0,60% | 1,43% |
| Brave | 193,89 | 215,73 | 171,64 | 0,68% | 0,18% | 1,15% |
| Chrome | 160,41 | **184,88** | 144,24 | 0,23% | 0,50% | **1,12%** |

- Com uma aba, o Walden usou 24,3% menos RAM privada que o Chrome e 69,5% menos que o Zen. Com cinco, usou 5,2% mais que o Chrome e 55,2% menos que o Zen.
- Em cinco abas, o compromisso privado do Walden foi de 553,81 MiB e o do Chrome de 343,08 MiB. Essa medida inclui memória comprometida que pode estar fora da RAM física. A vantagem de RAM residente em alguns cenários não se estende a todas as métricas.
- Em vídeo, o Walden usou 0,34 ponto percentual de CPU a mais que o Chrome. Houve variação entre rodadas e os intervalos se sobrepõem. Valores de 0,00% em repouso refletem a resolução de uma amostra curta.
- O teste verifica o avanço do vídeo. Não mede quadros descartados, qualidade, energia ou transmissões pela internet. A prova com 25 janelas nativas de Picture-in-Picture é [separada](VALIDACAO-0.1.0.md) e exclusiva do Walden.

## Condições e limitações

O PC usava Ryzen 5 5600X com 12 processadores lógicos, 16 GB de RAM e GeForce GTX 750 Ti de 2 GB. Foram testados Walden 0.1.0 alpha com Servo 0.9.0, Zen 1.28b, Firefox 162.0.2, Brave 1.101.68 (versão de arquivo 159.1.101.68) e Chrome 159.0.8154.113. Os hashes do executável e da DLL Blood medidos coincidem com os do pacote portátil.

Os programas rodaram um por vez, em uma área de trabalho separada, com perfis dedicados aquecidos, ordem alternada e arquivos locais idênticos. Não foi feita limpeza de cache do Windows. A janela principal foi ajustada para 1.240 × 800 antes da leitura de recursos. Essa medição de abertura inclui inicialização e carga local. Não mede a primeira pintura visível. As opções de lançamento e a forma de abrir as abas do Zen estão descritas no [protocolo](bench/README.md).

- **Recursos.** De 153 tentativas, 75 passaram e 78 excederam o limite de 35% de CPU externa durante os cinco segundos de coleta. São 11 leituras de memória por tentativa, após 2,8 segundos de estabilização.
- **Abertura.** De 123 tentativas, 50 passaram e 73 excederam 25% de CPU externa durante a abertura ou até o fim da tarefa. Foram necessárias 34 tentativas para obter as cinco observações do Zen com cinco abas. Os controles não eliminam picos de espera por disco ou outros serviços.
- **Processos.** O Walden usa um único processo e oferece menos recursos e isolamento que os navegadores maduros. O ganho de RAM vem acompanhado dessa limitação. Não utilize esta versão para senhas ou contas sensíveis. Nos demais navegadores, as medianas variaram de 7 a 14 processos conforme o cenário.
- **Janelas.** No momento da carga com cinco abas, o Servo informou os cinco documentos como visíveis à API da página, e os outros motores informaram apenas um. A interface exibia uma aba por vez. O Brave manteve uma janela auxiliar de 411 × 318 pixels. Em 13 das 125 tentativas aceitas, o grupo de processos precisou ser encerrado depois da coleta, 11 no Brave, uma no Chrome e uma no Walden.

## Próximas prioridades técnicas

1. Medir separadamente ordenação, criação de elementos, estilos e layout antes de otimizar o gargalo de JavaScript.
2. Conferir a visibilidade das abas em segundo plano no Servo e o crescimento de memória por aba. Repetir com sessões mais longas e conteúdo dinâmico.
3. Medir decodificação, uso de GPU e quadros descartados no vídeo. A baixa RAM sozinha não indica reprodução eficiente.
4. Repetir a comparação com isolamento de conteúdo e proteção ampliada antes de fazer alegações de desempenho para uma versão de uso diário.

## Arquivos para conferência

[Resumo de recursos](resultados/resumo.csv) · [Resumo de abertura](resultados/resumo-abertura.csv) · [Efeito do filtro](resultados/sensibilidade.csv) · [Tentativas de recursos](resultados/medicoes.csv) · [Tentativas de abertura](resultados/abertura.csv)

Os arquivos [medicoes.jsonl](resultados/medicoes.jsonl) e [abertura.jsonl](resultados/abertura.jsonl) preservam as leituras, as tentativas recusadas e os indicadores de encerramento. O relatório pode ser reconstruído localmente com o [código do ensaio](bench/README.md).
