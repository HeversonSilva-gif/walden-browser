# Desempenho do Walden 0.2.4 alpha

O primeiro passo para economizar RAM já está no aplicativo. Pressione **Shift + Esc**, salve o que estiver editando e suspenda uma aba em segundo plano que você possa recarregar.

Nos [cinco testes no Windows](VALIDACAO.md#suspensão-de-abas), suspender quatro de cinco páginas locais reduziu a mediana de RAM privada de **244 para 112 MiB**. Ao retomar uma delas, o grupo passou a **131 MiB**. A economia depende da página. Um formulário não salvo pode ser perdido.

Na [prova com vídeo](VALIDACAO.md#reprodução-simultânea), as 25 janelas reproduziram os clipes locais em paralelo. A menos atualizada recebeu cerca de 7,5 redesenhos por segundo. Abrir todas as janelas não garante fluidez. Para usar pouca memória, comece com um vídeo e acompanhe o painel de recursos.

## Abas que continuam trabalhando

Na 0.2.4, ocultar uma aba interrompeu sua animação, mas a memória continuou crescendo quando a página alterava texto no fundo. Veja os [diagnósticos de atividade, JavaScript e vídeo](VALIDACAO.md#onde-o-walden-gastou-tempo). Evite sessões prolongadas com conteúdo dinâmico nesta alpha.

## Como comparar

Esta versão separa a interface dos processos de conteúdo e verifica os arquivos assinados ao abrir o portátil. O [protocolo da comparação](bench/README.md) mede o custo de abertura, RAM e CPU do grupo de processos, inclusive o iniciador. A comparação exige tarefas completas nos cinco navegadores, uma página visível em cada execução e controle da carga dos demais programas.

O [comparativo da 0.1.0](COMPARATIVO-0.1.0.md) e o [painel daquela versão](resultados/Comparativo.html) registram a fase em que a navegação usava um único processo. Esses resultados não descrevem a versão atual.
