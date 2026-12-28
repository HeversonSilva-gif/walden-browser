# Como contribuir

Comece pelo [guia de compilação](README.md#primeiros-passos). O Walden está em alpha e a prioridade é manter a experiência Névoa legível e responsiva em máquinas com recursos limitados.

## Escolha uma mudança pequena

- Para decisões sobre abas, espaços, PiP e permissões de leitura, procure a regra correspondente em [core](core). Mantenha o contrato C sincronizado com [src/model.rs](src/model.rs).
- Para interface, confira os modos compacto e expandido, uma janela estreita, navegação por teclado e modo apresentação. Teste textos longos e acentos em português.
- Para integrações com o sistema, veja [src/desktop.rs](src/desktop.rs) e [src/app](src/app). Uma nova dependência nativa deve entrar no pacote de teste e ter seus avisos de licença preservados.
- Para o motor, altere a preparação reproduzível em [scripts/motor.py](scripts/motor.py). Não edite a instalação global do Cargo. O script valida o arquivo original pela soma SHA-256.
- Para o atualizador, use uma pasta descartável, uma chave de teste e respostas simuladas. O formato do manifesto, a versão, o alvo e os caminhos aceitos fazem parte do contrato com o iniciador já instalado.

## Antes de enviar

```powershell
.\scripts\compilar.ps1 -Release -Testes
cargo fmt --package walden --check
cargo fmt --manifest-path updater\Cargo.toml --check
python -B -m unittest discover -s bench -p "test_*.py"
python -B -m unittest discover -s scripts -p "test_*.py"
```

Use `-Rede` para incluir a navegação HTTPS a `example.org`. O teste opcional `-Carga` abre 25 janelas PiP ocultas e pode usar bastante RAM, GPU e CPU. Faça medições em uma execução separada da compilação. O [protocolo](bench/README.md) descreve a coleta e os critérios para aceitar uma amostra.

Na descrição da mudança, conte o problema que alguém percebe na interface, explique o comportamento novo e registre quais verificações passaram. Para mudanças de desempenho, inclua as versões e o procedimento de medição. Para interface, prefira capturas da nova aba ou dos exemplos locais, sem dados pessoais.

Revise o conteúdo exato do commit antes do envio.

```powershell
git diff --cached --check
git diff --cached --stat
python -B scripts\revisar.py --indice
```

A verificação procura identificadores locais e padrões conhecidos. Ela não substitui a leitura do diff. Não inclua arquivos de perfil, chaves de assinatura, binários gerados, logs, pastas de ferramentas nem credenciais. Para questões de segurança, use o [canal privado](SECURITY.md).

O código próprio é licenciado sob a [MPL-2.0](LICENSE). Preserve os avisos e documente a origem de qualquer material de terceiros.
