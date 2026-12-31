# Como repetir a comparação

Este ensaio usa o código do aplicativo que fica em `dist\Walden`. Ele não ativa um modo especial de desempenho. Os outros quatro navegadores não participam da execução nem da compilação do Walden.

## O que está consumindo meu computador agora?

Se você só quer conferir os programas abertos, use o PowerShell na raiz do projeto com Python de 64 bits.

```powershell
python -B bench\uso.py --segundos 15
```

O [diagnóstico local](uso.py) lê os contadores do Windows para os processos da sessão com nomes de executável de Walden, Zen, Firefox, Brave, Chrome e Edge. Mostra a mediana da RAM privada residente e a parcela da CPU total da máquina. Exclui intervalos de CPU com processos inacessíveis, troca de identificadores ou de horário de criação. O último campo indica quantos intervalos entraram no cálculo. Repita se houver poucos intervalos válidos.

O comando não abre nem fecha aplicativos, não lê perfis ou títulos de janelas e não salva o resultado. Outros programas com o mesmo nome de executável podem entrar na soma. Como cada navegador terá tarefas e extensões diferentes, use essa leitura para diagnosticar a sua máquina. Para comparar produtos, use o ensaio controlado a seguir.

## Antes de executar

Use Windows x64, Python 3.13 de 64 bits, tela com escala de 100% e os navegadores instalados em seus caminhos padrão. O código usa apenas a biblioteca padrão do Python e as APIs do Windows. O processo precisa conseguir criar uma área de trabalho de teste na sessão interativa. Execute com um usuário comum.

O arquivo [config.py](config.py) procura Zen, Chrome e Brave em `Program Files`. O Firefox pode estar em `Program Files\Mozilla Firefox` ou extraído em `.tools\fx162\core`. Para esta medição foi usada a [distribuição da Mozilla em português](https://download-installer.cdn.mozilla.net/pub/firefox/releases/162.0.2/win64/pt-BR/Firefox%20Setup%20162.0.2.exe) com assinatura Authenticode verificada. O SHA-256 do instalador foi `0D1954D34EAEA584057BEDB81567AFC32673195EF3FF7B462A45CC817D114DEF`.

Para cada sessão, o ensaio cria perfis temporários em `%TEMP%\WaldenBenchmark-…`. Copia o executável do Walden com as DLLs e a pasta do Firefox para o mesmo volume dos demais navegadores. Perfis pessoais, senhas e cookies existentes não são usados. Os navegadores podem iniciar seus próprios serviços de fundo. As páginas medidas, os arquivos de mídia e o coletor de eventos ficam no endereço local `127.0.0.1` com porta aleatória. O coletor não oferece acesso à árvore de arquivos do computador.

## Comandos

Na raiz do projeto, depois de compilar e empacotar o aplicativo, use uma sessão nova para não reutilizar perfis antigos. Os arquivos de resultados são abertos em modo exclusivo. Escolha outros nomes se já existirem.

```powershell
$sessao = 'WaldenBenchmark-' + [guid]::NewGuid().ToString('N').Substring(0,10)
python -B bench\run.py --wait-display --session $sessao --out .tools\aquecimento.jsonl --scenarios single
python -B bench\run.py --wait-display --session $sessao --out .tools\ensaio1.jsonl --rounds 5 --timeout 45
python -B bench\run.py --wait-display --session $sessao --startup --out .tools\velocidade1.jsonl --rounds 5 --timeout 45
python -B bench\report.py .tools\ensaio1.jsonl --startup-files .tools\velocidade1.jsonl --out resultados-locais
```

Se algum conjunto precisar de novas tentativas, mantenha a mesma sessão e passe todos os arquivos de medição anteriores em `--resume`. O aquecimento fica de fora.

```powershell
python -B bench\run.py --wait-display --session $sessao --out .tools\ensaio2.jsonl --rounds 5 --timeout 45 --resume .tools\ensaio1.jsonl
python -B bench\run.py --wait-display --session $sessao --startup --out .tools\velocidade2.jsonl --rounds 5 --timeout 45 --resume .tools\velocidade1.jsonl
python -B bench\report.py .tools\ensaio1.jsonl .tools\ensaio2.jsonl --startup-files .tools\velocidade1.jsonl .tools\velocidade2.jsonl --out resultados-locais
```

Para reconstruir apenas o relatório registrado, sem abrir navegadores, use

```powershell
python -B bench\report.py resultados\0.2.5\medicoes.jsonl --startup-files resultados\0.2.5\abertura.jsonl --out resultados-locais
.\bench\grafico.ps1 -Pasta resultados-locais -Versao 0.2.5
python -B bench\test_bench.py
```

O comando opcional `grafico.ps1` lê os resumos das duas baterias e cria a imagem `resumo.png` do comparativo. As barras começam em zero e usam a maior mediana de cada coluna como limite. O gráfico usa a mediana de uma página por navegador.

Somente para reconstruir o [arquivo 0.1.0](../COMPARATIVO-0.1.0.md), anterior ao critério de visibilidade, execute o comando abaixo. Mantenha essa saída separada das séries atuais.

```powershell
python -B bench\report.py resultados\medicoes.jsonl --startup-files resultados\abertura.jsonl --out resultados-historicos --legacy-0-1
```

Depois de encerrar o ensaio, a pasta temporária dessa sessão pode ser removida. Ela contém somente os perfis e as cópias criadas para as medições.

## Como medir o baseline atual

O comparativo armazenado no topo de `resultados/` é da era 0.1.0, quando a navegação usava um único processo (`resumo.csv` registra `Processos = 1` para o Walden). Ele **não descreve o Walden atual**, que é multiprocesso, com suspensão de abas e escudo de rede. Nenhum número publicado até hoje mede o Walden multiprocesso: antes de avaliar qualquer otimização, registre um baseline da versão atual.

Requisitos: os mesmos de [Antes de executar](#antes-de-executar) — Windows x64, Python 3.13 de 64 bits, escala de tela de 100%, os quatro navegadores de comparação nos caminhos esperados e o aplicativo compilado em `dist\Walden`. Feche programas pesados e use uma sessão nova, para não reutilizar perfis antigos.

```powershell
$sessao = 'WaldenBenchmark-' + [guid]::NewGuid().ToString('N').Substring(0,10)
python -B bench\run.py --wait-display --session $sessao --out .tools\aquecimento.jsonl --scenarios single
python -B bench\run.py --wait-display --session $sessao --out .tools\ensaio.jsonl --rounds 5 --timeout 45
python -B bench\run.py --wait-display --session $sessao --startup --out .tools\velocidade.jsonl --rounds 5 --timeout 45
python -B bench\report.py .tools\ensaio.jsonl --startup-files .tools\velocidade.jsonl --out resultados-baseline
.\bench\grafico.ps1 -Pasta resultados-baseline -Versao baseline
```

O relatório junta as duas baterias no `resultados-baseline` e o `grafico.ps1` cria o `resumo.png`. Se alguma tentativa precisar repetir, use `--resume` com a mesma sessão, como descrito em [Comandos](#comandos).

Duas colunas do `resumo.csv` merecem atenção neste registro:

- **p95 até carregar (ms).** Com as 5 rodadas padrão, a coluna sai como `amostras insuficientes` — isso é o esperado, e não um defeito. Um p95 com significância exige mais rodadas por combinação (na ordem de quatro vezes o tempo de ensaio atual). O relatório calcula o número quando a combinação tem ao menos dez amostras válidas, e o método de cálculo é fixo e documentado em `report.py`.
- **CPU em repouso (critério: até 0,5%).** Passa ou falha por cenário estático (1 aba e 5 abas) após a estabilização. O limite deriva das medições já registradas (0,0 % em página estática; 0,174 % com janela minimizada) e não de uma meta anterior formal.

Registre o resultado na seção de baseline do [VALIDACAO.md](../VALIDACAO.md), usando o modelo que está lá. O baseline da `main` é provisório: mudanças de isolamento e de inicialização ainda não mescladas alteram os números, então repita a medição após cada lote de mesclas.

## Séries de muitas abas e de partida fria

O padrão da bateria permanece 1 aba, 5 abas e vídeo. Duas séries extras existem e só entram quando pedidas em `--scenarios`:

- **`twenty` (20 abas)** abre vinte páginas locais idênticas às de cinco abas. A verificação de visibilidade continua exigindo exatamente uma página visível; a contagem esperada vem do próprio cenário. A abertura passa a esperar as vinte cargas — aumente `--timeout` se o conjunto não completar no prazo usado.
- **`fifty` (50 abas)** segue a mesma mecânica e fica **opcional**: a máquina decide pelos limiares de memória. O ensaio recusa o início com menos de 1.500 MiB de RAM disponível ou 2.000 MiB de margem de compromisso, e interrompe a tentativa abaixo de 450 MiB de RAM livre ou 600 MiB de margem durante a coleta. Uma série de 50 abas que falha por memória não é defeito do protocolo — registre o resultado como limitação da máquina.

```powershell
python -B bench\run.py --wait-display --session $sessao --out .tools\abas20.jsonl --scenarios twenty --rounds 5 --timeout 60
python -B bench\report.py .tools\abas20.jsonl --out resultados-abas20
```

O relatório exige o retângulo completo (navegadores × rodadas) apenas dos cenários presentes nos arquivos informados, então uma série de 20 abas vale sozinha. O `resumo.csv` traz as linhas "20 abas" (e "50 abas", quando medida) com as mesmas colunas. O critério formal de CPU em repouso (até 0,5%) permanece calibrado para os cenários de 1 e 5 abas medidos no baseline; nas linhas de 20 e 50 abas a coluna sai vazia.

### Partida fria e cache aquecido

A opção `--cold` recria o perfil do navegador antes de cada tentativa, em uma pasta própria (`-fria`), sem tocar os perfis aquecidos (`-clean`) da série padrão. As duas séries respondem perguntas diferentes:

| Série | Perfil | O que o número afirma |
| --- | --- | --- |
| Aquecida (padrão) | Dedicado, criado uma vez e reaproveitado após o aquecimento | Uso repetido: caches do navegador já formados, perfis já escritos |
| Fria (`--cold`) | Recriado a cada tentativa | Primeiro uso do perfil: criação de pastas, primeiras escritas, leitura sem caches do navegador |

Nem a série fria limpa os caches do sistema operacional — o desenho do ensaio nunca força essa limpeza. "Fria" significa perfil novo, não máquina fria.

```powershell
python -B bench\run.py --wait-display --session $sessao --out .tools\fria.jsonl --cold --rounds 5 --timeout 45
python -B bench\run.py --wait-display --session $sessao --startup --cold --out .tools\fria-abertura.jsonl --rounds 5 --timeout 45
python -B bench\report.py .tools\fria.jsonl --startup-files .tools\fria-abertura.jsonl --out resultados-frio
```

Cada tentativa fria grava `cold: true` na medição e o relatório recusa misturar as séries no mesmo arquivo. As saídas marcam a série fria: os rótulos de cenário ganham o sufixo "(fria)" nos CSVs e o título do `Comparativo.html` indica "partida fria". Ao retomar com `--resume`, o arquivo informado precisa pertencer à mesma série (fria ou aquecida). Combinar `--cold` com `--scenarios twenty` é permitido; a confirmação de abertura continua aceitando apenas `single` e `five`.

## Desenho do ensaio

- **Tela.** A opção `--wait-display` usa as [notificações de energia da sessão](https://learn.microsoft.com/en-us/windows/win32/api/powersetting/nf-powersetting-powersettingregisternotification) para aguardar a tela ligada antes de cada tentativa. Se a tela apagar ou escurecer durante o ensaio, a tentativa recebe `display_interrupted` e fica fora do resultado. A espera pode ser interrompida com `Ctrl+C`. O ensaio não altera o plano de energia nem simula atividade.
- **Visibilidade.** No carregamento deve haver exatamente uma página com `document.visibilityState === "visible"`. Todas as demais devem informar `hidden`. O teste aceita qualquer posição da aba visível. Com a tela desligada, alguns navegadores podem ocultar todas as páginas ou suspender o vídeo. O coletor guarda as medições que perderam a visibilidade com `visibility_rejected` e exclui essas tentativas das medianas e da análise da primeira execução. O mesmo critério é aplicado ao retomar e ao reconstruir o relatório. Uma leitura no carregamento não comprova o estado da página durante o intervalo inteiro.
- Cada processo inicia pela interface gráfica normal em uma área de trabalho separada, sem alternar a tela do usuário. A janela principal é ajustada para 1.240 × 800 antes da coleta de recursos. O conteúdo tem largura fixa de 920 pixels. A altura do layout e a escala precisam coincidir. A área útil de cada navegador pode variar.
- Os cinco programas rodam um de cada vez. A ordem dos cenários e dos navegadores gira nas cinco rodadas. Cada navegador ocupa cada posição uma vez por cenário. Os perfis são dedicados e reaproveitados após o aquecimento; na série fria (`--cold`) o perfil é recriado a cada tentativa, como descrito em [Partida fria e cache aquecido](#partida-fria-e-cache-aquecido). Não se força a limpeza dos caches do sistema operacional.
- Para o Zen, os endereços são definidos como páginas de início apenas no perfil de teste. A passagem dos cinco endereços como links externos abria várias janelas. Os outros navegadores recebem os endereços como argumentos normais. Nos perfis de teste são suprimidos o primeiro uso e o pedido para tornar o programa padrão quando possível. Chrome e Brave recebem `--disable-background-mode` para encerrar processos em segundo plano com a janela.
- O processo entra em um [Job Object do Windows](https://learn.microsoft.com/windows/win32/procthread/job-objects) antes de criar subprocessos. Ao final é pedido o fechamento das janelas do ensaio. Se restarem processos, o Windows encerra apenas os membros desse grupo. O indicador `graceful` informa se todos terminaram voluntariamente dentro do prazo.
- Antes de iniciar, o medidor espera dois segundos consecutivos de CPU total em até 25%, pelo menos 1.500 MiB de RAM disponível e 2.000 MiB de margem de memória comprometida no Windows. Essa margem é o limite restante para novas alocações. Durante a coleta de recursos, uma queda abaixo de 450 MiB de RAM livre ou 600 MiB de margem interrompe a tentativa. Uma rodada com mais de 35% da CPU usada por outros processos durante a amostragem, menos de 1.000 MiB disponíveis ou cenário incompleto não entra nas medianas. O relatório exige cinco amostras válidas para cada combinação, sem duplicatas. As tentativas rejeitadas ficam disponíveis para inspeção.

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
python -B bench\check_native.py dist\Walden\Walden.exe .tools\quatro --stress 4 --hold 15
python -B bench\check_native.py dist\Walden\Walden.exe .tools\carga --stress --hold 30 --timeout 270
python -B bench\check_updates.py dist\Walden
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\tarefas.jsonl --cases script --rounds 5
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\abas.jsonl --cases active --seconds 60
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\video.jsonl --cases video --rounds 3
python -B bench\diagnostics.py dist\Walden\Walden.exe .tools\retomada.jsonl --cases resume --rounds 5
```

- **Integração.** O teste nativo lê as políticas de mitigação efetivas do Windows e a memória do grupo. Ele também detecta mensagens de pânico nos registros dos processos filhos, mesmo se o iniciador terminar com sucesso. No teste de carga, compara uma leitura do painel com a do grupo próximo ao mesmo instante. O resultado não é uma prova de sandbox completa.
- **Suspender e retomar.** Sem `--stress`, o teste de integração abre cinco endereços locais identificados por número. Aguarda o título esperado nas cinco páginas, suspende as quatro abas em segundo plano e seleciona a primeira. Confere a ordem dos endereços, a continuidade da aba ativa, a recarga da escolhida e a permanência das outras três em espera. Cada linha `suspension` de `check.log` registra a RAM privada e a quantidade de processos do painel três segundos depois de cada mudança. Os nomes `loaded`, `sleeping` e `restored` correspondem a cinco, uma e duas páginas carregadas. As leituras não incluem o iniciador. Repita o comando em cinco pastas novas para calcular a mediana. Use dados fictícios. A suspensão normal descarta o estado de formulários não salvos.
- **Retomada cronometrada.** [diagnostics.py](diagnostics.py) com `--cases resume` abre cinco páginas locais, suspende as quatro abas de fundo pelo menu nativo de cada uma (clique secundário na aba e a opção “Suspender e recarregar ao voltar”) e seleciona a primeira suspensa, medindo com relógio monotônico o intervalo entre a postagem do clique e o `load` da recarga — o relógio começa no instante do clique, então o número não inclui as esperas que simulam o clique. Cada rodada passa pelas mesmas confirmações do teste de suspensão nativo: título e layout esperados nas cinco páginas, aba ativa contínua (a última aberta, nunca suspensa nem recarregada) e as demais em espera. Cada linha `resume` do JSONL traz o tempo de retomada e as leituras de processos e RAM privada antes das suspensões, depois delas e após a retomada; com `--rounds`, a última linha do arquivo resume a mediana e o p95 do caso — abaixo de dez rodadas, o p95 sai marcado como “amostras insuficientes”, no mesmo critério do relatório. Só funciona com o Walden: a suspensão é disparada pelo menu da interface dele. O caso não muda a regra de descartar o conteúdo da aba suspensa — mede o custo real da retomada, que hoje é uma recarga completa. Não mede a primeira pintura visível, quadros nem qualidade perceptual após o `load`, e exige a mesma tela com escala de 100% do ensaio principal.
- **Vídeos simultâneos.** Comece com quatro janelas. `--stress N` aceita de 1 a 25, e sem número pede 25. `--hold` mantém todas abertas por 6 a 180 segundos. As janelas alternam dois clipes locais de 12 segundos em repetição. O teste exige entre 1 e 3 segundos de avanço por vídeo nos dois segundos finais, levando em conta a volta ao início do clipe. Também confere o número de janelas e o menor número de redesenhos durante a observação. As janelas ficam ocultas na área de teste. Um redesenho não prova que o monitor apresentou um quadro novo.
- **Memória durante a carga.** O arquivo `check.json` separa o pico de todo o teste da mediana de RAM durante a reprodução. A amostra `steady` começa após a marca dos três segundos e exclui o segundo final. A CPU usa a variação do tempo do grupo, dividida pela duração e pelo número de processadores lógicos. As séries locais em `memory.jsonl` incluem margens do computador. Evite publicá-las. Abaixo de 1.050 MiB de RAM disponível ou 1.550 MiB de margem de comprometimento, o coletor encerra o grupo de teste sem esperar a saída normal. Não repita uma carga interrompida até ter memória suficiente.
- **Recursos das janelas de vídeo.** Durante o mesmo intervalo de reprodução, o coletor consulta a GPU a cada meio segundo, filtrando os processos do teste. A seção `gpu` traz o número de amostras, a mediana e o pico por tipo de motor. Se um contador faltar, o campo correspondente fica ausente. Quando há pelo menos dois segundos de leituras e a quantidade de processos é estável, `handle_delta` e `shared_sum_delta_mib` comparam as medianas do primeiro e do último segundo. Esses indicadores ajudam a investigar recursos que continuam se acumulando. Uma região compartilhada pode aparecer em mais de um processo. Nunca some essa métrica à RAM privada.
- **Atualizações.** O ensaio usa uma cópia do programa sem `canal.json`. Confere a pasta vazia, a resposta à própria versão, a recusa de uma configuração sem assinatura e a temporização em duas aberturas. Com o iniciador 0.2.4, verifica também a recusa de uma cópia com um byte alterado e tamanho idêntico. Só acrescente `--github-empty` se desejar consultar um canal público configurado que ainda não tenha releases compatíveis.
- **Entre versões.** Com dois portáteis confiáveis da mesma distribuição e o pacote assinado ao lado do mais novo, use `python -B bench\check_updates.py dist\Walden --upgrade-from dist\WaldenAnterior`. O teste cria uma cópia temporária do iniciador e da base antiga, confirma a ativação da candidata, torna um executável indisponível somente nessa cópia e verifica o retorno à versão anterior. Essa opção dispensa a chave de publicação e não consulta o GitHub.
- **JavaScript e layout.** O diagnóstico mantém os 20 ciclos, 3.600 números e 192 itens do teste original. Separa ordenação, construção em fragmento, inserção na árvore, aplicação de classe seguida de `getComputedStyle` e leitura de `offsetHeight`. O motor pode calcular parte do layout na consulta de estilo. A instrumentação introduz trabalho adicional e os tempos não substituem o teste original.
- **Atividade.** Cinco páginas reportam o estado nativo de visibilidade ao carregar e a cada mudança. Uma animação conta chamadas de `requestAnimationFrame` e um temporizador altera texto. O teste minimiza e restaura somente a janela do grupo. Cada posição de `states` representa uma aba em ordem de abertura, com `H` para oculta e `V` para visível. A contagem de animações considera os relatos recebidos e não equivale a quadros do monitor.
- **Vídeo.** O processo de teste ativa diagnósticos do GStreamer em uma pasta temporária. Retém apenas o nome do decodificador e os totais de entrega e descarte da saída `appsink`. Não mede perdas posteriores no compositor nem percepção de fluidez. Os contadores do Windows são filtrados pelos processos do grupo, somados por motor físico e agrupados pelo motor mais ocupado de cada tipo. Os percentuais dos diferentes tipos não devem ser somados. Dados indisponíveis são omitidos. Não compartilhe os logs brutos.

O diagnóstico de atividade inclui as chamadas de temporizador relatadas pela página em `ticks_reported`. A página envia o contador a cada cinco chamadas e ao trocar de visibilidade. Os valores são diferenças entre os relatos recebidos em cada intervalo. Em vídeo, a amostra de CPU e memória acompanha a coleta de GPU durante cerca de seis segundos. O registro detalhado do decodificador também tem custo. Use o ensaio principal para comparar navegadores.

No ensaio principal o coletor inclui a árvore completa de arquivos assinados do Walden. Deixa de fora `canal.json`, a pasta de pacotes locais e a trava da instalação. O custo do iniciador e da verificação de integridade faz parte do tempo de abertura. Para evitar consultas ao GitHub no diagnóstico longo, use a cópia do portátil criada em `%TEMP%` pelo ensaio principal.

### Memória das abas em segundo plano

Execute [check_background.py](check_background.py) com a cópia isolada do portátil criada pelo ensaio principal. Substitua `$sessao` pelo nome que usou com `--session`. O teste recusa um portátil com `canal.json` para manter o atualizador fora da medição.

```powershell
$programa = Join-Path $env:TEMP "$sessao\Walden\Walden.exe"
python -B bench\check_background.py $programa --seconds 60
```

A mesma página local é aberta cinco vezes. Cada cópia solicita animações e altera texto com um temporizador. Após sete segundos de estabilização, o coletor lê a RAM privada e a memória comprometida a cada meio segundo. Calcula a diferença entre as medianas das seis primeiras e das seis últimas amostras, dividida pelo intervalo entre os respectivos tempos medianos. `first_mib` e `last_mib` são leituras individuais e podem oscilar mais.

O teste exige uma página visível com animação, quatro ocultas sem animação e temporizadores avançando nas cinco. Ele sinaliza a regressão quando **as duas medidas** crescem acima de 0,65 MiB/s. Esse limite distingue o problema reproduzido nas cinco páginas de teste. Uma taxa menor ainda pode ser importante em sessões longas.

O coletor também mede os identificadores de recursos abertos no Windows, conhecidos como *handles*. Descarta os primeiros 30 segundos e aplica o mesmo cálculo quando restam pelo menos 24 segundos de medições. Mais de quatro identificadores adicionais por segundo sinalizam uma falha. A execução também falha se o grupo não encerrar em sete segundos. O teste aceita de 30 a 600 segundos por rodada. Para avaliar os identificadores, use pelo menos 60 segundos e confira `handles_s` no resultado.

Para verificar a imagem, o teste nativo de suspensão altera uma cor na aba que ficou oculta, confirma que ela não recebeu um desenho nesse intervalo e volta para ela. Depois que a janela volta a desenhar, captura o conteúdo da própria página de teste e confere a cor central em `restored-page.png`. Esta etapa ocorre após as medições de suspensão.

### Requisições concluídas e canceladas

Com a mesma cópia isolada, execute o [teste de requisições](check_requests.py).

```powershell
python -B bench\check_requests.py $programa
```

A página local executa quatro etapas de 128 ciclos com `XMLHttpRequest`. Primeiro reutiliza o mesmo objeto. Depois mantém cada objeto com a resposta disponível em JavaScript. Na terceira etapa, cancela cada requisição logo após o envio. Na quarta, reabre o objeto durante um pedido e verifica se recebe apenas o resultado do segundo endereço.

O teste confere os eventos, as respostas guardadas e a saída do grupo. Entre as etapas, compara as medianas de cinco contagens de identificadores do Windows, com 100 ms entre as leituras. O grupo de processos precisa permanecer o mesmo. Mais de 32 identificadores adicionais em uma etapa sinalizam uma regressão. Esse limite deixa margem para oscilações do sistema. O teste não mede a velocidade da rede.
