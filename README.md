<p align="center">
  <img src="docs/marca.svg" alt="" width="80" height="80">
</p>

<h1 align="center">Walden Browser</h1>

<p align="center">
  Um navegador para ler, assistir e guardar uma ideia no segundo em que ela surgiu.
</p>

<p align="center">
  <strong>Névoa</strong> &nbsp; · &nbsp; Windows x64 &nbsp; · &nbsp; 0.2.0 alpha &nbsp; · &nbsp; <a href="LICENSE">MPL-2.0</a>
</p>

<p align="center">
  <a href="#primeiros-passos">Começar</a> &nbsp; / &nbsp;
  <a href="#uma-nota-no-tempo-do-video">Experimentar o PiP</a> &nbsp; / &nbsp;
  <a href="#por-dentro-do-walden">Arquitetura</a> &nbsp; / &nbsp;
  <a href="COMPARATIVO.md">Desempenho</a> &nbsp; / &nbsp;
  <a href="CONTRIBUTING.md">Contribuir</a>
</p>

![Nova aba do Walden com a paisagem Névoa e as abas recolhidas em uma coluna de ícones](docs/interface/nevoa.png)

Imagine que você está assistindo a uma aula e quer conferir uma referência. Solte o vídeo em uma janela flutuante, abra a referência e anote o que ouviu. Quando voltar à nota, o Walden abre a página e tenta retomar a reprodução naquele instante.

O núcleo de interação é escrito em **Blood**. A interface nativa usa **Rust e egui**, e as páginas rodam no **Servo**. O navegador inicia o motor web ao abrir a primeira página. A nova aba é nativa. O projeto não incorpora Chromium, Electron ou WebView2.

> [!IMPORTANT]
> Esta é uma versão experimental. Use páginas de confiança e dados de teste. O salvamento de senhas está desativado. O isolamento de conteúdo no Windows ainda é parcial. Leia os [limites de segurança](SECURITY.md) antes de navegar.

## Primeiros passos

O código está disponível para compilação local. Ainda não há uma release pública para baixar. Para desenvolver ou experimentar, você não precisa de uma chave de assinatura nem de uma conta em um provedor de IA.

### Compilar no Windows

Use Windows x64 com driver OpenGL, PowerShell 5.1 ou posterior, Git, Rust estável com o alvo `x86_64-pc-windows-msvc`, Visual Studio com ferramentas C++ e Windows SDK, CMake, Python 3.12+ de 64 bits e 7-Zip. Os scripts também usam `curl.exe` e `tar.exe`. A primeira compilação do Servo pode levar bastante tempo.

```powershell
git clone https://github.com/HeversonSilva-gif/walden-browser.git
cd walden-browser
.\scripts\preparar.ps1
.\scripts\compilar.ps1 -Release -Testes
. .\scripts\ambiente.ps1
.\target\release\walden.exe
```

O primeiro script baixa Blood, LLVM, GStreamer e ferramentas auxiliares em `.tools`. Confere os hashes dos arquivos baixados e prepara a alteração local do Servo. O segundo compila e testa o navegador e o atualizador. A linha que começa com `. .\` configura o ambiente da sessão do PowerShell para executar o binário de desenvolvimento.

<details>
<summary><strong>Já tenho uma cópia portátil</strong></summary>

Extraia a pasta completa em um local gravável. Abra o **Walden.exe** da raiz e mantenha a pasta `versoes` ao lado dele. O programa não instala um serviço nem altera o navegador padrão.

O pacote portátil pode verificar e preparar atualizações em segundo plano. Escolha **⋯ → Atualizações** para conferir o canal, verificar agora ou desligar o download automático. Depois de preparada, a nova versão será testada na próxima abertura. Salve formulários e notas antes de escolher reiniciar.

Veja [como funcionam as assinaturas, o canal do GitHub e a recuperação](ATUALIZACOES.md).

</details>

<a id="uma-nota-no-tempo-do-video"></a>
## Uma nota no tempo do vídeo

1. Abra **⋯ → Os anéis de Saturno**. É um dos dois vídeos locais de demonstração.
2. Clique com o botão direito no vídeo e escolha **Abrir em Picture-in-Picture**. Mova a janela pela barra de título e arraste as bordas para redimensionar.
3. Feche a janela flutuante para devolver o vídeo à aba. No menu do vídeo, escolha **Anotar este momento**.
4. Escreva uma nota e pressione <kbd>Ctrl</kbd> + <kbd>Enter</kbd>. Depois, clique em **Retomar** para voltar ao trecho.

![O vídeo de Saturno ao lado de uma nota com o instante marcado e a ação Retomar](docs/interface/notas.png)

O limite é de **25 janelas PiP** entre todos os espaços. O desempenho depende do computador e de cada vídeo. Players próprios, DRM, determinados codecs e vídeos em frames de outros sites podem impedir a reprodução ou o destaque.

## Escolha o que fica à vista

| Para fazer isso | Use |
| --- | --- |
| Deixar mais espaço para a página | <kbd>Ctrl</kbd> + <kbd>B</kbd> alterna entre ícones e títulos. Você também pode arrastar a borda da barra lateral. |
| Separar pesquisas | Organize abas, notas e favoritos em Pessoal, Trabalho e Estudos. |
| Parar e continuar mais tarde | Salve uma sessão. A restauração abre a aba selecionada e deixa as demais em espera até o primeiro acesso. |
| Reduzir o trabalho em segundo plano | Abra **⋯ → Recursos e abas** e suspenda uma página inativa. A aba será recarregada ao voltar. Salve formulários antes de suspender. |
| Buscar uma referência | <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>K</kbd> procura nas abas, notas e favoritos do espaço atual. |
| Apresentar a tela | O modo apresentação oculta títulos, endereços já abertos e painéis pessoais. A página, os vídeos e o que você digitar continuam visíveis. |

<details>
<summary><strong>Ver a barra expandida</strong></summary>

![Walden com a lista vertical de abas, sessões e favoritos](docs/interface/expanded.png)

</details>

<details>
<summary><strong>Outros atalhos</strong></summary>

| Ação | Atalho |
| --- | --- |
| Nova aba, fechar e reabrir | `Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T` |
| Alternar abas | `Ctrl+Tab`, `Ctrl+Shift+Tab` |
| Editar o endereço ou pesquisar | `Ctrl+L` ou `Ctrl+K` |
| Abrir as notas e salvar uma nota | `Ctrl+Shift+N` e `Ctrl+Enter` |
| Adicionar ou remover favorito | `Ctrl+D` |
| Abrir o agente | `Ctrl+Shift+A` |
| Recarregar, voltar e avançar | `F5`, `Alt+←` e `Alt+→` |
| Aumentar, diminuir e restaurar o zoom | `Ctrl++`, `Ctrl+−` e `Ctrl+0` |
| Alternar foco e sair de um modo | `F11` e `Esc` |

</details>

## IA local e privacidade

O agente é opcional. Com o [Ollama](https://ollama.com/) em execução, informe o nome de um modelo local já instalado, conforme `ollama list`. Se quiser incluir um trecho da página, selecione o texto, autorize uma leitura e confira a prévia antes de enviar. O agente não tem controle sobre o navegador.

- **Dados locais.** O Windows protege o perfil com DPAPI no contexto da sua conta. Rascunhos não salvos ficam na memória. Os espaços separam a organização das abas e compartilham a sessão de navegação.
- **Conexões.** As buscas confirmadas na barra de endereços usam o DuckDuckGo. O agente consulta o Ollama local quando você envia uma pergunta. A busca interna do espaço usa os dados locais.
- **Proteção de rede.** O escudo usa [adblock-rust](https://github.com/brave/adblock-rust) e uma [lista reduzida de regras](assets/filtros.txt). A cobertura é parcial. Não há filtros cosméticos nem atualização automática dessas listas.

## Por dentro do Walden

| Camada | O que faz |
| --- | --- |
| [Núcleo Blood](core) | Decide transições das abas, permissões de leitura, limites de PiP, desenho das superfícies e intervalo de atualização. |
| [Interface Névoa](src/ui.rs) | Desenha as [barras](src/chrome.rs) e os [painéis](src/panels.rs). |
| [Navegação](src/app.rs) | Coordena [páginas do Servo](src/page.rs), eventos, suspensão, janelas e contexto da página ativa. |
| [Vídeo](src/media.rs) | Localiza o vídeo escolhido, transfere a superfície para uma janela nativa e restaura o conteúdo ao fechar. |
| [Perfil](src/store.rs) | Persiste notas, favoritos, sessões e preferências. O [agente](src/agent.rs) só recebe o contexto autorizado. |
| [Atualizador](updater) | Verifica o canal e os pacotes assinados, prepara a próxima versão e testa a inicialização antes de ativá-la. |

Para avaliar o custo de cada função, consulte a [validação nativa](VALIDACAO.md), o [comparativo com Zen, Firefox, Brave e Chrome](COMPARATIVO.md) e o [protocolo de medição](bench/README.md).

---

<p align="center">
  <a href="CONTRIBUTING.md">Como contribuir</a> &nbsp; · &nbsp;
  <a href="SECURITY.md">Segurança</a> &nbsp; · &nbsp;
  <a href="TERCEIROS.md">Créditos e dependências</a> &nbsp; · &nbsp;
  <a href="LICENSE">Licença MPL-2.0</a>
</p>
