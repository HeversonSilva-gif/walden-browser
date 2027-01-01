# Primeiros passos com o Walden

A alpha para Windows x64 é destinada a testes. Experimente os exemplos locais antes de abrir sites. Evite contas reais, senhas e dados pessoais. Leia os [limites de segurança](../SECURITY.md).

## Abrir o portátil no Windows x64

1. Na [release 0.2.5 alpha](https://github.com/HeversonSilva-gif/walden-browser/releases/tag/v0.2.5-alpha), baixe **Walden-0.2.5-alpha-windows-x64.zip** e a soma correspondente, com final `.zip.sha256`.
2. No PowerShell, na pasta do download, execute `Get-FileHash -Algorithm SHA256 .\Walden-0.2.5-alpha-windows-x64.zip`. Compare o resultado com o primeiro campo do arquivo de soma. Se houver diferença, descarte o download.
3. Extraia a pasta inteira em um diretório vazio e gravável pela sua conta. Abra **Walden.exe** na raiz da pasta Walden. Mantenha a pasta `versoes` ao lado dele. Preserve uma eventual cópia anterior em outra pasta.

O Walden não altera o navegador padrão. O ZIP contém o iniciador e as bibliotecas. Os arquivos `.tar.gz` e `.json` separados na release servem ao atualizador. O iniciador não possui assinatura Authenticode. A soma permite conferir o download. Veja também [como compilar o código](DESENVOLVIMENTO.md).

## Uma nota no tempo do vídeo

1. Abra **⋯ → Os anéis de Saturno**. É um dos dois vídeos locais de demonstração.
2. Clique com o botão direito no vídeo e escolha **Abrir em Picture-in-Picture**. Mova a janela pela barra de título e arraste as bordas para redimensionar.
3. Feche a janela flutuante para devolver o vídeo à aba. No menu do vídeo, escolha **Anotar este momento**.
4. Escreva uma nota e pressione <kbd>Ctrl</kbd> + <kbd>Enter</kbd>. Depois, clique em **Retomar** para voltar ao trecho.

![O vídeo de Saturno ao lado de uma nota com o instante marcado e a ação Retomar](interface/notas.png)

O limite é de **25 janelas PiP** entre todos os espaços. O desempenho depende do computador e de cada vídeo. Players próprios, DRM, determinados codecs e vídeos em frames de outros sites podem impedir a reprodução ou o destaque.

## Escolha o que fica à vista

| Para fazer isso | Use |
| --- | --- |
| Deixar mais espaço para a página | <kbd>Ctrl</kbd> + <kbd>B</kbd> alterna entre ícones e títulos. Você também pode arrastar a borda da barra lateral. |
| Separar pesquisas | Organize abas, notas e favoritos em Pessoal, Trabalho e Estudos. |
| Parar e continuar mais tarde | Salve uma sessão. Você pode restaurar tudo ou revisar as páginas e usar **Restaurar seleção**. A aba ativa abre primeiro. As demais ficam em espera até o primeiro acesso. |
| Reduzir o trabalho em segundo plano | Abra **⋯ → Recursos e abas** e suspenda uma página inativa. A aba será recarregada ao voltar. Salve formulários antes de suspender. |
| Buscar uma referência | <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>K</kbd> procura nas abas, notas e favoritos do espaço atual. |
| Revisitar uma página | Abra **⋯ → Histórico** e clique no endereço visitado. |
| Excluir um favorito | Abra **Favoritos** no trilho lateral e use **Excluir favorito** na linha do favorito; confirme na sequência. A exclusão vale só para o espaço atual. |
| Localizar texto na página | <kbd>Ctrl</kbd> + <kbd>F</kbd> abre a busca local. Com o painel aberto, use <kbd>F3</kbd> para avançar e <kbd>Shift</kbd> + <kbd>F3</kbd> para voltar. |
| Apresentar a tela | O modo apresentação oculta títulos, endereços já abertos e painéis pessoais. A página, os vídeos e o que você digitar continuam visíveis. |

<details>
<summary><strong>Ver a barra expandida</strong></summary>

![Walden com a lista vertical de abas, sessões e favoritos](interface/expanded.png)

</details>

<details>
<summary><strong>Outros atalhos</strong></summary>

| Ação | Atalho |
| --- | --- |
| Nova aba, fechar e reabrir | `Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T` |
| Nova aba privada | `Ctrl+N` |
| Alternar abas | `Ctrl+Tab`, `Ctrl+Shift+Tab` |
| Mover a aba ativa | `Ctrl+Shift+PageUp`, `Ctrl+Shift+PageDown` |
| Conferir o uso de RAM e CPU | `Shift+Esc` |
| Editar o endereço ou pesquisar | `Ctrl+L` ou `Ctrl+K` |
| Abrir as notas e salvar uma nota | `Ctrl+Shift+N` e `Ctrl+Enter` |
| Adicionar ou remover favorito | `Ctrl+D` |
| Abrir o agente | `Ctrl+Shift+A` |
| Recarregar, voltar e avançar | `F5`, `Alt+←` e `Alt+→` |
| Aumentar, diminuir e restaurar o zoom | `Ctrl++`, `Ctrl+−` e `Ctrl+0` |
| Alternar foco e sair de um modo | `F11` e `Esc` |

</details>

## Recuperar abas depois de uma falha

Em **Sessões**, escolha **Configurar recuperação** e leia a confirmação. A opção começa desligada e vale para todos os espaços. Se houver uma cópia após uma interrupção, revise as páginas recuperadas antes de abri-las. Ao sair normalmente, o Walden limpa a lista de recuperação. Para voltar mais tarde de propósito, salve uma sessão.

A cópia comporta até 256 endereços HTTP ou HTTPS sem credenciais, consulta ou fragmento. Ela preserva a ordem e as abas fixadas. Formulários, rascunhos e os últimos segundos de alterações podem se perder. Mesmo um endereço sem parâmetros pode conter informações pessoais no caminho.

## Histórico das páginas

Abra **⋯ → Histórico** para ver, do mais recente para o mais antigo, as páginas que este espaço visitou. Clique em um registro para voltar à página. Cada registro guarda o endereço, o título da página e a hora da visita — o título pode trazer dado pessoal que o endereço não traz, como o nome de um documento. A lista aceita só endereços HTTP ou HTTPS sem credenciais, consulta ou fragmento — a mesma elegibilidade da recuperação de abas, que troca o título pelo nome do site — e fica somente neste computador, protegida pela sua conta do Windows.

A retenção padrão mantém os registros por 90 dias, com teto de 5.000 no total. No painel, desligue **Registrar páginas visitadas** para parar de gravar, escolha **Manter por** entre as janelas disponíveis ou use **Limpar agora** para apagar os registros deste espaço. O que já passou da janela sai quando você reabre o navegador, muda a opção ou visita uma página — com o registro desligado, a escolhida continua apagando.

## Permissões das páginas

O Walden tem painel de permissões por origem (**⋯ → Opções → Permissões**) e a decisão é regra no núcleo, mas, nesta versão, nenhuma API de permissão do motor está ligada: no Servo 0.9.0, geolocalização, notificações e WebRTC nascem desligados, e o Walden não liga nenhuma delas. Na prática, as páginas não chegam a pedir — o painel fica vazio, e não há decisão para alternar nem para revogar. Câmera e microfone nem chegariam à regra: o motor abre esses fluxos sem consultar o navegador. Oferecer alguma dessas APIs é uma decisão ainda em aberto do projeto.

Quando existir alguma decisão salva, ela vale para a origem exata (por exemplo, `https://exemplo.org:8443` — trocar de porta é trocar de decisão) e para os três espaços. Uma decisão nova ou revogada alcança as páginas quando elas pedem de novo — a página já aberta só recebe a resposta nova ao recarregar a aba.

Os demais pedidos do motor (armazenamento, MIDI, Bluetooth e outros) continuam negados incondicionalmente e não aparecem no painel.

## Mecanismo de busca

As buscas confirmadas na barra de endereços vão ao mecanismo escolhido em **⋯ → Opções**, seção Busca: **DuckDuckGo (HTML)** (padrão) ou **DuckDuckGo Lite**. A consulta digitada sai da máquina em qualquer escolha — o que muda é para qual endereço ela vai. A escolha fica salva no perfil protegido, e um id desconhecido volta ao padrão com um aviso no diagnóstico.

## Salvar a página como imagem

No menu da página (botão direito), **Salvar página como imagem** grava um PNG do que está visível na aba — você escolhe a pasta no diálogo do Windows, e o navegador não guarda o arquivo no perfil. Em aba privada o comando é recusado com um aviso: nada toca o disco.

Limitações desta versão, do motor Servo 0.9.0: não há impressão nem PDF (o comando não existe no motor), e o PNG captura o **viewport** — a parte visível da página — não a página inteira rolada. PNG não é PDF: se você precisa de um documento paginado, esta versão ainda não oferece; quando o motor expor impressão, o recurso pode virar outra proposta.

## Baixar arquivos

O Walden não baixa arquivos nesta versão: o motor Servo 0.9.0 não expõe download ao aplicativo (o comando não existe no motor), e reimplementar a rede por conta do navegador não é uma troca aceitável. Quando um link parece de download — pela extensão do endereço, limitada a instaladores, pacotes e arquivos compactados — e a navegação vem da própria aba (não de um quadro embutido na página), o Walden recusa a navegação e mostra o aviso **“Downloads indisponíveis nesta versão.”** em vez de uma página vazia ou de uma falha silenciosa. A recusa é por padrão, mas não prende: **abrir o MESMO endereço de novo** passa, com o aviso **“Extensão de download: abrindo por ser a segunda tentativa — o Walden não salva arquivos.”** — a saída para quando a extensão era de uma página comum (um endereço do GitHub, por exemplo, pode carregar a extensão no caminho sem ser download). O Walden continua sem ler nem salvar byte nenhum em nenhuma das tentativas. A decisão é da regra Blood `walden_download_v1` (`core/download.blood`). Se o endereço recusado era mesmo uma página e a segunda tentativa também errar, informe o site ao relato do projeto — o aviso é uma heurística, e ela pode errar.

## Modo privado por aba

Pressione <kbd>Ctrl</kbd> + <kbd>N</kbd> para abrir uma aba privada. Na lista de abas, ela mostra o ícone de privacidade e anuncia o status **Privada** para leitores de tela; uma aba fixada continua com o ponto de fixação.

A promessa é de não persistência: enquanto a aba privada estiver aberta, o Walden não grava nada dela no perfil —

- ela **não entra no histórico** (nada aparece em ⋯ → Histórico);
- ela **não entra na cópia de recuperação** de abas, nem pode ser recuperada depois de fechar;
- ela **não entra em sessão salva** nem na lista de reabrir aba fechada (<kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>T</kbd>);
- o **seletor de arquivos** é recusado — páginas da aba privada não alcançam o sistema de arquivos;
- o **vídeo flutuante (PiP) não abre** — o Walden avisa e devolve o vídeo à aba.

Fechar a aba apaga o que a interface controla: nada dela fica no histórico, na cópia de recuperação, na sessão salva ou na lista de reabrir aba fechada, e nada vai para `%LOCALAPPDATA%\Walden` além do que as abas comuns e as suas escolhas explícitas gravam. **Nesta versão, porém, o modo privado não isola dados do motor** — cookies, armazenamento e cache são os mesmos das abas comuns. Um site aberto na aba privada encontra a conta já aberta nas outras, e um login feito nela continua valendo depois que ela fecha: o motor (Servo 0.9.0) não oferece opção de navegação privada ([relatório de validação](../VALIDACAO.md#modo-privado-por-aba-em-validação)). Ao abrir a aba, o Walden avisa sobre esse limite. Ainda assim, o Walden é uma alpha: evite contas reais e dados pessoais também no modo privado.

## Cookies e a troca de espaços

Os cookies não têm partição por espaço nesta versão: o motor guarda um par de jars em memória (público e privado) que é **um conjunto só** — os três espaços compartilham os mesmos cookies, antes e depois de qualquer troca. As abas do outro espaço seguem vivas em segundo plano: com o webmail da conta A aberto no Pessoal, entrar na conta B no Trabalho faz a aba do Pessoal passar a agir como conta B.

O que a troca de espaço pode fazer é **descartar** os jars em memória — e só se você ligar a opção **Descartar cookies em memória ao trocar de espaço** no painel Espaços. Ela nasce **desligada**, e o Walden pede confirmação antes de cada troca: o aviso diz que você vai sair das contas abertas em todos os espaços. A decisão é da regra `walden_cookies_v1` (`core/cookies.blood`) e a aplicação fica no host, sem alteração no motor. Nenhum cookie vai a disco nesta versão.

O descarte alcança **só os cookies**. Não são limpos: `localStorage` (onde muitos sites guardam o login — a conta pode continuar aberta mesmo depois do descarte), `sessionStorage`, IndexedDB, o cache HTTP e a autenticação HTTP.

## Quando o computador ficar lento

Pressione **Shift + Esc** ou abra **⋯ → Recursos e abas**. A RAM privada indica quanto da memória física é de uso exclusivo do aplicativo e dos seus processos diretos de conteúdo. A CPU mostra a fração da capacidade total do computador ocupada por esse grupo. O iniciador do portátil e o Ollama ficam fora da conta. A primeira leitura de CPU requer duas amostras. Ela recomeça se um processo mudar. Feche o painel com **Esc**.

![Leitura de RAM e CPU no painel Recursos](interface/recursos.png)

Abra **Uso do computador** para conferir a RAM ainda disponível no Windows e a CPU total no mesmo intervalo. O total inclui o Walden. Por exemplo, se o painel mostrar 4% para o Walden e 40% para o computador, os demais processos e o sistema usam cerca de 36 pontos percentuais. Para ver quais são, abra o Gerenciador de Tarefas do Windows com **Ctrl + Shift + Esc**. O Walden não salva essas leituras no perfil.

Para liberar memória, salve qualquer trabalho em andamento, troque de aba e escolha **Suspender** na página que pode ser recarregada. O conteúdo não salvo se perde. A aba ativa e os vídeos flutuantes ficam protegidos dessa ação. Se a meta é trabalhar com muitas referências, salve uma sessão e reabra só as que precisar. Veja [quanto a suspensão economizou com cinco páginas de teste](../VALIDACAO.md#suspensão-de-abas).

Para entender o peso dos outros navegadores abertos, use o [diagnóstico local de CPU e RAM](../bench/README.md#o-que-está-consumindo-meu-computador-agora). Uma leitura com as suas abas ajuda a investigar a lentidão do computador. Para ver como os navegadores executam a mesma tarefa, consulte o [comparativo controlado](../COMPARATIVO.md).

## IA local e privacidade

O agente é opcional. Com o [Ollama](https://ollama.com/) em execução, informe o nome de um modelo local já instalado, conforme `ollama list`. Se quiser incluir um trecho da página, selecione o texto, autorize uma leitura e confira a prévia antes de enviar. O agente não tem controle sobre o navegador.

- **Dados locais.** O Windows protege o perfil com DPAPI no contexto da sua conta. Rascunhos não salvos ficam na memória. Os espaços separam a organização das abas; com a opção de descarte ligada no painel Espaços (desligada por padrão e guardada no perfil), os cookies em memória são descartados a cada troca de espaço feita pelo painel, e nada deles vai a disco.
- **Conexões.** As buscas confirmadas na barra de endereços usam o DuckDuckGo. O agente consulta o Ollama local quando você envia uma pergunta. A busca interna do espaço usa os dados locais.
- **Proteção de rede.** O escudo usa [adblock-rust](https://github.com/brave/adblock-rust) e uma [lista reduzida de regras](../assets/filtros.txt). A cobertura é parcial. Não há filtros cosméticos nem atualização automática dessas listas.

## Atualizar uma cópia portátil

O pacote portátil pode verificar e preparar atualizações em segundo plano. Escolha **⋯ → Atualizações** para conferir o canal, verificar agora ou desligar o download automático. Depois de preparada, a nova versão será testada na próxima abertura. Salve formulários e notas antes de escolher reiniciar.

![Painel de atualizações do portátil com o canal GitHub Releases e o controle de download automático](interface/atualizacoes.png)

Veja [como funcionam as assinaturas, o canal do GitHub e a recuperação](../ATUALIZACOES.md).
