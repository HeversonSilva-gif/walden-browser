# Quando usar o Walden como navegador principal?

**Hoje, use a alpha para testes.** Comece pelos vídeos locais, notas com dados fictícios e páginas públicas conhecidas. Mantenha e-mail, trabalho, pagamentos e senhas no navegador que você já usa. Processos separados ajudam a conter falhas, mas o conteúdo ainda herda permissões da conta do Windows.

[Experimentar o Walden](GUIA.md) · [Segurança](../SECURITY.md) · [Medições](../COMPARATIVO.md) · [Propor uma melhoria](../CONTRIBUTING.md)

## 1. Proteger o computador e os dados

A primeira entrega é um processo de conteúdo com privilégios mínimos. Vamos avaliar o [AppContainer do Windows](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation) com o Servo. A interface deve intermediar o acesso a arquivos e dispositivos. Cada mensagem entre processos precisa identificar a página, validar a origem e ter limites de tamanho e duração.

Antes de ampliar o uso, queremos demonstrar em testes com dados fictícios que

- processos de conteúdo não conseguem ler arquivos privados, o perfil, outras sessões ou chaves, nem gravar na instalação ou iniciar programas arbitrários
- uma origem não recebe dados, permissões ou respostas de outra, inclusive após redirecionamento, fechamento, falha e restauração de abas
- a barra de endereço identifica a origem, erros de certificado interrompem a navegação e solicitações de câmera, microfone, área de transferência e arquivos exigem consentimento específico
- versões vulneráveis do motor e das bibliotecas recebem correções rapidamente, a primeira instalação tem origem verificável e o atualizador recusa pacotes adulterados, expirados e versões regressivas

Essas condições precisam de testes em máquinas limpas e revisão independente. A [validação atual](../VALIDACAO.md) cobre só parte delas.

**Senhas ficam desativadas.** Um cofre exigirá um componente isolado, confirmação do usuário, vínculo de credenciais à origem correta e testes contra preenchimento indevido. Até lá, o perfil e as notas não devem guardar credenciais.

## 2. Usar menos recursos sem perder trabalho

O Walden já carrega o motor na primeira página web, restaura as outras abas sob demanda e permite suspender uma aba manualmente. O [painel de recursos](GUIA.md#quando-o-computador-ficar-lento) mede o conjunto de processos do aplicativo. A validação da alpha já inclui [suspensão de abas](../VALIDACAO.md#suspensão-de-abas) e [vídeo simultâneo](../VALIDACAO.md#reprodução-simultânea). A prioridade de memória é conter o [crescimento observado ao atualizar texto em abas ocultas](../VALIDACAO.md#abas-em-segundo-plano).

| Próxima melhoria | O que comprovar |
| --- | --- |
| Reduzir o trabalho de páginas ocultas | Medir temporizadores, scripts, desenho e CPU com a aba visível, em segundo plano e de volta ao foco. Preservar áudio e interações em curso. |
| Economizar RAM sob pressão | Testar 5, 20 e 50 abas. Medir memória realmente devolvida ao Windows e tempo para retomar. Proteger formulários alterados, mídia, chamadas, downloads e abas fixadas antes de oferecer suspensão automática. |
| Abrir e alternar mais rápido | Medir a primeira página utilizável, a mudança de aba e o retorno de uma aba suspensa. Separar abertura a frio e com cache aquecido. |
| Tornar o vídeo mais eficiente | Medir CPU, GPU, fluidez e quadros apresentados em 1, 4 e 25 janelas. Verificar o caminho de decodificação por hardware e o custo das cópias. |
| Enxergar regressões | Repetir contra Zen, Firefox, Brave e Chrome em máquinas de entrada e intermediárias, com as mesmas páginas, versões registradas e amostras publicáveis. |

Uma média boa pode esconder travamentos. Para as operações frequentes, vamos acompanhar a mediana e o percentil 95 com amostras suficientes. O objetivo é diminuir as esperas mais longas. Em repouso, a meta é CPU próxima de zero numa página estática. Para comparar navegadores, só contam tarefas concluídas com o conteúdo correto e as proteções ativas. O [protocolo atual](../bench/README.md) descreve o que os ensaios conseguem afirmar.

## 3. Confiar no uso de todos os dias

- **Recuperação.** Reabrir depois de uma falha preservando a ordem das abas e as notas. Avisar sobre formulários em risco antes de suspender, fechar ou atualizar.
- **Compatibilidade.** Manter uma matriz de navegação, downloads, pesquisa, PDFs, acessibilidade, teclado, videochamadas, streaming e login com contas de teste. Registrar incompatibilidades com codecs e conteúdo protegido.
- **Privacidade.** Definir persistência e limpeza de cookies e permissões por site. Separar contextos antes de prometer isolamento entre espaços. Ampliar e atualizar as listas do bloqueador com testes de quebra de páginas.
- **Distribuição.** Ensaiar atualização e recuperação com cópias instaladas, inclusive após interrupção. Documentar suporte, verificação da primeira instalação e troca segura de chaves.

A recomendação de uso cotidiano depende desses resultados. Uma vitória em um gráfico de velocidade não substitui a revisão de segurança.
