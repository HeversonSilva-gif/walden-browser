# Validação da versão 0.1.0 alpha

> **Arquivo da versão 0.1.0 alpha.** Os comandos e resultados abaixo correspondem à primeira versão. Consulte [a versão atual](VALIDACAO.md) para o protocolo atualizado.

Ensaios locais de 28 de dezembro de 2026 em Windows 11 Pro x64, Ryzen 5 5600X, 16 GB de RAM e GeForce GTX 750 Ti de 2 GB. Compilação otimizada, com a identidade Névoa e o motor Servo 0.9.0.

## O que passou

- Blood concluiu 10 testes, a checagem de tipos e a análise de lint. Entre os casos estão a recusa da 26ª janela, liberação da vaga ao fechar, restauração em lote, seleção por espaço, ritmo de desenho e autorização de leitura de uso único.
- Rust concluiu 14 testes. Eles exercitam a DLL real, cliques e digitação no egui, layout estreito, classificação de endereços, rascunhos, filtro de rede, persistência com DPAPI, concorrência entre duas instâncias e uma simulação do protocolo do Ollama em loopback. A formatação foi verificada com `cargo fmt --all -- --check`.
- O executável carregou `https://example.org/` e confirmou o título. O Servo bloqueou um recurso sintético servido pelo próprio teste, depois o carregou com a exceção por site ativa. Os contadores foram 1 e 0.
- O teste capturou a posição do segundo vídeo em 2,03 s e retomou em 2,03 s. Restaurou a sessão na ordem salva, preservou a aba selecionada e carregou apenas essa aba. Selecionou texto local, autorizou uma leitura e descartou o texto ao entrar no modo apresentação.
- A abertura de cinco endereços pela linha de comando passa pelo mesmo fluxo de criação e navegação das abas comuns.

## Picture-in-Picture

O comando `Walden.exe --check --stress --network` passou na pasta final. A execução cria uma instância de teste sem acesso ao perfil normal. Ela usa o cálculo da posição do clique sobre o vídeo e seleciona a ação de Picture-in-Picture por código. A escolha do item no menu nativo e o arraste manual das bordas não foram automatizados.

Foram criadas duas janelas, a primeira foi redimensionada para 512 × 288 e o segundo vídeo voltou à aba. A etapa de carga abriu 25 janelas nativas distintas, ocultas, com cópias alternadas de dois clipes locais WebM VP9 de 800 × 450 a 24 quadros por segundo, sem áudio. A medição confirmou avanço no relógio dos 25 vídeos e no mínimo 66 redesenhos por janela ao longo de cerca de seis segundos. Foram conferidos quadros da 25ª janela.

Nessa rodada o conjunto de trabalho total do processo passou de 1.058 MiB ao completar 25 janelas para 1.114 MiB no fim da amostragem. A memória gráfica disponível na máquina ficou baixa e outras rodadas variaram com a carga do sistema. Uma versão anterior precisou interromper o teste por pressão de memória. O controle adaptativo e o compartilhamento gráfico foram incorporados ao código após essa observação.

Esses dados não garantem reprodução contínua, 24 quadros exibidos por segundo, nem 25 transmissões remotas simultâneas. O teste não cobre DRM, vídeo em frames de terceiros, áudio concorrente ou todas as combinações de codecs e sites. Para a comparação entre navegadores, a métrica de RAM é a memória residente privada da árvore de processos, calculada separadamente.

## Reprodução

Na raiz do projeto, após preparar as ferramentas, execute

```powershell
.\scripts\compilar.ps1 -Release -Testes -Rede
.\scripts\empacotar.ps1
```

Para repetir a etapa de carga do pacote em uma nova sessão do PowerShell, com memória livre, execute

```powershell
$env:WALDEN_QA_DIR = "$PWD\target\qa"
$teste = Start-Process -FilePath "$PWD\dist\Walden\Walden.exe" -ArgumentList '--check --stress --network' -WindowStyle Hidden -RedirectStandardOutput "$PWD\target\walden.out" -RedirectStandardError "$PWD\target\walden.err" -PassThru -Wait
$teste.ExitCode
Get-Content -LiteralPath .\target\walden.out -Encoding UTF8
```

O código de saída esperado é zero. Remova `--network` para executar sem a consulta HTTPS. Remova `--stress` para executar somente a prova com duas janelas. As capturas mostram apenas a interface produzida pelo aplicativo ou o conteúdo da janela web correspondente.

## Limites

O teste de protocolo do agente utiliza dados fictícios. O serviço Ollama local estava desligado, e não houve inferência com um modelo real. O cofre de senhas não foi implementado. Esta validação não substitui auditoria de segurança nem testes manuais prolongados.
