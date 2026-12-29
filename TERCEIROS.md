# Componentes do Walden 0.2.4 alpha

A licença inicial do código próprio está no arquivo [LICENSE](LICENSE). Os componentes externos mantêm suas licenças. Este diretório é para avaliação local. Antes de redistribuir binários, revise as obrigações de cada dependência, os avisos, a disponibilidade do código correspondente e as permissões dos ativos.

## Execução

- [Blood 0.0.25](https://github.com/anomalyco/blood/releases/tag/v0.0.25) compila o núcleo `walden_core.dll`. O pacote inclui os avisos da distribuição da Anomaly.
- [Servo 0.9.0](https://docs.rs/servo/0.9.0/servo/) fornece o motor web. [winit](https://github.com/rust-windowing/winit) cria as janelas. [egui](https://github.com/emilk/egui) desenha os controles do navegador.
- [GStreamer 1.28.10](https://gstreamer.freedesktop.org/data/pkg/windows/1.28.10/msvc/) fornece a reprodução multimídia em DLLs, incluindo plugins e bibliotecas associadas. A pasta `licencas` do pacote inclui os avisos fornecidos pelo SDK. Ela pode incluir avisos de plugins que não fazem parte do pacote reduzido.
- A biblioteca `gio-2.0-0.dll` do SDK contém um cabeçalho PEM usado pelo analisador de TLS. O [verificador de privacidade](scripts/revisar.py) reconhece esse marcador somente na DLL com o SHA-256 conferido por uma segunda extração do instalador. Substituições exigem nova revisão. A verificação de caminhos locais permanece ativa.
- [adblock-rust](https://github.com/brave/adblock-rust) interpreta as regras de rede locais. Nenhuma lista completa do Brave ou do EasyList é distribuída com o projeto.
- [Ollama](https://docs.ollama.com/api/chat) e os modelos são opcionais e externos. O cliente consulta a identificação de [modelos locais e remotos](https://github.com/ollama/ollama/blob/main/api/types.go) antes de enviar texto.
- Os arquivos vetoriais, o fundo da nova aba e os dois clipes de exemplo vieram do estudo de interface do Walden. Segoe UI, Baskerville e Georgia são carregadas da instalação do Windows quando disponíveis. O programa não copia essas fontes para o pacote.

## Compilação e inventário

As versões Rust e os hashes dos pacotes são registrados em `Cargo.lock`. O arquivo `licencas/rust.tsv` gerado pelo empacotamento identifica os pacotes resolvidos para Windows x64, incluindo ferramentas de compilação. [LLVM](https://github.com/llvm/llvm-project/releases/tag/llvmorg-21.1.8), [innoextract](https://github.com/UserUnknownFactor/innoextract_win/releases/tag/670), [bindgen](https://github.com/rust-lang/rust-bindgen) e [resvg](https://github.com/linebender/resvg) participam da preparação e da compilação.

Os endereços de origem, versões e hashes SHA-256 das ferramentas locais ficam em `scripts/preparar.ps1`. O diretório `.tools` não faz parte do código distribuível.

## Motor e atualizações

- O [ajuste de visibilidade](scripts/motor.py) modifica dois arquivos da dependência `servo-script` 0.9.0, sob MPL-2.0. O script parte do código original fixado pelo SHA-256 e reproduz as alterações em `dom/document/document.rs` e `event_loop/script_thread.rs`.
- O [controle de quadros](scripts/quadros.py) usa `servo-script`, `servo-paint-api` e `servo-paint` 0.9.0, sob MPL-2.0. Ele altera `media_frame_renderer.rs`, `lib.rs` e `painter.rs` nessas dependências, respectivamente. O [código da fila](scripts/frame_gate.rs) também é usado no [teste de regressão](tests/frame_gate.rs). As três partes do protocolo interno precisam ser compiladas juntas. O preparo verifica os SHA-256 originais antes de alterar as cópias locais.
- Para usar SQLite 3.54.1 no cache e no armazenamento web, [motor.py](scripts/motor.py) ajusta a dependência nos manifestos de `servo-net` e `servo-storage` 0.9.0 e `sea-query-rusqlite` 0.8.0. O código dessas três bibliotecas é preservado. As cópias locais usam [rusqlite 0.43.0](https://github.com/rusqlite/rusqlite/releases/tag/v0.43.0) com `libsqlite3-sys` 0.40.0. A versão incorporada do SQLite passou a incluir a [correção para o registro de transações](https://rustsec.org/advisories/RUSTSEC-2026-0459.html).
- O [script do motor](scripts/motor.py) prepara [ipc-channel 0.23.2](https://docs.rs/ipc-channel/0.23.2/ipc_channel/) a partir do pacote com SHA-256 fixado. A alteração em `src/platform/windows/mod.rs` mantém os leitores registrados até esvaziar a fila de conclusões na saída de um processo. Ela trata a interação entre [CancelIoEx](https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-cancelioex) e as [portas de conclusão de E/S](https://learn.microsoft.com/en-us/windows/win32/fileio/i-o-completion-ports). O portátil inclui os avisos MIT e Apache-2.0 dessa dependência em `licencas/ipc-channel`. O [teste de regressão](tests/ipc_windows.rs) cobre a saída com leituras concluídas e pendentes.
- O segundo ajuste no mesmo arquivo trata os recursos recebidos pelo processo de destino do canal. O remetente já fez a [duplicação para o processo de destino](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-duplicatehandle). Nesse caso o receptor assume a propriedade da cópia recebida, para que o descarte libere o recurso. A recuperação de canais encaminhados a um terceiro processo segue a implementação original.
- O iniciador e o assinador usam [ring](https://github.com/briansmith/ring), [rustls](https://github.com/rustls/rustls), [ureq](https://github.com/algesten/ureq), `tar`, `flate2`, `tempfile` e bibliotecas registradas no [Cargo.lock do atualizador](updater/Cargo.lock). O inventário do portátil inclui os dois projetos Rust. A ferramenta de assinatura permanece separada.
- O símbolo em [docs/marca.svg](docs/marca.svg) usa o desenho original do Walden. As capturas da documentação vêm das superfícies da aplicação em perfil de teste.
