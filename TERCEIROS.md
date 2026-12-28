# Componentes do Walden 0.2.0 alpha

A licença inicial do código próprio está no arquivo [LICENSE](LICENSE). Os componentes externos mantêm suas licenças. Este diretório é para avaliação local. Antes de redistribuir binários, revise as obrigações de cada dependência, os avisos, a disponibilidade do código correspondente e as permissões dos ativos.

## Execução

- [Blood 0.0.25](https://github.com/anomalyco/blood/releases/tag/v0.0.25) compila o núcleo `walden_core.dll`. O pacote inclui os avisos da distribuição da Anomaly.
- [Servo 0.9.0](https://docs.rs/servo/0.9.0/servo/) fornece o motor web. [winit](https://github.com/rust-windowing/winit) cria as janelas. [egui](https://github.com/emilk/egui) desenha os controles do navegador.
- [GStreamer 1.28.10](https://gstreamer.freedesktop.org/data/pkg/windows/1.28.10/msvc/) fornece a reprodução multimídia em DLLs, incluindo plugins e bibliotecas associadas. A pasta `licencas` do pacote inclui os avisos fornecidos pelo SDK. Ela pode incluir avisos de plugins que não fazem parte do pacote reduzido.
- [adblock-rust](https://github.com/brave/adblock-rust) interpreta as regras de rede locais. Nenhuma lista completa do Brave ou do EasyList é distribuída com o projeto.
- [Ollama](https://docs.ollama.com/api/chat) e os modelos são opcionais e externos. O cliente consulta a identificação de [modelos locais e remotos](https://github.com/ollama/ollama/blob/main/api/types.go) antes de enviar texto.
- Os arquivos vetoriais, o fundo Névoa e os dois clipes de exemplo vieram do estudo de interface do Walden. Segoe UI, Baskerville e Georgia são carregadas da instalação do Windows quando disponíveis. O programa não copia essas fontes para o pacote.

## Compilação e inventário

As versões Rust e os hashes dos pacotes são registrados em `Cargo.lock`. O arquivo `licencas/rust.tsv` gerado pelo empacotamento identifica os pacotes resolvidos para Windows x64, incluindo ferramentas de compilação. [LLVM](https://github.com/llvm/llvm-project/releases/tag/llvmorg-21.1.8), [innoextract](https://github.com/UserUnknownFactor/innoextract_win/releases/tag/670), [bindgen](https://github.com/rust-lang/rust-bindgen) e [resvg](https://github.com/linebender/resvg) participam da preparação e da compilação.

Os endereços de origem, versões e hashes SHA-256 das ferramentas locais ficam em `scripts/preparar.ps1`. O diretório `.tools` não faz parte do código distribuível.

## Motor e atualizações

- O [ajuste de visibilidade](scripts/motor.py) modifica dois arquivos da dependência `servo-script` 0.9.0, sob MPL-2.0. O script parte do código original fixado pelo SHA-256 e reproduz as alterações em `dom/document/document.rs` e `event_loop/script_thread.rs`.
- O iniciador e o assinador usam [ring](https://github.com/briansmith/ring), [rustls](https://github.com/rustls/rustls), [ureq](https://github.com/algesten/ureq), `tar`, `flate2`, `tempfile` e bibliotecas registradas no [Cargo.lock do atualizador](updater/Cargo.lock). O inventário do portátil inclui os dois projetos Rust. A ferramenta de assinatura permanece separada.
- O símbolo em [docs/marca.svg](docs/marca.svg) usa o desenho original do Walden. As capturas da documentação vêm das superfícies da aplicação em perfil de teste.
