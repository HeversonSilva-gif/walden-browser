# Como repetir a comparação

Este ensaio usa o código do aplicativo que fica em `dist\Walden`. Ele não ativa um modo especial de desempenho. Os outros quatro navegadores não participam da execução nem da compilação do Walden.

## Antes de executar

Use Windows x64, Python 3.13 de 64 bits, tela com escala de 100% e os navegadores instalados em seus caminhos padrão. O código usa apenas a biblioteca padrão do Python e as APIs do Windows. O processo precisa conseguir criar uma área de trabalho de teste na sessão interativa. Execute com um usuário comum.

O arquivo [config.py](config.py) procura Zen, Chrome e Brave em `Program Files`. O Firefox pode estar em `Program Files\Mozilla Firefox` ou extraído em `.tools\fx162\core`. Para esta medição foi usada a [distribuição da Mozilla em português](https://download-installer.cdn.mozilla.net/pub/firefox/releases/162.0.2/win64/pt-BR/Firefox%20Setup%20162.0.2.exe) com assinatura Authenticode verificada. O SHA-256 do instalador foi `0D1954D34EAEA584057BEDB81567AFC32673195EF3FF7B462A45CC817D114DEF`.

Para cada sessão, o ensaio cria perfis temporários em `%TEMP%\WaldenBenchmark-…`. Copia o executável do Walden com as DLLs e a pasta do Firefox para o mesmo volume dos demais navegadores. Perfis pessoais, senhas e cookies existentes não são usados. Os navegadores podem iniciar seus próprios serviços de fundo. As páginas medidas, os arquivos de mídia e o coletor de eventos ficam no endereço local `127.0.0.1` com porta aleatória. O coletor não oferece acesso à árvore de arquivos do computador.

## Comandos

Na raiz do projeto, depois de compilar e empacotar o aplicativo, use uma sessão nova para não reutilizar perfis antigos. Os arquivos de resultados são abertos em modo exclusivo. Escolha outros nomes se já existirem.

```powershell
$sessao = 'WaldenBenchmark-' + [guid]::NewGuid().ToString('N').Substring(0,10)
python -B bench\run.py --session $sessao --out .tools\aquecimento.jsonl --scenarios single
python -B bench\run.py --session $sessao --out .tools\ensaio1.jsonl --rounds 5 --timeout 36
python -B bench\run.py --session $sessao --startup --out .tools\velocidade1.jsonl --rounds 5 --timeout 36
python -B bench\report.py .tools\ensaio1.jsonl --startup-files .tools\velocidade1.jsonl --out resultados-locais
```

Se algum conjunto precisar de novas tentativas, mantenha a mesma sessão e passe todos os arquivos de medição anteriores em `--resume`. O aquecimento fica de fora.

```powershell
python -B bench\run.py --session $sessao --out .tools\ensaio2.jsonl --rounds 5 --timeout 36 --resume .tools\ensaio1.jsonl
python -B bench\run.py --session $sessao --startup --out .tools\velocidade2.jsonl --rounds 5 --timeout 36 --resume .tools\velocidade1.jsonl
python -B bench\report.py .tools\ensaio1.jsonl .tools\ensaio2.jsonl --startup-files .tools\velocidade1.jsonl .tools\velocidade2.jsonl --out resultados-locais
```

Para reconstruir apenas o relatório registrado, sem abrir navegadores, use

```powershell
python -B bench\report.py resultados\medicoes.jsonl --startup-files resultados\abertura.jsonl --out resultados-locais
python -B bench\test_bench.py
```

Depois de encerrar o ensaio, a pasta temporária dessa sessão pode ser removida. Ela contém somente os perfis e as cópias criadas para as medições.

## Desenho do ensaio

- Cada processo inicia pela interface gráfica normal em uma área de trabalho separada, sem alternar a tela do usuário. A janela principal é ajustada para 1.240 × 800 antes da coleta de recursos. O conteúdo tem largura fixa de 920 pixels. A altura do layout e a escala precisam coincidir. A área útil de cada navegador pode variar.
- Os cinco programas rodam um de cada vez. A ordem dos cenários e dos navegadores gira nas cinco rodadas. Cada navegador ocupa cada posição uma vez por cenário. Os perfis são dedicados e reaproveitados após o aquecimento. Não se força a limpeza dos caches do sistema operacional.
- Para o Zen, os endereços são definidos como páginas de início apenas no perfil de teste. A passagem dos cinco endereços como links externos abria várias janelas. Os outros navegadores recebem os endereços como argumentos normais. Nos perfis de teste são suprimidos o primeiro uso e o pedido para tornar o programa padrão quando possível. Chrome e Brave recebem `--disable-background-mode` para encerrar processos em segundo plano com a janela.
- O processo entra em um [Job Object do Windows](https://learn.microsoft.com/windows/win32/procthread/job-objects) antes de criar subprocessos. Ao final é pedido o fechamento das janelas do ensaio. Se restarem processos, o Windows encerra apenas os membros desse grupo. O indicador `graceful` informa se todos terminaram voluntariamente dentro do prazo.
- O medidor espera dois segundos consecutivos de uso total de CPU de até 25% e pelo menos 1.500 MiB livres antes de iniciar. Uma rodada com mais de 35% da CPU usada por outros processos durante a amostragem, menos de 1.000 MiB disponíveis ou cenário incompleto não entra nas medianas. O relatório exige cinco amostras válidas para cada combinação, sem duplicatas. As tentativas rejeitadas ficam disponíveis para inspeção.

## Confirmação da velocidade

O ensaio principal produz 75 observações válidas. O limite de carga externa de 35% vale para os cinco segundos em que se medem RAM e CPU. Como pode haver interferência antes dessa janela, o modo `--startup` repete os testes de uma e de cinco abas e produz outras 50 observações. Os mesmos programas, perfis, conteúdos, critérios de layout, revezamento e verificação de resultado são usados. Execute as duas baterias em sequência. Cada uma recebe arquivos próprios, inclusive nas retomadas.

Na confirmação, a coleta começa imediatamente antes de criar o grupo de processos. Ao receber o último evento de carga, o medidor consulta o tempo acumulado de CPU do grupo e o da máquina. Em uma aba, também faz a leitura ao terminar a tarefa de JavaScript e layout. O tempo de outros programas é calculado subtraindo o tempo do grupo do total de CPU em uso no sistema. Ambas as médias desde o início precisam ser de até 25%, com pelo menos 1.000 MiB disponíveis nas leituras. O medidor verifica os eventos a cada 5 ms. O tempo de abertura continua usando o instante em que o servidor recebe o evento. O tempo acumulado de CPU soma o trabalho em todos os núcleos e pode superar o tempo de relógio.

O painel **Resumo** usa os tempos da confirmação e os recursos do ensaio principal. A seção **Abertura** mostra a confirmação. As seções **1 aba**, **5 abas** e **Vídeo** preservam os tempos e os recursos originais. Clique em cada barra para ver as amostras. O relatório também aceita os dados de recursos sozinhos, se a opção `--startup-files` for omitida.

### Efeito das repetições

Na aba **Abertura**, marque **Usar a primeira tentativa de cada rodada**. Essa análise separada usa a primeira execução tecnicamente completa por navegador, cenário e rodada, em ordem de data, mesmo quando a CPU externa ultrapassou 25%. Preserva a exigência de memória disponível. Cada rodada continua tendo o mesmo peso. As medianas oficiais e a coluna de aceitação permanecem intactas. O arquivo `sensibilidade.csv` permite comparar os tempos pareados.

## Métricas

| Dado | Coleta |
| --- | --- |
| Abertura | Tempo em relógio monotônico antes de criar o processo até o recebimento local do sinal de `window.load` com layout calculado. Para cinco abas espera a última página. Inclui inicialização, navegação e comunicação local |
| JavaScript e layout | Vinte ciclos de transformação e ordenação de 3.600 números, montagem de 192 itens e cálculo forçado de layout por ciclo. O resultado numérico e a geometria precisam coincidir |
| RAM privada | Soma de `PrivateWorkingSetSize` dos processos do grupo por [GetProcessMemoryInfo](https://learn.microsoft.com/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2). Mediana de 11 leituras espaçadas por meio segundo, após 2,8 segundos de estabilização |
| Compromisso privado | Soma separada de `PrivateUsage`. Inclui memória comprometida fora da RAM física |
| CPU | Diferença de tempo de usuário e kernel do grupo dividida pelo tempo real da janela de cinco segundos e pela quantidade de processadores lógicos. A escala de 100% representa a máquina inteira |
| Vídeo | O mesmo WebM VP9 local, 800 × 450, 24 fps, mudo. Exige avanço do relógio do vídeo compatível com o tempo real. O ensaio não mede quadros perdidos nem qualidade perceptual |

O resultado é local e depende de hardware, drivers, versões e carga do sistema. Abertura até o evento de carga é distinta da primeira pintura visível. O teste de layout não inclui uma suíte de aplicações reais. Um resultado de CPU arredondado a 0,00% significa que o trabalho ficou abaixo da resolução da amostra.

## Ensaios adicionais da versão 0.2

Estes testes usam janelas nativas em uma área de trabalho própria e perfis descartáveis. O coletor lê apenas o grupo de processos que ele inicia. Os arquivos do portátil são preparados pelos [scripts de distribuição](../ATUALIZACOES.md). O diretório de saída das capturas precisa ser novo.

```powershell
python -B bench\check_native.py dist\Walden\Walden.exe .tools\verificacao --network
python -B bench\check_native.py dist\Walden\Walden.exe .tools\carga --stress --timeout 240
python -B bench\check_updates.py dist\Walden
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\tarefas.jsonl --cases script --rounds 5
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\abas.jsonl --cases active --seconds 60
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\video.jsonl --cases video
```

- **Integração.** O teste nativo lê as políticas de mitigação efetivas do Windows e a memória do grupo. No teste de carga, compara uma leitura do painel com a do grupo próximo ao mesmo instante. O resultado não é uma prova de sandbox completa.
- **Atualizações.** O ensaio usa uma cópia do programa sem `canal.json`. Confere a pasta vazia, a resposta à própria versão, a recusa de uma configuração sem assinatura e a temporização em duas aberturas. Só acrescente `--github-empty` se desejar consultar um canal público configurado que ainda não tenha releases compatíveis.
- **JavaScript e layout.** O diagnóstico mantém os 20 ciclos, 3.600 números e 192 itens do teste original. Separa ordenação, construção em fragmento, inserção na árvore, aplicação de classe seguida de `getComputedStyle` e leitura de `offsetHeight`. O motor pode calcular parte do layout na consulta de estilo. A instrumentação introduz trabalho adicional e os tempos não substituem o teste original.
- **Atividade.** Cinco páginas reportam o estado nativo de visibilidade ao carregar e a cada mudança. Uma animação conta chamadas de `requestAnimationFrame` e um temporizador altera texto. O teste minimiza e restaura somente a janela do grupo. Cada posição de `states` representa uma aba em ordem de abertura, com `H` para oculta e `V` para visível. A contagem de animações considera os relatos recebidos e não equivale a quadros do monitor.
- **Vídeo.** O processo de teste ativa diagnósticos do GStreamer em uma pasta temporária. Retém apenas o nome do decodificador e os totais de entrega e descarte da saída `appsink`. Não mede perdas posteriores no compositor nem percepção de fluidez. Os contadores do Windows são filtrados pelos processos do grupo, somados por motor físico e agrupados pelo motor mais ocupado de cada tipo. Os percentuais dos diferentes tipos não devem ser somados. Dados indisponíveis são omitidos. Não compartilhe os logs brutos.

No ensaio principal o coletor usa uma cópia nova do portátil e não copia `canal.json`, a pasta de pacotes locais ou avisos de licença. O iniciador e a verificação do manifesto fazem parte do tempo de abertura. Para evitar consultas ao GitHub no diagnóstico longo, use a cópia do portátil criada em `%TEMP%` pelo ensaio principal.
