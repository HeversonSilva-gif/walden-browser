# Validação do Walden 0.2.5 alpha

A versão foi compilada em modo otimizado para Windows x64. Os testes usam perfis descartáveis, documentos de teste e os dois clipes locais do projeto. Consulte também as validações da [0.2.4](VALIDACAO-0.2.4.md) e da [0.1.0](VALIDACAO-0.1.0.md).

## Testes automatizados

| Componente | Casos aprovados | O que foi conferido |
| --- | ---: | --- |
| Blood | 295 | Os mesmos casos passaram na máquina virtual e no motor nativo. Incluem transições de abas, revisão de sessões, suspensão, PiP, seleção, painéis, recursos, recuperação e decisões do atualizador. |
| Aplicativo Rust | 142 | Integração com a DLL Blood, teclado, cliques em egui, foco, busca, notas, permissões, filtro de rede, compatibilidade do perfil, DPAPI, agente local simulado, recursos do aplicativo e painel de atualização. |
| Quadros de vídeo | 2 | Fila limitada a um envio por vez, entrega do último quadro após uma pausa e descarte de respostas relativas a imagens substituídas. |
| Canais do Windows | 3 | Encerramento com leituras pendentes, transferência de blocos de desenho entre processos e liberação das imagens e dos canais de resposta. |
| Armazenamento | 1 | Versão do SQLite incorporado, confirmação de uma gravação e cancelamento da operação seguinte. |
| Atualizador Rust | 13 | Canal, assinatura, expiração, arquivos alterados, tamanho e origem, concorrência e recuperação. As respostas de rede são simuladas nesses casos. |
| Medições Python | 29 | Crescimento da RAM, da memória comprometida e do número de identificadores do Windows, atividade das abas, grupos de processos e GPU, intervalos de mídia, páginas de teste, pausa com tela desligada, descarte de amostras interrompidas e reconstrução do relatório. |
| Privacidade Python | 6 | Caminhos pessoais em JSON e UTF-16, arquivos locais, alertas sem o conteúdo do segredo, tabelas do motor, identidade da DLL do GIO e leitura dos objetos que realmente entrarão no commit. |
| Portátil Python | 3 | Integridade dos arquivos, recusa de itens extras, ausência de datas locais e proteção contra sobrescrita do ZIP. |
| Contagem e integração do núcleo | 63 | 21 testes da classificação de linhas de produção e 42 testes da análise de símbolos, caminhos e relatórios de importação e exportação. |

A verificação de tipos e o lint do Blood passaram sem apontamentos. O cache de resultados ficou desativado nos dois motores. Os testes nativos usaram otimização. A formatação do aplicativo e do atualizador passou por `cargo fmt --check`.

## Portátil de 29 de dezembro de 2026

O pacote usa Blood 0.0.25, Rust 1.97.1 para Windows x64, Servo 0.9.0 e GStreamer 1.28.10. A etapa final do aplicativo usou `rustc` em modo otimizado, com oito unidades de geração de código e o linker MSVC. Foram reutilizadas as bibliotecas de distribuição identificadas pelos registros do Cargo. Conferimos as sete cópias modificadas de dependências com os pacotes de origem, os hashes fixados e as substituições dos scripts do motor.

| Arquivo da 0.2.5 alpha | SHA-256 |
| --- | --- |
| `Walden-0.2.5-alpha-windows-x64.zip` | `2d5d09316122ba06cdc7bc0e9ece578e6e1a7746708fdd20ba4f34d5e98434f8` |
| `Walden.exe` | `3459eb822fe6f6caad6f4cbcb9a8e00af2543db1a6e448017e20ab978d8daa90` |
| `WaldenApp.exe` | `ed149649fa561173d8815095a580b2ad641f66db31c1f527c90583ae8a1ce481` |
| `walden_core.dll` | `7928f540b0533f4154493ead0ff750a81d2a3a1ca4ab5147d347f4657ebf3df1` |
| `Walden-0.2.5-windows-x64.tar.gz` | `c542a2514f06344186b06d9b605d9ddacbf813792ba29f32eeff3ad6601b9e33` |
| `walden-windows-x64.json` | `80a876dc850299c213e54c98db1af90aacd2b44015d9a109c51ebc2608c9a91f` |

Conferimos as assinaturas Ed25519 do canal e do inventário com a chave pública do projeto. Os 301 arquivos do pacote de atualização e os 308 arquivos extraídos do ZIP coincidiram com os respectivos inventários e somas. O iniciador da cópia limpa respondeu `WALDEN_READY/1 0.2.5`. A assinatura do canal e do inventário é separada da distribuição inicial do iniciador, que não tem Authenticode.

O [ensaio nativo](bench/check_native.py) passou pelas 20 etapas numeradas de 0 a 19, com encerramento normal e sem pânico registrado nos processos. Usou uma área de trabalho privada, dados sintéticos e os dois clipes locais sem áudio. A abertura da nova aba Névoa, a barra expandida, o painel Recursos e o de Atualizações foram conferidos nas imagens produzidas pelo aplicativo.

- Duas janelas PiP abriram em paralelo. A nota de vídeo voltou a 1,53 s. Com o vídeo pausado, a busca de 1 s para 8 s alterou o relógio e os pixels centrais. A troca de posição de dois vídeos preservou a identidade do vídeo selecionado.
- A sessão voltou na ordem esperada. A leitura de seleção foi autorizada uma vez e o modo apresentação descartou o texto. A busca local encontrou um título acentuado. O escudo bloqueou duas solicitações sintéticas e respeitou o cancelamento antes de autorizar uma recarga.
- O aplicativo abriu cinco endereços locais, mudou a ordem por teclado, preservou uma edição detectada durante a suspensão em lote e recarregou a aba escolhida. O teste confirmou uma alteração de cor feita em segundo plano depois de voltar à página.
- O [ensaio de requisições](bench/check_requests.py) conferiu 128 operações por cenário. As variações de identificadores do Windows foram +2 na reutilização, 0 ao manter respostas, 0 no cancelamento e 0 na reabertura. O limite por cenário é +32. O grupo encerrou normalmente.
- O [ensaio com cinco abas](bench/check_background.py) durou 600,09 s e encerrou normalmente. Os temporizadores avançaram nas cinco páginas. A página visível produziu 19.963 quadros e as quatro ocultas produziram zero. A mediana da RAM privada foi 299,11 MiB. A variação medida foi +0,028 MiB/s de RAM privada e −0,018 MiB/s de memória comprometida. Depois da estabilização, houve 65 identificadores a menos. Nenhum limite do ensaio foi excedido. A medição vale para essas páginas locais.
- O [teste do atualizador](bench/check_updates.py) reconheceu o canal local vazio e a versão atual, recusou um canal inválido e impediu a abertura depois da alteração de um byte em uma cópia de teste. A primeira consulta automática ocorreu 30,6 s após abrir o perfil e não se repetiu nos 35 s observados na reabertura.
- Partindo de uma cópia conferida do ZIP da 0.2.4, o iniciador preparou e ativou a 0.2.5 assinada. Ao simular a ausência do novo executável na cópia temporária, confirmou o retorno à 0.2.4 e registrou a falha da 0.2.5.
- O [teste nativo do iniciador](updater/src/launcher.rs) verificou a assinatura da distribuição. Com estados de teste assinados por uma chave descartável, iniciou o motor da 0.2.5, recusou uma versão simulada cujo número divergia da resposta do executável e preservou a cópia funcional.

Os ensaios de requisições e de cinco abas usaram uma cópia do ZIP sem o arquivo de canal para evitar consultas externas. Os binários e os arquivos da versão permaneceram idênticos. Os ensaios de atualização usaram uma pasta de distribuição local.

O ambiente registrou um aviso do Surfman sobre seleção de GPU em computadores com mais de um adaptador. Este ensaio não identifica qual GPU será escolhida em outra máquina. Os atalhos foram enviados ao tratador de teclas do programa. A execução não simulou um teclado físico, arraste manual de bordas, navegação em sites externos ou carga de 25 vídeos.

### Código ligado ao aplicativo

O [verificador de símbolos](scripts/verificar_nucleo.py) encontrou 37 exportações `walden_*` da DLL e 37 importações correspondentes no executável com `dumpbin`. O código Rust de produção chama os 37 símbolos. O verificador encontrou caminhos para 414 de 414 funções Blood por análise de nomes e chamadas. Esses números não medem cobertura de execução.

O [contador de produção](scripts/contar_producao.py) registrou 8.095 linhas Blood, 8.918 Rust e 190 web no navegador, ou 47,06% em Blood. Ao incluir o atualizador e os ajustes próprios do motor, são 8.095 de 18.352 linhas, ou 44,11%. A contagem exclui dependências, código gerado, testes, protótipos e ferramentas de desenvolvimento. Para repetir, execute `python -B scripts/contar_producao.py --resumo`.

## Dependências

A verificação local de 28 de dezembro de 2026 usou cargo-audit 0.23.0 e a [base RustSec dessa data](https://github.com/RustSec/advisory-db/tree/488409539a41dad06af92ce9b896740d80d25e19) para Windows x64. Nenhum aviso de vulnerabilidade correspondeu às versões resolvidas no arquivo principal do Cargo, com 893 entradas, ou no do atualizador, com 104. O relatório principal apontou nove avisos de falta de manutenção para `bincode`, `chrono`, `paste`, `ttf-parser` e cinco componentes `unic`. O do atualizador ficou sem avisos.

A [correção do SQLite](SECURITY.md#correção-de-dependência-na-024) cobre o cache e o armazenamento do motor. O [teste de armazenamento](tests/storage.rs) confirmou SQLite 3.54.1 em execução e recuperou o valor gravado depois de cancelar a exclusão. A análise de dependências conhece apenas os avisos cadastrados e não cobre todo o código nativo distribuído. Veja [como repetir a verificação](docs/DESENVOLVIMENTO.md#verificar-dependências).

## Encerramento dos processos

No Windows, o fechamento de uma aba durante o envio de uma lista de desenho grande podia deixar o processo de conteúdo esperando pelo leitor. Uma reprodução isolada com blocos de 384 KiB também mostrou que transferir o receptor para outro processo podia acumular um identificador do Windows por envio.

O [ajuste no Servo](scripts/quadros.py) coloca o desenho e seus metadados em um bloco de memória compartilhada. Pelo canal principal seguem a referência e o descritor. Se a aba já fechou, o destinatário libera o bloco sem esperar outra mensagem. Para uma aba aberta, ele lê uma cópia local. O [teste entre dois processos](tests/ipc_windows.rs) acompanha os recursos nas duas pontas, descarta parte dos blocos recebidos e confere o conteúdo dos demais.

Na primeira compilação de teste da 0.2.5, antes desse ajuste, dois de três encerramentos com cinco páginas dinâmicas excederam os sete segundos. Após o ajuste, os três terminaram em aproximadamente 0,2 s, com verificação a cada 0,1 s. Duas repetições adicionais com registro do motor confirmaram a saída das cinco páginas. Essa é uma amostra pequena de um problema intermitente.

O binário de testes dos canais passou em 25 execuções consecutivas, incluindo 25 envios fragmentados, 400 encerramentos de conjuntos de canais e 6.400 transferências de 64 KiB com canal de resposta. As sequências de 256 transferências terminaram sem aumento de identificadores nem de memória compartilhada comprometida. O ensaio isolado usa canais do próprio processo. O [verificador nativo](bench/check_native.py) também observa falhas dos processos filhos.

## Ensaio anterior da 0.2.5, em 28 de dezembro

Em 28 de dezembro de 2026, no Windows 11 x64, o executável otimizado com as bibliotecas do portátil concluiu `--check --network` e encerrou normalmente. A verificação externa identificou processos de conteúdo com as três políticas de mitigação ativas. O teste conferiu os seguintes comportamentos.

- A primeira página de demonstração abriu uma janela flutuante. O teste redimensionou a janela para 512 × 288, abriu outra em paralelo e devolveu o segundo vídeo à aba.
- O comando `Shift+Esc` abriu o painel com leituras válidas do Walden e do computador. O teste de interface em janela estreita abriu e recolheu a seção de uso do computador. A repetição da tecla manteve o painel aberto e `Esc` fechou o painel. Em apresentação, o mesmo atalho não expôs títulos nem saiu da apresentação. O ensaio invoca o tratamento de teclas do aplicativo diretamente.
- A nota do vídeo de Saturno guardou o ponto de **2,02 s**. Ao retomar, o relógio do vídeo respondeu **2,02 s**.
- Com o clipe de órbita pausado na janela flutuante, o teste pediu o instante de 1 segundo e depois o de 8 segundos. Conferiu os dois relógios e comparou os pixels da região central. A imagem mudou sem retomar a reprodução.
- A sessão reabriu as páginas na ordem correta. Somente a selecionada carregou imediatamente. O programa leu uma seleção autorizada uma vez e descartou o texto no modo apresentação.
- A página HTTPS de `example.org` informou o título esperado. O escudo bloqueou um anúncio sintético ao carregar a página e outro pedido feito depois. O painel apresentou a mesma contagem do motor nas duas etapas. Após a exceção por site, o recurso carregou e ambos voltaram a zero.
- O teste enviou cinco endereços ao mesmo método que trata os argumentos da linha de comando. A interface abriu as cinco abas na ordem esperada. A suspensão removeu as quatro páginas de fundo, preservou a selecionada e recarregou somente a página solicitada ao voltar.
- Uma página que continuou aberta em segundo plano trocou a cor de fundo sem redesenhar a janela. Após selecionar a aba, o teste conferiu a cor central do quadro com tolerância de três unidades por canal RGB.

A seleção do item de PiP no menu de contexto é feita por código após localizar o elemento sob o ponto do clique. O teste cria janelas reais, ocultas. A escolha manual do menu e o arraste físico das bordas não fazem parte da automação.

## PoC do AppContainer (Entrega 1, em validação)

A prova de viabilidade do AppContainer para o processo de conteúdo (spec "Walden Frente A: isolamento de conteúdo") foi implementada atrás da variável `WALDEN_POC_APPCONTAINER=1`; com a Entrega 2, o lançamento em container passou a ser o padrão e a variável ativa apenas as sondas de diagnóstico descritas aqui. Este registro descreve o que está pronto e o que ainda depende de execução em Windows x64.

**Como funciona.** O lançamento do processo de conteúdo (`servo-constellation` 0.9.0, `sandboxing.rs`) ganhou um caminho por patch reproduzível de `scripts/motor.py`: o processo nasce em um AppContainer próprio (`CreateProcessW` com `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES`), perfil `Walden.Conteudo`, capability `internetClient`. As declarações Win32 do patch foram conferidas por `cargo check --target x86_64-pc-windows-msvc` contra o windows-sys 0.61 (constantes e layouts espelhados). O processo filho consulta o próprio token (`TokenIsAppContainer`, SID do container capturado em duas chamadas — tamanho necessário e depois captura em buffer completo —, nível de integridade) e executa sondas de negação: leitura de `%LOCALAPPDATA%\Walden` (listagem e, se permitida, um arquivo existente), gravação em `%LOCALAPPDATA%\Walden`, gravação na pasta de instalação e execução de programa. Cada resultado é registrado em um arquivo na pasta `AC` do próprio container (ou em `%TEMP%`, fora dele), um por processo (`poc-conteudo-<pid>.log`).

**Ajuste de IPC.** Um processo de baixa integridade não pode abrir o processo de interface com `PROCESS_DUP_HANDLE` (direito mapeado para escrita; o rótulo obrigatório bloqueia mesmo com ACE na DACL). Quando o remetente não consegue transferir identificadores para o destinatário, ele envia os valores locais e o destinatário os recupera do processo de origem — o mecanismo de recuperação do `ipc-channel` já suporta esse sentido e o portão existente do Walden ativa exatamente nesses casos. Os objetos de origem ficam retidos de propósito até o fim do processo (um identificador por mensagem); é um custo aceito do lançamento em container, documentado no patch.

**Canal de bootstrap com descritor de contêiner.** O pipe do `IpcOneShotServer` — e só ele — nasce com o descritor `D:(A;;GA;;;SY)(A;;GA;;;<SID do usuário>)(A;;GRGW;;;<SID do contêiner>)`: acesso geral a SYSTEM e ao usuário, leitura/gravação ao contêiner. A interface publica a forma textual com os SIDs do token e do perfil `Walden.Conteudo` (`publicar_sdl_do_canal`, `src/isolation.rs`, variável `WALDEN_IPC_SERVER_SDDL`), e o remendo do `scripts/motor.py` converte-a com `ConvertStringSecurityDescriptorToSecurityDescriptorW` ao criar o pipe; sem o descritor, o conteúdo leva 0x80070005 ao abrir o canal e a interface fica parada em `accept()`.

**Nome LOCAL do pipe no contêiner.** Um pipe criado dentro de um AppContainer precisa da forma `\\.\pipe\LOCAL\rust-ipc-<id>`: o remendo escolhe esse nome em `channel()` quando o próprio token está em um AppContainer (consulta `TokenIsAppContainer` no token do processo); nomes reconstruídos de id de bootstrap mantêm a forma simples. Com os dois ajustes, o mantenedor reproduziu em Windows 11, dentro do container: memória compartilhada nos dois sentidos (500.000 e 300.000 bytes), mensagem de 200.000 caracteres e envio de canal por outro; a recuperação de identificadores funcionou sem mudança.

**Concessão necessária.** O container não lê a pasta de instalação por padrão (não há ACE para o SID do pacote). A interface garante a concessão na abertura (`conceder_leitura_instalacao`, `src/isolation.rs`): leitura/execução (nunca gravação) na pasta do executável e nos diretórios de plugins do GStreamer configurados no ambiente, pelo mesmo mecanismo do roteiro (`icacls`, chamado pelo caminho completo `%SystemRoot%\System32\icacls.exe` e sem janela de console), idempotente. A falha do `icacls` — por exemplo, numa pasta cujas permissões o usuário não pode alterar (código 5, "Acesso negado") — fica registrada e a inicialização segue: em `C:\Program Files` a concessão nem é necessária, porque "Todos os pacotes de aplicativos" já lê a pasta por herança; se o conteúdo não subir, o tempo limite de 30 s no `accept()` do canal de bootstrap mostra o erro pela superfície existente da interface. O roteiro `scripts/validar_appcontainer.ps1` concede o mesmo acesso (reversível ao final) e imprime os comandos exatos de reversão. A pasta de perfil do usuário não recebe concessão — a negação dela (leitura e gravação) é justamente a prova 4; um AppContainer comum pode não negar a leitura, e a sonda mede o resultado em vez de presumi-lo.

**O que foi verificado no sandbox (Linux):** os oito crates do motor preparam com as âncoras do patch, 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `rustfmt --check` nos dois arquivos patchados e no aplicativo, e `cargo check` do módulo de FFI no alvo MSVC.

**O que falta (execução em Windows x64):** compilar (`.\scripts\preparar.ps1`, `.\scripts\compilar.ps1 -Release -Testes`) e rodar `.\scripts\validar_appcontainer.ps1`, que executa o teste de fumaça duas vezes (regressão sem a variável e PoC com ela), lê os registros das provas e imprime o quadro final para esta seção: (1) processo dentro do container; (2) renderização com JS, layout, fontes e GPU; (3) IPC do multiprocesso; (4) as negações: leitura e gravação do perfil, gravação na instalação e execução de programa. Até essa execução, o resultado da PoC segue **não confirmado** — nenhum dos quatro resultados (funciona / não funciona / funciona com restrição) foi declarado.

## AppContainer padrão (Entrega 2, em validação)

Com a Entrega 2, o lançamento do processo de conteúdo dentro do AppContainer deixou de ser experimental e passou a ser o caminho único: o patch do `servo-constellation 0.9.0` (`scripts/motor.py`) cria o processo com `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES` em toda execução, e `restrict_content()` (`src/isolation.rs`) confirma o token (`TokenIsAppContainer`) e compara o SID do container com o SID derivado do nome do perfil pela API do Windows (`DeriveAppContainerSidFromAppContainerName`), antes das políticas de mitigação e de `servo::run_content_process`. Sem o container, ou sem o SID do token e o SID derivado de `Walden.Conteudo` ambos presentes e iguais (um None de qualquer lado nega), o processo de conteúdo falha fechado — não existe caminho sem isolamento nem gate que aceite qualquer AppContainer. O perfil passou de `Walden.PoC.Conteudo` para `Walden.Conteudo`; o roteiro de validação aponta a pasta do perfil antigo, se deixada na máquina, com o comando de remoção.

**Capabilities mínimas.** A única capability nomeada é `internetClient` (busca e cache de imagens do próprio conteúdo). DLLs de sistema, fontes e o caminho GPU/D3D11 não exigem capability nomeada: dependem das ACEs padrão de ALL APPLICATION PACKAGES. A pasta de instalação e os diretórios de plugins do GStreamer recebem leitura/execução (nunca gravação) da própria interface na abertura e, reversivelmente, pelo roteiro `scripts/validar_appcontainer.ps1`; a IPC segue por identificadores herdados e pelo mecanismo de recuperação do `ipc-channel` (ajuste da PoC, agora padrão). **LPAC não foi adotado**: o conjunto `lpac*` necessário não pode ser mapeado nem confirmado sem a validação em Windows, e o LPAC nega exatamente as ACEs de ALL APPLICATION PACKAGES das quais a renderização do Servo 0.9.0 depende — reavaliar só com execução confirmada.

**Canal de E/S em nome do conteúdo.** O que a interface serve em nome do conteúdo (host offline `midia.walden.invalid`: páginas e mídias embutidas) passou a ser decisão de regra em Blood: `walden_clip_range_v2` (`core/ranges.blood`, chamada por `src/model.rs` e aplicada em `src/network.rs`) devolve `serve`, `first` e `length`; recursos fora da regra são cancelados pela interface, nunca respondidos com corpo vazio nem convertidos em acesso a arquivos. O perfil DPAPI (`%LOCALAPPDATA%\Walden`) continua inteiro no processo da interface, fora do alcance do conteúdo.

**O que foi verificado no sandbox (Linux):** os crates do motor preparam com as âncoras do patch (`python3 -B scripts/motor.py`), 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas. `cargo fmt` e `cargo check` não rodam neste sandbox (sem toolchain Rust) — verificação pendente em Windows, inclusive do novo símbolo `walden_clip_range_v2` na interface C.

**O que falta (execução em Windows x64):** compilar (`.\scripts\preparar.ps1`, `.\scripts\compilar.ps1 -Release -Testes`) e rodar `.\scripts\validar_appcontainer.ps1` com o binário novo: conteúdo dentro do container por padrão, as negações de perfil (leitura e gravação), de gravação na instalação e de execução de programa, e navegabilidade normal (abas, vídeo/PiP, notas). O teste manual de interface com dados fictícios — barra compacta e expandida, janela estreita, escala de tela, teclado, foco, contraste e acentos — está **pendente de execução**. Até essa validação, o resultado da Entrega 2 segue **não confirmado**.

## Histórico com retenção (em validação)

O painel **Histórico** grava os endereços das páginas visitadas, o título da página e a hora da visita em `historico-v1.dat`, na mesma pasta do perfil, com a mesma proteção DPAPI e o mesmo bloqueio de instância. O título pode trazer dado pessoal que o endereço não traz, como o nome de um documento; a recuperação de abas troca o título pelo nome do site. A política de retenção é regra em Blood (`walden_historico_v1`, `core/historico.blood`): a decisão do que sobrevive usa só contagens, sinalizações de endereço e o tamanho estimado por registro — nenhum endereço cruza a fronteira do núcleo. O padrão é manter 90 dias com teto de 5.000 registros; desligar o registro e **Limpar agora** ficam no painel. Endereços com credenciais, consulta ou fragmento nunca são gravados — a mesma elegibilidade da recuperação de abas. Se a leitura do arquivo falhar, a sessão recusa gravar nele, preservando os dados originais.

Dos consertos da revisão: a janela de retenção vive fora do liga/desliga — desligar não a esquece, religar restaura a mesma janela e o expurgo corre ao abrir o navegador e ao mudar a opção, mesmo com o registro desligado (um arquivo sem o campo novo adota os dias gravados). **Limpar agora** apaga só os registros do espaço do painel e remove o arquivo, avisando se a remoção falha; relógio corrigido para trás dobra os tempos gravados ao momento da visita, e a caixa de registro tem rótulo fixo, com a linha da janela só quando ligada.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova e dos casos de rota e lista do painel; `cargo test` dos testes novos (`a_url_with_query_is_never_an_eligible_history_record`, `historico_roundtrip_migrates_missing_fields_and_refuses_broken_archives`, `stale_counts_only_the_records_strictly_older_than_the_cutoff` e `expire_drops_only_what_the_window_already_retires`, em `src/store/historico.rs`); `cargo fmt --check`. O teste manual de interface com dados fictícios — lista antes/depois, barra compacta e expandida, janela estreita, escala de tela, teclado, foco visível, contraste, acentos, textos longos, modo apresentação — está **pendente de execução**. Até essa validação, o resultado do histórico segue **não confirmado**.

## Permissões por origem (em validação)

O Walden passa a ter decisão persistida por origem (`esquema://host:porta`) para as permissões que o motor expõe, com o alcance declarado: no Servo 0.9.0 as APIs de geolocalização, notificações e WebRTC nascem desligadas e o Walden não liga nenhuma — sem pedido não há negação registrada e o painel fica vazio; câmera e microfone nem chegam à regra (o motor abre os fluxos sem consultar o navegador). A decisão é regra em Blood (`walden_permissao_v1`, `core/permissoes.blood`): o host mapeia o recurso do motor para um número, resolve o estado salvo da origem exata e só o veredito volta — a origem nunca cruza a fronteira do núcleo. Sem decisão salva, a resposta é não; a primeira negação fica registrada no perfil (DPAPI) para o painel **⋯ → Opções → Permissões**. Revogar apaga o registro — a página já aberta continua com a resposta até recarregar a aba. As demais features do motor seguem com negação incondicional. Mudanças de decisão de permissão exigem revisão específica do mantenedor.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test` e `cargo test`/`cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova e dos casos de rota e lista do painel; `cargo test` dos testes novos (`profiles_without_permissions_default_to_no_saved_decisions` e `out_of_contract_permission_rules_are_dropped_from_the_profile`, em `src/store.rs`; `only_a_saved_allow_grants_and_unknowns_fail_closed`, em `src/model/permissoes.rs`; `the_newest_decision_for_the_exact_origin_wins` e `the_delegate_denies_without_a_saved_decision_and_allows_only_a_saved_one`, em `src/permissions.rs`) — este último cobre a decisão allow/deny do delegate via plano puro (sem WebView); `cargo fmt --check`. O teste manual de interface com dados fictícios — solicitação de permissão antes/depois, painel com origens, revogação, barra compacta e expandida, janela estreita, escala de tela, teclado, foco visível, contraste, acentos, textos longos, modo apresentação — está **pendente de execução**. Até essa validação, o resultado das permissões por origem segue **não confirmado**.

**Limitação da API (declarada):** o `PermissionRequest` do motor (`embedder_traits`, conferido na fonte publicada do servo 0.9.0) carrega só `feature: PermissionFeature`, sem origem — a única alavanca da API é a URL do topo da aba (`view.url()`). Um pedido disparado por um iframe de outra origem é, portanto, decidido pela origem do topo da aba. Se uma versão futura do motor expuser a origem do requerente, a decisão passa a ser chaveada por ela. Registros fora do contrato (`feature` fora de 1..=4, `state` fora de 1..=2, origem vazia) são descartados com omissão audível na leitura do perfil, e o toggle do painel trata estado fora do contrato como revogação.

## Modo privado por aba (em validação)

A aba privada (`Ctrl+N`) é uma promessa de não persistência: a regra em Blood (`walden_privado_v1`, `core/privado.blood`) recusa, para ela, a cópia de recuperação (contada como omissão audível), o registro no histórico, a entrada em sessão salva e a memória de reabrir aba fechada; o delegate recusa o seletor de arquivos (o único controle do motor que expõe o sistema de arquivos ao conteúdo) e o vídeo flutuante (PiP) não abre — a recusa fica visível na interface. Fechar a aba descarta a marca do host e o webview com ela. O estado da sessão privada é só memória do processo, como a sessão temporária de `Storage::open(None)`: nenhum caminho, nenhum save.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova; `cargo test` dos testes novos (`a_private_tab_refuses_every_persistent_channel_and_fails_closed`, `a_public_tab_keeps_every_behavior_and_closing_discards`, `private_membership_is_memory_only_and_discards_on_close`, `a_private_tab_is_refused_by_the_rule_and_never_reaches_the_copy`, em `src/model/privado.rs` e `src/model/journal.rs`); `cargo fmt --check`.

**Verificação longa (procedimento, não simulável no sandbox):** com o binário novo compilado em Windows x64, monitorar o disco durante todo o passeio em aba privada:

1. Abra uma aba privada (`Ctrl+N`) e anote o identificador do processo de conteúdo correspondente (Gerenciador de Tarefas ou `Get-Process`).
2. Com o [Process Monitor](https://learn.microsoft.com/sysinternals/downloads/procmon) (ou PowerShell com `Get-ChildItem -Recurse` periodizado), filtre por gravura (`WriteFile`, `CreateFile` com acesso de escrita) em `%LOCALAPPDATA%\Walden`, `%LOCALAPPDATA%\Temp` e no diretório temporário do perfil do usuário, sempre para os processos do Walden.
3. Navegue por páginas com mídia (vídeo GStreamer), imagens grandes e recargas, por pelo menos dez minutos, mantendo a aba privada em primeiro plano e em segundo plano.
4. Confira que nenhuma gravação em `%LOCALAPPDATA%\Walden` se origina da aba privada — o perfil só pode ser escrito por ações explícitas de abas comuns (nota, favorito, preferência). Gravações do motor em diretório temporário devem se limitar ao que uma aba comum já produz hoje (`temporary_storage: true`), sem arquivo novo nomeado, sem `perfil-v1.dat`, sem `historico-v1.dat` e sem `recuperacao-v1.dat`.
5. Feche a aba privada e repita a leitura por dez segundos: nenhuma gravação nova deve aparecer em nome dela.
6. Confira a ordem marca-antes-da-primeira-carga: `open_private_tab` (`src/app.rs`) aplica `Action(op::NEW, 0)` e só depois marca o id como privado — confirme (com ponto de interrupção ou log) que a primeira build do webview da nova aba já nasce com `private = 1`. A primeira carga costuma ser `about:blank`, o que contém o dano, mas a ordem é parte da promessa.
7. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado do modo privado segue **não confirmado**. O jar HTTP privado do motor (`create_http_states`) e o `_private_storage_directory` dependem de marcação do webview no lado do motor: o `WebViewBuilder` do servo 0.9.0 não expõe opção privada (verificado na fonte publicada), e a marca atual é do lado do host — é onde ela fica nesta versão: **não há patch do motor na Frente B** (o PR-B4 é o descarte de cookies por troca de espaço, 100% no host, como decidido na revisão da spec de 31/12/2026). A limitação herdada — caches do motor que a marca do host não alcança — é o que os passos acima monitoram.

## Cookies descartados na troca de espaço (em validação)

Com a opção de descarte ligada no painel Espaços (desligada por padrão e guardada no perfil), trocar de espaço pelo painel descarta os jars de cookie do motor em memória. A decisão é da regra Blood `walden_cookies_v1` (`core/cookies.blood`): uma troca real de espaço (1→2, 1→3 e voltas) pedida pelo painel autoriza o descarte dos dois jars — público e privado; evento desconhecido, espaço fora do contrato, troca para o mesmo espaço e movimento de aba entre espaços sem troca pelo painel não descartam nada (falha fechada). O host aplica com a API pública do motor (`Servo::site_data_manager().clear_cookies()`, que limpa os dois jars) e avisa na barra: "Cookies descartados na troca de espaço". Nenhum cookie persiste em disco nesta versão (`temporary_storage`); a limitação declarada é que o descarte é **por troca**, não partição — os espaços compartilham os mesmos cookies sempre, inclusive antes de qualquer troca. O motor não expõe contagens do jar, então o registro auditável é o evento (linha `evento 210` no log do host), não um total de cookies ou bytes.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova; `cargo test` dos testes novos (`a_workspace_switch_discards_both_jars_in_memory`, `an_unknown_event_or_space_fails_closed`, `switching_to_the_same_workspace_discards_nothing`, em `src/model/cookies.rs`); `cargo fmt --check`.

**Verificação do descarte (procedimento, não simulável no sandbox):**

1. Compile e abra o navegador com um perfil descritível e um site de teste que fixe um cookie de sessão visível (por exemplo, um endereço local que registre o valor recebido). Antes da primeira troca, ligue a opção de descarte no painel Espaços — sem ela a troca não descarta nada.
2. Visite o site no espaço Pessoal e anote o estado de sessão do site.
3. Troque para Trabalho e confirme o aviso "Cookies descartados na troca de espaço" e a linha `evento 210` no log. Visite o mesmo site: o estado de sessão deve vir zerado.
4. Torne a fixar o cookie em Trabalho e volte a Pessoal: o estado deve vir zerado de novo — o descarte vale nos dois sentidos.
5. Confirme que nada de cookie foi a disco: nenhuma gravação nova em `%LOCALAPPDATA%\Walden` na troca (o perfil só é escrito por ações explícitas da interface) e nenhum arquivo `cookie_jar.json` em lugar algum.
6. Feche e reabra o navegador sem trocar de espaço: nenhum cookie da sessão anterior deve sobreviver (o jar é só memória; a confirmação do comportamento real de `temporary_storage` — risco R2 — fecha este item).
7. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado do descarte por troca de espaço segue **não confirmado**.

## Exclusão de favorito pelo painel (em validação)

O painel **Favoritos** permite excluir um favorito com confirmação. A decisão é da regra Blood `walden_library_v12` (`core/library.blood`): só o favorito do espaço ativo, existente na lista que o host contou, pode ser removido — favorito de outro espaço, inexistente ou código de edição desconhecido é recusado (falha fechada). O formato do perfil não muda.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` das regras estendidas (`walden_library_v12`, rota do painel 4 e `panel_list` com lista armada; casos novos em `core/library_test.blood`, `core/panel_test.blood`, `core/search_test.blood` e `core/visual_tests.blood`); `cargo test` dos testes novos (`panel_removal_requires_the_same_space_and_an_existing_bookmark` em `src/model/library.rs`, `a_panel_removed_bookmark_stays_removed_across_the_profile_roundtrip` em `src/store.rs`, `panel_bookmark_removal_removes_only_the_active_space_and_preserves_the_others` em `src/interaction_tests.rs`); `cargo fmt --check`.

**Evidências de interface (procedimento em Windows, com dados fictícios; não executado no sandbox):**

1. Com dois favoritos no espaço ativo e um em outro espaço, abra **Favoritos** no trilho lateral: a lista mostra só os favoritos do espaço ativo, cada linha com a ferramenta **Excluir favorito**.
2. Clique em **Excluir favorito**: o botão **Confirmar exclusão** aparece sob a linha; um segundo clique na ferramenta cancela.
3. Confirme: o favorito sai da lista e não volta ao fechar e reabrir o navegador; os favoritos dos demais espaços permanecem.
4. Troque de espaço com uma confirmação armada: a confirmação não atravessa a troca.
5. Repita com a barra compacta e expandida, janela estreita e escala de tela alterada; confira teclado, foco visível, contraste e acentos no novo botão.
6. Com um favorito de título muito longo, a linha e a confirmação de exclusão continuam legíveis; com o **modo apresentação** ativo, a confirmação não chega a aparecer (a regra visual recusa `presentation != 0`).
7. Regressão: a tecla `D` e o botão favorito da barra continuam alternando o favorito da página aberta.
8. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado da exclusão pelo painel segue **não confirmado**.

## Busca padrão configurável (em validação)

As buscas da barra de endereços vão ao mecanismo escolhido em **⋯ → Opções**, seção Busca: **DuckDuckGo (HTML)**, o padrão, ou **DuckDuckGo Lite**. A decisão é da regra Blood `walden_busca_v1` (`core/busca.blood`): id conhecido → usa; id desconhecido → mantém o padrão com omissão audível (falha fechada). A classificação endereço/busca continua sendo decisão exclusiva de `walden_intent_v2` (`core/navigation.blood`), que não muda. O formato do perfil muda por acréscimo: o campo do mecanismo tem valor padrão (`serde(default)`) — perfis escritos antes do recurso abrem com o DuckDuckGo HTML.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova (`walden_busca_v1`; casos em `core/busca_test.blood` e a rota 230 do painel 7 em `core/panel.blood`); `cargo test` dos testes novos (`profiles_without_a_search_engine_open_with_the_default` em `src/store.rs`; `the_configured_engine_changes_only_search_destinations` e a regressão de consulta com acento e caractere especial `address_search_keeps_a_single_query_parameter` em `src/model.rs`; `the_configured_engine_is_decided_by_blood_and_fails_closed` em `src/model/busca.rs`); `cargo fmt --check`; migração de perfil real (perfil antigo sem o campo abre com o padrão) e busca de verdade com os dois mecanismos — só em Windows.

**Evidências de interface (procedimento em Windows, com dados fictícios; não executado no sandbox):**

1. Abra **⋯ → Opções**: a seção Busca mostra as duas escolhas, com a marca na escolhida (DuckDuckGo HTML por padrão).
2. Escolha **DuckDuckGo Lite**, digite uma busca com acento e caractere especial na barra e confirme: a consulta chega ao Lite num único parâmetro `q`.
3. Escolha de volta **DuckDuckGo (HTML)** e repita a busca: o destino volta ao HTML.
4. Feche e reabra o navegador: a escolha permanece; um perfil antigo (sem o campo) abre com o padrão.
5. Endereços completos, host com https e localhost continuam navegando direto com qualquer mecanismo escolhido (kinds 1/2/4 não mudam).
6. Repita com a barra compacta e expandida, janela estreita e escala de tela alterada; confira teclado, foco visível, contraste e acentos nas novas escolhas.
7. Com um texto longo na barra de endereços, a consulta e o resultado continuam legíveis; com o **modo apresentação** ativo, a seção Busca nas Opções continua navegável por teclado.
8. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado da busca configurável segue **não confirmado**.

## Salvar página como imagem (em validação)

O menu da página (botão direito) ganhou **Salvar página como imagem**: a permissão é da regra Blood `walden_pagina_imagem_v1` (`core/pagina_imagem.blood`) — aba comum e viva permite; aba privada nega (nada toca o disco, coerente com o modo privado); estado desconhecido nega em falha fechada — e a captura usa `WebView::take_screenshot` (docs.rs/crate/servo/0.9.0/source/webview.rs: sem rect, a captura é do viewport) com diálogo nativo de salvar. O PNG vai para a pasta escolhida pelo usuário, fora do perfil. **Limitação declarada:** o Servo 0.9.0 não expõe impressão nem PDF (`WebViewDelegate` e a API pública de `WebView` sem `print`/`pdf` — verificado nas fontes publicadas); e a declaração aqui é de **captura do viewport** — a captura de página inteira não foi alegada e só se confirma no procedimento abaixo (contingência R5 da spec).

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova (`walden_pagina_imagem_v1`; casos em `core/pagina_imagem_test.blood` e o item 240 do menu da página em `core/domain_menu.blood`); `cargo test` dos testes novos (`the_command_in_a_private_tab_is_refused_by_the_rule`, `an_unknown_state_fails_closed`, `the_export_lands_on_the_chosen_path_and_never_in_the_profile` e `the_suggested_name_stays_a_valid_windows_file_name`, em `src/model/pagina_imagem.rs`); `cargo fmt --check`; o comportamento real do `take_screenshot` (viewport vs página inteira, zoom/HiDPI, página escura) — só em Windows.

**Evidências de interface (procedimento em Windows, com dados fictícios; não executado no sandbox):**

1. Abra uma página comum e clique com o botão direito: o menu mostra **Salvar página como imagem** como último item.
2. Escolha o comando: o diálogo nativo "Salvar como" abre com o nome sugerido a partir do título da página, filtro "Imagem PNG" e extensão `.png` pré-preenchidas.
3. Salve: o PNG aparece na pasta escolhida; nenhuma gravação nova aparece em `%LOCALAPPDATA%\Walden`.
4. Cancele o diálogo: nada é gravado e nenhum aviso aparece.
5. Em uma página longa, com zoom alterado e escala de tela (HiDPI) diferente, repita: o PNG deve refletir o viewport — se o que aparece for a página inteira rolada, atualize a declaração desta seção com evidência (R5).
6. Repita em uma página escura: confira se o PNG preserva o tema.
7. Em uma aba privada (`Ctrl+N`): o comando é recusado com o aviso "O modo privado não salva páginas como imagem." e nada é gravado.
8. Repita com a barra compacta e expandida, janela estreita; confira teclado, foco visível, contraste e acentos no item novo do menu.
9. Com um título de página muito longo, o nome sugerido e o item do menu continuam legíveis; com o **modo apresentação** ativo, repita o comando e registre o observado — o menu da página não consulta `presentation` (`domain_menu`, `core/domain_menu.blood`).
10. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado da captura segue **não confirmado**.

## Downloads indisponíveis com aviso (em validação)

Navegações da própria aba que parecem download são recusadas com o aviso **“Downloads indisponíveis nesta versão.”** em vez de página vazia. A decisão é da regra Blood `walden_download_v1` (`core/download.blood`): quadro principal com sinal de extensão de download nega com motivo nomeado; quadro principal sem sinal navega como antes; navegação de quadro embutido passa intacta (só o quadro principal é avaliado); esquema não web segue o comportamento existente; estado desconhecido nega em falha fechada. O sinal vem de uma lista conservadora de extensões mantida no host (`src/model/download.rs`): instaladores e pacotes (exe, msi, msix, msp, bat, cmd), arquivos compactados (zip, rar, 7z, gz, tgz, bz2, xz, tar) e imagens de disco (iso, dmg, apk) — páginas comuns (html, png, pdf, mp4) nunca recebem o sinal. **Limitação declarada:** o Walden não baixa arquivos nesta versão — o motor Servo 0.9.0 não expõe callback de download (`WebViewDelegate` e `EmbedderMsg` completos sem download; `Content-Disposition` é cabeçalho de resposta e invisível ao embedder — verificado nas fontes publicadas), e salvar bytes exigiria reimplementar a rede no aplicativo, rejeitável.

**O que foi verificado no sandbox (Linux):** 72 testes Python dos scripts, `python -B scripts/revisar.py --indice` sem alertas, `git diff --cached --check`. `blood check`/`blood test`, `cargo test` e `cargo fmt --check` não rodam neste sandbox (sem toolchain Windows; `.obvious/obvious.md`).

**O que falta (execução em Windows x64):** `blood check` e `blood test` da regra nova (`walden_download_v1`; casos em `core/download_test.blood`); `cargo test` dos testes novos (`the_download_navigation_is_refused_with_the_named_reason`, `ordinary_navigation_is_unchanged`, `the_host_extension_list_is_covered_by_the_rule_cases` e `an_unknown_state_fails_closed`, em `src/model/download.rs`); `cargo fmt --check`; o comportamento real do motor ao recusar a navegação e os falsos positivos da heurística em sites reais — só em Windows.

**Evidências de interface (procedimento em Windows, com dados fictícios; não executado no sandbox):**

1. Numa página de testes local, clique num link cujo endereço termina em `.zip`: o aviso “Downloads indisponíveis nesta versão.” aparece e o navegador permanece na página anterior — nenhuma página vazia, nenhum arquivo gravado.
2. Clique num link de página comum (`pagina.html`) servido no mesmo site: a navegação acontece como antes (sem aviso).
3. Navegue a um endereço com extensão de download dentro de um quadro embutido (`iframe`): o quadro navega sem aviso — só o quadro principal é avaliado.
4. Clique num link de download real na internet (por exemplo, o instalador de outra ferramenta): registre o que o motor faz após a recusa e se o aviso aparece uma única vez.
5. Use sites reais que servem páginas por URLs com extensão (relatórios `.zip`-like, rotas de aplicação) e registre os falsos positivos da heurística: se forem intoleráveis, o recurso se reduz ao aviso sem heurística — ou à limitação declarada —, decisão registrada do mantenedor.
6. Repita com a barra compacta e expandida, janela estreita e escala de tela alterada; confira teclado, foco visível, contraste e acentos no aviso.
7. Com um endereço de download muito longo, o aviso continua legível; com o **modo apresentação** ativo, repita o clique no link `.zip` e registre o observado — nem a regra de download nem a recusa do host consultam `presentation`.
8. Registre o resultado nesta seção, com data e versão do binário.

Até essa execução, o resultado do consentimento de navegação suspeita segue **não confirmado**.
