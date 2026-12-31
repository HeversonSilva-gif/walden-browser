# Compilar o Walden

Para experimentar sem compilar, siga o [guia do portátil](GUIA.md). Para compilar localmente, você só precisa das ferramentas abaixo. A chave de distribuição e uma conta em um provedor de IA são dispensáveis.

## Compilar no Windows

Use Windows x64 com driver OpenGL, PowerShell 5.1 ou posterior, Git, Rust estável com o alvo `x86_64-pc-windows-msvc`, Visual Studio com ferramentas C++ e Windows SDK, CMake, Python 3.12+ de 64 bits e 7-Zip. Os scripts também usam `curl.exe` e `tar.exe`. A primeira compilação do Servo pode levar bastante tempo.

```powershell
git clone https://github.com/HeversonSilva-gif/walden-browser.git
cd walden-browser
.\scripts\preparar.ps1
.\scripts\compilar.ps1 -Release -Testes
. .\scripts\ambiente.ps1
.\target\release\walden.exe
```

O primeiro script baixa Blood, LLVM, GStreamer e ferramentas auxiliares em `.tools`. Confere os hashes dos arquivos baixados e prepara as alterações locais do Servo e do ipc-channel. O segundo compila e testa o navegador e o atualizador. A linha que começa com `. .\` configura o ambiente da sessão do PowerShell para executar o binário de desenvolvimento.

Ao atualizar uma cópia existente, execute `python -B scripts\motor.py` antes de chamar o Cargo diretamente. O script de compilação já faz isso. As dependências modificadas vivem em `.tools\motor`. Para alterar a preparação de vídeo, edite [quadros.py](../scripts/quadros.py) ou [frame_gate.rs](../scripts/frame_gate.rs). A próxima preparação recria as partes modificadas a partir dos arquivos originais conferidos.

Se a máquina tiver pouca memória livre, defina `$env:CARGO_BUILD_JOBS = '1'` antes de compilar. Isso limita o paralelismo nesta sessão do PowerShell. A compilação do motor ainda pode exigir vários GiB de RAM. Os testes nativos guardam os registros da própria execução sob `.tools/nativo-…`. Evite publicar essa pasta.

A versão de desenvolvimento inicia diretamente e não instala atualizações. O [guia de uso](GUIA.md) mostra como testar os vídeos de demonstração. O [guia de distribuição](../ATUALIZACOES.md) descreve o fluxo separado do portátil.

## Verificar dependências

Se tiver [cargo-audit](https://github.com/rustsec/rustsec/tree/main/cargo-audit) instalado, verifique os dois arquivos de dependências. A segunda chamada reutiliza a base de avisos baixada pela primeira.

```powershell
cargo audit --target-arch x86_64 --target-os windows --file Cargo.lock
cargo audit --no-fetch --target-arch x86_64 --target-os windows --file updater/Cargo.lock
cargo test --release --locked --test storage -- --nocapture
```

O [teste de armazenamento](../tests/storage.rs) consulta a versão do SQLite em execução e confere a persistência de uma transação após cancelar a seguinte. O inventário do Cargo não inclui todos os componentes externos do portátil. Verifique também as [bibliotecas e ferramentas nativas](../TERCEIROS.md).

## Integração contínua

As verificações mecânicas do projeto rodam no GitHub Actions, em um executor `windows-latest` hospedado, a cada `pull_request` e a cada `push` na `main` (arquivo [verificacoes.yml](../.github/workflows/verificacoes.yml)). Execuções concorrentes da mesma referência são canceladas. Em um pull request, o evento avalia o commit de mesclagem do próprio PR — o mesmo estado que será aceito. O job executa, na ordem:

1. `scripts/preparar.ps1` — baixa e confere as dependências fixadas por hash (Blood 0.0.25, LLVM 21.1.8, innoextract e GStreamer 1.28.10, cerca de 983 MB) e termina nos portões `blood version`, `pkg-config` e `gst-inspect`;
2. `blood check`, `blood test` e `blood lint` no núcleo Blood (`core/`), após configurar a sessão com `scripts/ambiente.ps1`;
3. os testes Python de `scripts/` e de `bench/`;
4. `python -B scripts/revisar.py --indice` — varredura de metadados e segredos dos arquivos do repositório;
5. `cargo fmt --check` no aplicativo e no atualizador (formatação é sintática e não exige compilação).

O executor guarda `.tools` no cache do Actions, com a chave derivada das versões fixadas; a primeira execução baixa tudo (5 a 10 min) e as seguintes restauram em segundos.

### O que fica fora do executor, e por quê

| Verificação | Motivo |
| --- | --- |
| `cargo build` e `cargo test` (aplicativo e atualizador) | O disco do executor tem 14 GB e o cache do Actions, teto de 10 GB — o `target/` de um build do Servo normalmente excede isso; um build completo também consome horas nas 4 vCPU do executor. A compilação continua no fluxo local do `compilar.ps1`. |
| `bench/check_native.py` | Precisa do `walden.exe` compilado e de uma área de trabalho privada com GPU — fora do alcance do executor. |
| `git diff --cached --check` | Sem análogo no Actions (não há área de staging); a varredura de conteúdo é coberta por `revisar.py --indice`. |

Existe uma opção manual pesada: disparar o workflow por `workflow_dispatch` para rodar `compilar.ps1 -Release -Testes` no executor, com timeout de 6 h. O risco declarado é o disco: o build do Servo pode não caber nos 14 GB do executor mesmo com limpeza prévia. Não há job assim no workflow atual; avaliar só se houver demanda.

### O que a CI não substitui

A CI automatiza verificações mecânicas. Continuam fora dela, e exigem a máquina Windows do mantenedor:

- o comportamento real do aplicativo em Windows e as evidências de interface (estados da barra, janela estreita, escala, textos longos, modo apresentação), conforme o guia de contribuição;
- a decisão de mesclar cada pull request — pelo [CODEOWNERS](../.github/CODEOWNERS), toda revisão é do mantenedor;
- os testes nativos com medições ([bench/](../bench/README.md)), que dependem de build e de desktop privado.

### Versão flutuante do Rust

O repositório não fixa a toolchain (não há `rust-toolchain.toml`); a versão do Rust e do Rustfmt usada na CI é a da imagem do executor, que muda com o tempo. Essa limitação foi aceita e registrada: a formatação é a única verificação Rust da CI, e fixar a toolchain mudaria o fluxo de build documentado — exige aceite prévio em proposta separada.

## Por dentro do Walden

| Camada | O que faz |
| --- | --- |
| [Núcleo Blood](../core) | Decide transições das abas, permissões de leitura, limites de PiP, desenho das superfícies e intervalo de atualização. |
| [Interface](../src/ui.rs) | Desenha as [barras](../src/chrome.rs) e os [painéis](../src/panels.rs). |
| [Navegação](../src/app.rs) | Coordena [páginas do Servo](../src/page.rs), eventos, suspensão, janelas e contexto da página ativa. |
| [Vídeo](../src/media.rs) | Localiza o vídeo escolhido, transfere a superfície para uma janela nativa e restaura o conteúdo ao fechar. |
| [Perfil](../src/store.rs) | Persiste notas, favoritos, sessões e preferências. O [agente](../src/agent.rs) só recebe o contexto autorizado. |
| [Atualizador](../updater) | Verifica o canal e os pacotes assinados, prepara a próxima versão e testa a inicialização antes de ativá-la. |

Para avaliar o custo de cada função, consulte a [validação nativa](../VALIDACAO.md), o [comparativo com Zen, Firefox, Brave e Chrome](../COMPARATIVO.md) e o [protocolo de medição](../bench/README.md).

## Antes de alterar o código

Confira as [regras de contribuição](../CONTRIBUTING.md), os [limites de segurança](../SECURITY.md) e as [licenças dos componentes](../TERCEIROS.md).
