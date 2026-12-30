# Walden — orientação para agentes

Navegador de código aberto para Windows x64: Rust + Servo 0.9.0, núcleo de regras em Blood (`core/`), atualizador próprio (`updater/`). Toda a documentação está em português; escreva issues, PRs, commits e comentários em pt-BR.

## Limite do sandbox (leia antes de tentar compilar)

- O build é **Windows-only** (MSVC, GStreamer MSVC, DPAPI). O sandbox Linux **não compila nem executa** o Walden: não rode `cargo build`, `cargo run` nem `cargo test` aqui — as dependências do Servo exigem vários GiB e toolchain Windows.
- Verificação possível no sandbox:
  - `python3 -B -m unittest discover -s scripts -p "test_*.py"` — passou aqui (72 testes).
  - `python3 -B -m unittest discover -s bench -p "test_*.py"` — falha no sandbox (depende de ambiente Windows); rode apenas em máquina Windows.
  - `cargo fmt --package walden --check` e `cargo fmt --manifest-path updater/Cargo.toml --check` — TODO(confirm): cargo não instalado neste sandbox; rode em ambiente com Rust.
- Build e testes reais (máquina Windows x64, PowerShell 5.1+):

  ```powershell
  .\scripts\preparar.ps1                          # baixa Blood, LLVM, GStreamer em .tools
  .\scripts\compilar.ps1 -Release -Testes         # compila e testa navegador + atualizador
  . .\scripts\ambiente.ps1                        # ambiente da sessão p/ rodar o binário
  .\target\release\walden.exe
  ```

- Em PR, descreva o que testou e o que ficou sem testar — exigência do CONTRIBUTING.md. Não marque verificação não executada.
- Pouca memória na máquina de build: `$env:CARGO_BUILD_JOBS = '1'`. Logs de teste nativo ficam em `.tools/nativo-…` — não publicar.

## Núcleo Blood (`core/`)

- Pacote Blood (`package.blood` + `*.blood`). Após qualquer edição: `blood check` e `blood test` (ambos sincronizam o disco automaticamente).
- Sintaxe e leis: `blood guide`, `blood guide std` (stdlib tipada), `blood guide list`.
- As regras de abas, PiP e permissões vivem em Blood; a interface C correspondente é `src/model.rs`. Alterações no Servo precisam ser reproduzíveis por `scripts/motor.py` (patches em `.tools/motor`, sem editar o registry do Cargo).

## Antes de abrir PR

```powershell
cargo fmt --package walden --check
cargo fmt --manifest-path updater\Cargo.toml --check
python -B scripts\revisar.py --indice    # varredura de metadados/segredos; leia o diff mesmo assim
git diff --cached --check
```

- Falha de segurança: só pelo relato privado do GitHub (SECURITY.md). Nada de detalhes em issue/PR público.
- **Nunca em PR comum** — exigem revisão específica do mantenedor: chave pública (`updater/chave-publica.hex`), iniciador, origem de downloads, decisões de permissão. A chave privada de publicação não pertence ao repo.
- Recurso novo, mudança visual ampla, dependência nova ou mudança de formato/permissão: depende de aceite prévio em proposta.
- Não misture uma correção com formatação geral, arquitetura ou dependências sem relação.
- Desempenho: medições seguem `bench/README.md`, separadas do build, com RAM privada, CPU e tempo. Otimização que perde dados ou desativa proteção é bloqueada.
- Interface: evidencie antes/depois com dados fictícios, barra compacta e expandida, janela estreita e escala de tela; verifique teclado, foco, contraste e acentos.
- Perfil/rede/IA/atualizador: descreva dados que entram e saem, permissões e recuperação; teste em pasta descartável; preserve formatos das versões em uso ou forneça migração testada.

## Módulos principais

Interface `src/ui.rs`, `src/chrome.rs`, `src/panels.rs` · navegação `src/app.rs` + `src/page.rs` · vídeo/PiP `src/media.rs` · perfil `src/store.rs` (DPAPI) · agente local `src/agent.rs` (Ollama em 127.0.0.1:11434, sem rede remota).

Mapa de diretórios: [codebase-map.md](codebase-map.md).
