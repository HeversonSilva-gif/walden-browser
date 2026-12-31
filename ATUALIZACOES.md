# Atualizações do Walden

O canal **alpha** usa pacotes assinados para Windows x64. O repositório do projeto é [HeversonSilva-gif/walden-browser](https://github.com/HeversonSilva-gif/walden-browser). Tornar o código público ou enviar commits para `main` não distribui uma atualização. A configuração e o empacotamento descritos aqui não publicam arquivos no GitHub.

## Para quem usa o portátil

Abra **⋯ → Atualizações**. O painel mostra o canal, a versão e o resultado da verificação. **Verificar agora** também prepara o download se houver uma versão válida. Você pode desativar a verificação automática sem perder a opção manual.

Com a opção automática ligada, o núcleo Blood agenda uma consulta 30 segundos após a abertura se ela estiver pendente. Depois, o intervalo é de 12 horas. O programa precisa estar aberto, com o perfil gravável. Não há serviço de sistema, tarefa agendada nem reinício obrigatório. O binário de desenvolvimento e os processos de conteúdo não consultam releases.

Quando o pacote fica pronto, termine seu trabalho e feche o navegador normalmente. Também é possível escolher **Reiniciar e atualizar** e confirmar. Guarde as sessões, os formulários e as notas em edição antes de reiniciar. O teste da versão candidata usa uma página de demonstração local e um perfil descartável. Se falhar, o iniciador mantém a versão anterior e sinaliza a recuperação.

A versão 0.1.0 não tinha iniciador. Para migrar dela, feche o programa e extraia o novo portátil em outra pasta, sem mesclar as DLLs. O perfil do Windows fica em local separado.

### Isolamento do conteúdo

Os processos que renderizam páginas nasceram, desde esta versão, dentro de um AppContainer do Windows: não leem o perfil (protegido pela DPAPI), não gravam na pasta de instalação e não iniciam programas; o que a interface serve em nome deles é decisão do núcleo Blood. A validação completa em Windows x64 está registrada em [VALIDACAO.md](VALIDACAO.md).

### Navegação a destinos locais recusada

Digitar ou seguir um link para um endereço local — `127.0.0.1`, `localhost`, faixas privadas como `192.168.*`, link-local, nomes `.localhost` e `.local` — não abre página: a navegação de topo é recusada com o aviso **“Por segurança, o Walden não abre endereços locais.”** A decisão é da regra Blood `walden_destino_local_v1` (`core/destino_local.blood`), que recusa destinos locais em **qualquer porta**, inclusive quando a própria página aberta também é local — nenhuma página da internet precisa falar com serviços da sua máquina. O escudo de sub-recursos (anúncios e destinos locais em quadros embutidos) segue como estava. O agente local continua consultando o modelo pela interface do navegador, sem navegação. A decisão de revisar e mesclar continua do mantenedor.

### Trecho da aba privada não vai ao agente

Em aba privada, o texto selecionado na página não é enviado ao agente local: a decisão é da regra Blood `walden_privado_v1` (`core/privado.blood`), que ganhou o tipo `KIND_AGENT` para o canal do agente. O aviso **“Trecho não enviado em aba privada.”** nomeia o que aconteceu, o painel do agente continua aberto e a pergunta sem trecho funciona normalmente. Nenhuma das proteções existentes do modo privado mudou. A decisão de revisar e mesclar continua do mantenedor.

### Aba privada marcada antes da criação, restauração recusada nela

A aba nasce marcada como privada **antes** de qualquer efeito da criação: o histórico, a cópia de recuperação e os demais canais consultam a marca já no instante em que a aba aparece, não depois. E a restauração de uma sessão salva não corre com aba privada ativa — a decisão é da regra Blood `walden_privado_v1` (`core/privado.blood`, tipo `KIND_RESTORE`), com o aviso **“O modo privado não restaura sessões.”** Em aba comum nada muda. A decisão de revisar e mesclar continua do mantenedor.

### Histórico sem linhas repetidas e teto de permissões avisado

Visitar de novo uma página não empilha linhas no painel **⋯ → Histórico**: dos registros que dividem o mesmo espaço e endereço, fica só o mais recente — a visita nova toma o lugar da antiga. O mesmo endereço em espaços diferentes continua com uma linha em cada, porque a lista é por espaço. Nada muda no formato de `historico-v1.dat` nem na política de retenção, que segue decisão da regra Blood `walden_historico_v1` (`core/historico.blood`).

Quando o painel de permissões atinge o teto de 500 decisões registradas — a proteção do perfil contra origens que pedem permissão em excesso —, as negações novas deixam de ser registradas e o aviso aparece **uma única vez**, não a cada descarte. Revogar uma decisão no painel **⋯ → Opções → Permissões** libera espaço e o registro volta; se o teto for atingido de novo depois disso, o aviso reaparece. Nenhum formato de arquivo muda — `perfil-v1.dat` continua lendo o que as versões em uso gravaram. A decisão de revisar e mesclar continua do mantenedor.

### Histórico com retenção

O painel **⋯ → Histórico** passa a registrar os endereços visitados por espaço, sem consultas nem fragmentos, em `historico-v1.dat` — a mesma pasta, a mesma proteção DPAPI e o mesmo bloqueio de instância do perfil. A política de retenção (90 dias e 5.000 registros por padrão, com opt-out no painel) é regra em Blood; a interface só aplica. A decisão de revisar e mesclar continua do mantenedor.

### Permissões por origem

As quatro permissões expostas — câmera, microfone, notificações e geolocalização — passam a ter decisão persistida por origem (`esquema://host:porta`), decidida pela regra Blood `walden_permissao_v1` (`core/permissoes.blood`): sem decisão salva, a resposta é não. A primeira negação de uma origem aparece no painel **⋯ → Opções → Permissões**, onde é possível permitir, negar de novo ou revogar; a decisão vive no perfil protegido pela DPAPI. As demais features do motor seguem com negação incondicional. Mudanças de decisão de permissão exigem revisão específica do mantenedor, declarada como pré-condição no PR. A decisão de revisar e mesclar continua do mantenedor.

### Modo privado por aba

`Ctrl+N` abre uma aba privada, com o ícone de privacidade e o status "Privada" na lista de abas. A promessa é de não persistência, decidida pela regra Blood `walden_privado_v1` (`core/privado.blood`) e aplicada pela interface: a aba privada não entra no histórico, na cópia de recuperação, em sessão salva nem na lista de reabrir aba fechada; o seletor de arquivos é recusado e o vídeo flutuante (PiP) não abre. Fechar a aba descarta a sessão dela. Nada do que a aba privada carrega vai para o perfil; a validação completa em Windows x64 (monitoramento de disco durante a navegação) está registrada em [VALIDACAO.md](VALIDACAO.md).

### Cookies descartados na troca de espaço

Trocar de espaço descarta os jars de cookie do motor em memória — os jars público e privado são limpos pela API pública do motor (`Servo::site_data_manager().clear_cookies()`) e nenhum cookie persiste em disco nesta versão. A decisão é da regra Blood `walden_cookies_v1` (`core/cookies.blood`); a aplicação, do host. A limitação é declarada no [guia](docs/GUIA.md#cookies-e-a-troca-de-espacos): o descarte é por troca, não partição — até a primeira troca da sessão, os espaços compartilham os mesmos cookies. A hipótese de partição por `CookieStoreId` foi refutada nas fontes do servo 0.9.0 e a abordagem de patch do motor foi abandonada nesta frente. A decisão de revisar e mesclar continua do mantenedor.

### Exclusão de favorito pelo painel

O painel **Favoritos** (trilho lateral) passa a permitir excluir um favorito: a ferramenta **Excluir favorito** na linha arma a exclusão e o botão **Confirmar exclusão** conclui — o mesmo ciclo das notas e das sessões salvas. A decisão é da regra Blood `walden_library_v12` (`core/library.blood`, extensão versionada da `walden_library_v11`): só o favorito do espaço ativo, identificado pelo índice original no perfil, pode ser removido; favorito de outro espaço, inexistente ou código de edição desconhecido é recusado (falha fechada). O formato do perfil não muda — o favorito já era um `Link` por espaço, e a exclusão não o traz de volta após reabrir o navegador. A decisão de revisar e mesclar continua do mantenedor.

### Busca padrão configurável

As buscas confirmadas na barra de endereços passam a usar o mecanismo escolhido no painel **⋯ → Opções**, na seção Busca: **DuckDuckGo (HTML)**, o padrão de sempre, ou **DuckDuckGo Lite**. A escolha fica no perfil protegido pela DPAPI (campo com valor padrão — perfis escritos antes do recurso abrem com o DuckDuckGo HTML) e a decisão é da regra Blood `walden_busca_v1` (`core/busca.blood`): id conhecido → usa; id desconhecido → mantém o padrão com omissão audível (falha fechada). A classificação entre endereço e busca continua sendo decisão exclusiva de `walden_intent_v2` (`core/navigation.blood`), que não muda. A consulta digitada continua saindo da máquina — vai agora ao mecanismo escolhido em vez de sempre ao DuckDuckGo HTML. A decisão de revisar e mesclar continua do mantenedor.

### Salvar página como imagem

O menu da página (botão direito) ganhou **Salvar página como imagem**: um PNG vai para a pasta escolhida no diálogo nativo "Salvar como" do Windows — fora do perfil (`%LOCALAPPDATA%\Walden`); em aba privada o comando é recusado com um aviso. A permissão é regra em Blood (`walden_pagina_imagem_v1`, `core/pagina_imagem.blood`): aba comum e viva permite; aba privada nega (nada toca o disco); estado desconhecido nega em falha fechada. Limitações declaradas do motor Servo 0.9.0: não há impressão nem PDF (o comando não existe no motor), e o PNG cobre o viewport — o que está visível na aba — não a página inteira rolada; PNG não é PDF. A decisão de revisar e mesclar continua do mantenedor.

### Downloads indisponíveis com aviso

O Walden não baixa arquivos nesta versão: o motor Servo 0.9.0 não expõe callback de download ao aplicativo (verificado nas fontes publicadas), e o cabeçalho de resposta que marca um download é invisível ao embedder. O que muda nesta versão: navegações da própria aba que parecem download — pela extensão do endereço, numa lista conservadora de instaladores, pacotes e arquivos compactados mantida no host — são recusadas pela regra Blood `walden_download_v1` (`core/download.blood`) com o aviso “Downloads indisponíveis nesta versão.” em vez de página vazia; navegações de quadros embutidos e esquemas não web seguem o comportamento de antes. Nenhum byte é salvo nem por esta versão nem por conta do aplicativo. Se a validação em Windows mostrar falsos positivos intoleráveis, o recurso se reduz ao aviso sem heurística — ou à limitação declarada —, decisão do mantenedor. A decisão de revisar e mesclar continua do mantenedor.

### De onde vêm os pacotes

| Configuração do portátil | Comportamento |
| --- | --- |
| `canal.json` assinado ao lado de `Walden.exe` | Consulta as [releases públicas](https://docs.github.com/en/rest/releases/releases) do repositório vinculado, sem credenciais. A conexão informa ao GitHub o endereço IP e o identificador do atualizador. Não inclui abas, perfil ou notas. |
| Sem `canal.json` | O atualizador consulta apenas a pasta `atualizacoes` da instalação. Para testar um pacote local, coloque ali o arquivo compactado e o manifesto correspondente. |
| Assinatura ou formato do canal inválido | A consulta é interrompida. A origem não é trocada automaticamente. |

Um canal válido sem release compatível mostra **Sem pacote disponível**. O verificador considera até 30 releases recentes e escolhe a maior versão numérica publicada com a tag `vX.Y.Z-alpha` e os dois arquivos esperados já enviados. Ignora rascunhos. A API é consultada por HTTPS. Os endereços dos [arquivos de release](https://docs.github.com/en/rest/releases/assets) são reconstruídos a partir do repositório assinado, da tag e do nome fixado. Redirecionamentos de arquivos são limitados aos hosts do GitHub previstos em [source.rs](updater/src/source.rs).

## O que é verificado

1. O iniciador contém a chave pública. Verifica a assinatura Ed25519 sobre os bytes do conteúdo do manifesto, além do esquema, produto, canal, plataforma, versão e prazo. Uma versão inferior é recusada. A candidata vence 90 dias após a assinatura. Há uma tolerância de uma hora para relógio adiantado no publicador.
2. O download é gravado em arquivo temporário, com limite de 320 MiB. O tamanho e o SHA-256 precisam coincidir com os campos assinados. O pacote pode conter até 1.500 arquivos e 768 MiB descompactados.
3. A extração usa uma pasta temporária no mesmo volume. Nomes, ordem, tipos, tamanhos e hashes individuais precisam coincidir com o inventário. Caminhos absolutos, atalhos de diretório, entradas duplicadas e links não fazem parte do formato.
4. A versão validada passa a ocupar uma pasta própria. Uma trava serializa alterações. O estado é gravado por substituição de arquivo. Uma instalação já aberta continua com seus próprios arquivos.
5. Na próxima abertura, o iniciador confere novamente o conteúdo da candidata e executa `WaldenApp.exe --check-install`. A troca exige saída com sucesso e o marcador da versão exata em até 50 segundos. O teste inicializa o motor, renderiza a página local e confere o bloqueio de um recurso sintético.
6. Se a candidata falhar, a versão que funcionava continua ativa. A mesma versão com falha não é tentada de novo automaticamente. Se o executável ativo sumir, o iniciador verifica a versão anterior antes de tentar recuperá-la.

O iniciador 0.2.5 verifica a assinatura, os caminhos, os tamanhos e o SHA-256 dos arquivos da versão a cada abertura. Lê os arquivos em blocos de até 64 KiB. Isso acrescenta leitura de disco e tempo de CPU à inicialização. Um arquivo alterado, ausente ou extra impede usar aquela cópia. Se houver uma versão anterior, ela precisa passar pela mesma verificação. Se nenhuma estiver íntegra, extraia um novo portátil de uma fonte confiável em uma pasta vazia.

A expiração para atualização não desativa uma instalação existente. O mecanismo preserva as pastas antigas e pode consumir espaço em disco. Uma atualização de conteúdo não substitui o iniciador antigo. Para usar a verificação em toda abertura, extraia o portátil completo com o novo **Walden.exe**.

A assinatura cobre o pacote do programa. A primeira distribuição do iniciador, sua substituição e a troca da chave pública ainda exigem um novo portátil obtido por um canal confiável. Não há certificado Authenticode, rotação automática de chaves ou implementação integral de [TUF](https://theupdateframework.github.io/specification/latest/). A recuperação cobre a inicialização e a validação dos componentes, sem garantia de detectar falhas de uso posteriores.

## Empacotamento local

Quem deseja apenas compilar e executar pode seguir o [guia de compilação](docs/DESENVOLVIMENTO.md). Esta etapa é para quem mantém uma distribuição e já possui a chave correspondente. O publicador é uma ferramenta separada e não é incluído no portátil.

Use uma sessão nova do PowerShell e uma pasta de compilação exclusiva fora do perfil do Windows e do projeto. O modo de distribuição usa um cache separado e a [remarcação dos caminhos do Rust](https://doc.rust-lang.org/rustc/remap-source-paths.html). A verificação local procura caminhos do perfil, do checkout e padrões de segredo no programa e nas bibliotecas antes de assinar. Revise também o conteúdo do ZIP. Escolha uma pasta de destino nova.

```powershell
. .\scripts\distribuicao.ps1 -Pasta 'D:\WaldenBuild'
.\scripts\compilar.ps1 -Release -Testes
.\scripts\empacotar.ps1 -Destino 'dist\Walden' -Repositorio 'HeversonSilva-gif/walden-browser'
```

A configuração assinada também pode ser produzida separadamente. O script recusa sobrescrever uma configuração existente. Copie o arquivo resultante ao lado de `Walden.exe`.

```powershell
.\scripts\canal.ps1 -Repositorio 'HeversonSilva-gif/walden-browser' -Destino 'dist\canal.json'
```

Sem `-Repositorio`, o empacotamento cria um portátil com canal local. Os dois arquivos de atualização saem em uma pasta ao lado do portátil. Os nomes para a versão 0.2.5 são

```text
dist/
  Walden/
    Walden.exe
    base.json
    canal.json                        (opcional)
    atualizacoes/
    versoes/0.2.5/
      WaldenApp.exe
      walden_core.dll
      walden-windows-x64.json
      …                               (bibliotecas e avisos)
  github-releases/v0.2.5-alpha/
    Walden-0.2.5-windows-x64.tar.gz
    walden-windows-x64.json
```

O estado `instalacao.json` é criado quando uma versão é preparada. Não o edite nem misture duas cópias do portátil. Um arquivo ZIP do portátil inteiro serve para instalação inicial, não como pacote de atualização.

### Criar o ZIP da primeira instalação

Depois da verificação nativa em `empacotar.ps1`, use a pasta recém-criada. Não empacote uma instalação de uso diário.

```powershell
python -B scripts\portatil.py dist\Walden
Get-FileHash -Algorithm SHA256 -LiteralPath dist\Walden-0.2.5-alpha-windows-x64.zip
```

O script confere a lista de arquivos, compara tamanhos e hashes com o inventário, procura identificadores locais e recusa arquivos extras. O ZIP usa a pasta `Walden` na raiz e datas fixas. Depois da compactação, o script lê os arquivos de volta e confere cada hash. Grava a soma SHA-256 do ZIP em um arquivo `.sha256` ao lado dele. Recusa sobrescrever uma saída existente.

O iniciador nativo é responsável por verificar a assinatura. A soma do ZIP permite detectar diferenças entre cópias. Para confirmar a procedência do primeiro download, ainda é preciso obter o portátil de uma fonte confiável.

### Ensaio completo antes de distribuir

Na mesma sessão de distribuição, defina o diretório local de um pacote já assinado. O teste confere a assinatura oficial, cria uma chave descartável só na memória, ativa o programa real numa pasta temporária e verifica a recuperação com uma versão divergente. Não precisa da chave privada do canal.

```powershell
$env:WALDEN_RELEASE_DIR = (Resolve-Path 'dist\github-releases\v0.2.5-alpha').Path
cargo test --release --locked --manifest-path updater\Cargo.toml --target-dir "$env:CARGO_TARGET_DIR\atualizador" --bin walden-launcher -- --ignored
Remove-Item Env:WALDEN_RELEASE_DIR
```

Antes de uma futura publicação, confira os números de versão, os dois arquivos de atualização, o teste nativo e as licenças. A tag segue o padrão `v0.2.5-alpha`. Não reutilize uma versão para um pacote diferente. Se o pacote expirar antes da publicação, prepare uma versão nova.

### Distribuições independentes

Para um fork, use um par próprio e outro repositório. O utilitário `walden-publish init` cria dois arquivos novos e recusa substituir chaves. No exemplo, o diretório fica fora da árvore Git. A chave privada é protegida por DPAPI e depende da conta do Windows. Planeje a custódia e a recuperação da conta antes de distribuir.

```powershell
$dir = Join-Path $env:LOCALAPPDATA 'WaldenFork\Publicador'
New-Item -ItemType Directory -Path $dir
.\target\atualizador\release\walden-publish.exe init "$dir\chave.dpapi" "$dir\publica.hex"
```

Somente no fork, substitua `updater/chave-publica.hex` pela **chave pública** recém-criada e recompile o iniciador. Passe `-Chave "$dir\chave.dpapi"` aos scripts de assinatura e informe o repositório do fork. A privada nunca deve entrar em Git, arquivos de teste compartilhados ou pacotes. O conhecimento da chave pública permite verificar assinaturas e não permite assinar versões.
