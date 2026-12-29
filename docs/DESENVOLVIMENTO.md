# Compilar o Walden

O código está disponível para compilação local. Ainda não há uma release pública para baixar. Para desenvolver ou experimentar, você não precisa de uma chave de assinatura nem de uma conta em um provedor de IA.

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
