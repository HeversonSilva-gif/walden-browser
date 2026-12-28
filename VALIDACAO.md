# Validação do Walden Névoa 0.2.0 alpha

A versão foi compilada em modo otimizado para Windows x64. Os testes usam perfis descartáveis, documentos de teste e os dois clipes locais do projeto. Os [resultados da versão 0.1.0](VALIDACAO-0.1.0.md) ficam separados porque aquela versão executava o conteúdo no processo da interface.

## Testes automatizados

| Componente | Casos aprovados | O que foi conferido |
| --- | ---: | --- |
| Blood | 13 | Abas, limite de PiP, espaços, leitura de uma seleção, visibilidade, ritmo de desenho e intervalo de atualização. |
| Aplicativo Rust | 21 | Integração com a DLL Blood, entrada de texto e cliques em egui, notas, permissões, filtro de rede, compatibilidade do perfil, DPAPI, agente local, memória e painel de atualização. |
| Atualizador Rust | 11 | Canal, assinatura, expiração, arquivos alterados, tamanho e origem, concorrência e recuperação. As respostas de rede são simuladas nesses casos. |
| Medições Python | 11 | Grupos de processos e GPU, intervalos de mídia, páginas de teste, aceitação de amostras e reconstrução do relatório. |
| Privacidade Python | 4 | Caminhos pessoais em JSON e UTF-16, arquivos locais, alertas sem o conteúdo do segredo e leitura dos objetos que realmente entrarão no commit. |

O ensaio de Blood também foi executado com motor nativo, otimização e cache de resultados desativado. A verificação de tipos e o lint passaram. Em Rust, o código de terceiros do Servo emite avisos durante a compilação.

## Ensaio nativo

Em 28 de dezembro de 2026, no Windows 11 x64, o executável otimizado com as bibliotecas do portátil concluiu `--check --network` e encerrou normalmente. A verificação externa identificou processos de conteúdo com as três políticas de mitigação ativas. O teste conferiu os seguintes comportamentos.

- A primeira página de demonstração abriu uma janela flutuante. O teste redimensionou a janela para 512 × 288, abriu outra em paralelo e devolveu o segundo vídeo à aba.
- A nota do vídeo de Saturno guardou o ponto de **1,53 s**. Ao retomar, o relógio do vídeo respondeu **1,53 s**. A [captura das notas](docs/interface/notas.png) foi obtida nesse ensaio.
- A sessão reabriu as páginas na ordem correta. Somente a selecionada carregou imediatamente. O programa leu uma seleção autorizada uma vez e descartou o texto no modo apresentação.
- A página HTTPS de `example.org` informou o título esperado. O anúncio local sintético foi bloqueado uma vez. Após a exceção por site, o recurso carregou e o contador de bloqueios voltou a zero.
- A interface aceitou cinco endereços enviados em ordem pela linha de comando.

A seleção do item de PiP no menu de contexto é feita por código após localizar o elemento sob o ponto do clique. O teste cria janelas reais, ocultas. A escolha manual do menu e o arraste físico das bordas não fazem parte da automação.

## Como repetir

Depois de [preparar o ambiente](README.md#primeiros-passos), use o PowerShell na raiz do projeto.

```powershell
.\scripts\compilar.ps1 -Release -Testes -Rede
cargo fmt --package walden --check
cargo fmt --manifest-path updater\Cargo.toml --check
python -B -m unittest discover -s bench -p "test_*.py"
python -B -m unittest discover -s scripts -p "test_*.py"
```

A opção `-Rede` acrescenta uma consulta HTTPS a `example.org`. Acrescente `-Carga` para testar até 25 janelas de vídeo se houver memória disponível. O comando acima usa o executável de desenvolvimento.

Para medir o pacote portátil, use as instruções de [empacotamento e ativação](ATUALIZACOES.md#empacotamento-local) e os [ensaios adicionais](bench/README.md#ensaios-adicionais-da-versão-02). O teste de ativação é separado da suíte padrão porque precisa de um arquivo de atualização já assinado.

## Limites

- Os testes de notas, sessões e vídeos não interagem com o perfil pessoal. As imagens de documentação são produzidas pelas superfícies do próprio aplicativo. No painel de notas, o teste reúne a janela da interface e o conteúdo desenhado pelo Servo nas mesmas coordenadas físicas.
- O teste do agente simula o protocolo do Ollama em loopback com dados fictícios. Não avalia a qualidade de um modelo.
- Os testes de bloqueio de anúncios cobrem regras específicas e exceções por site. A lista local é reduzida.
- As verificações de isolamento não são uma auditoria. Os processos de conteúdo ainda executam sob a conta do Windows. O gerenciamento de senhas permanece desativado. Consulte [Segurança](SECURITY.md).
