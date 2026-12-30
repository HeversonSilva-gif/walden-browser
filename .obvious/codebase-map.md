# Mapa de diretórios

| Caminho | O que é |
| --- | --- |
| `core/` | Núcleo Blood: regras de abas, PiP, permissões, superfícies (`package.blood` + `*.blood`, com `*_test.blood` ao lado) |
| `src/` | Aplicativo Rust: `main.rs`, `app.rs` (navegação/Servo), `ui.rs`, `chrome.rs`, `panels.rs` (interface), `media.rs` (vídeo/PiP), `store.rs` (perfil DPAPI), `model.rs` (interface C do núcleo), `agent.rs` (cliente Ollama local) |
| `src/app/`, `src/model/`, `src/page/`, `src/store/` | Submódulos Rust das áreas acima |
| `updater/` | Atualizador — crate separado com `Cargo.toml`/`Cargo.lock` próprios; assinatura em `chave-publica.hex` |
| `scripts/` | Build e verificação (PowerShell + Python): `preparar.ps1`, `compilar.ps1`, `ambiente.ps1`, `motor.py` (prepara patches do Servo), `revisar.py` (varredura de metadados) |
| `tests/` | Testes de integração Rust: `storage.rs`, `ipc_windows.rs`, `frame_gate.rs` |
| `bench/` | Protocolo de medição de desempenho (Python; roda em Windows) |
| `docs/` | `GUIA.md` (uso), `DESENVOLVIMENTO.md` (compilar), `ROTEIRO.md` (planos), `marca.svg`, imagens da interface |
| `assets/` | Recursos visuais do navegador |
| `.tools/` | Ferramentas baixadas (Blood, LLVM, GStreamer) e patches do motor — gitignored, nunca commitar |
