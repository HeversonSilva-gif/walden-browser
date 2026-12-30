# Segurança do Walden

## Relatar um problema em privado

Use o [formulário privado de segurança do repositório](https://github.com/HeversonSilva-gif/walden-browser/security/advisories/new). Informe a versão do Walden, o que aconteceu, o que você esperava e, se possível, passos com uma página de teste e dados fictícios. Evite publicar detalhes de segurança em issues abertas.

Não anexe o perfil, o ambiente completo da máquina, chaves, cookies, senhas, dumps, históricos, URLs autenticadas ou capturas com dados pessoais. Revise qualquer log antes de compartilhá-lo. O canal usa os [relatos privados do GitHub](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/configure-vulnerability-reporting/configure-for-a-repository).

## Correção de dependência na 0.2.4

A 0.2.4 substitui a cópia do SQLite usada pelo Servo nas versões de desenvolvimento anteriores. O [aviso RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) trata da abertura local de um banco e de seu arquivo de transações modificados por terceiros. Prefira a compilação atual. O [procedimento de verificação](docs/DESENVOLVIMENTO.md#verificar-dependências) e os [resultados](VALIDACAO.md) estão disponíveis para revisão.

## Escopo desta alpha

O Walden é um navegador em desenvolvimento para Windows x64. As correções são preparadas no ramo `main`. A versão de desenvolvimento não é apropriada para banco, e-mail pessoal, senhas ou outros dados sensíveis. Não há auditoria independente publicada nem promessa de suporte para versões antigas.

- **Páginas.** O Servo executa JavaScript e layout em processos separados da interface. O Walden aplica [políticas de mitigação do Windows](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setprocessmitigationpolicy) aos processos de conteúdo para restringir processos filhos, extensões legadas e carregamento de bibliotecas remotas ou de baixa integridade. O Servo 0.9.0 não fornece a sandbox nativa dele no Windows. Esses processos ainda usam a conta do usuário e não têm isolamento completo de rede e arquivos. A quantidade de processos é uma decisão do motor.
- **Perfil.** Notas, sessões, favoritos, exceções e preferências salvas ficam em `%LOCALAPPDATA%\Walden\Nevoa\perfil-v1.dat`, protegidos pela [DPAPI do Windows](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata). Outro programa executado como o mesmo usuário pode ter acesso ao conteúdo. Evite salvar links que contenham tokens. Se a leitura falhar ou outra instância estiver com o perfil aberto, a janela temporária não sobrescreve os dados. Os espaços organizam o conteúdo e compartilham cookies do motor.
- **Recuperação opcional.** Quando autorizada em Sessões, a cópia de abas usa `recuperacao-v1.dat` na mesma pasta e a mesma proteção do Windows. A opção vale para todos os espaços. A cópia exclui endereços com credenciais, consulta ou fragmento. O caminho de uma página ainda pode revelar informações pessoais. Use **Desativar recuperação** para interromper a gravação e excluir a cópia. Mantenha ambos os arquivos fora dos relatos de falhas.
- **Credenciais.** Não há cofre nem preenchimento automático de senhas. Não armazene segredos nas notas.
- **Permissões e certificado.** Câmera, microfone e as demais permissões de página pedem consentimento explícito e mostram a origem. A escolha vale só para essa origem e esse recurso, durante a sessão. Câmera e microfone em HTTP público são recusados. Um certificado inválido interrompe a navegação, mantém o endereço visível e não oferece continuar.
- **Agente.** O cliente nativo consulta `127.0.0.1:11434/api/tags` e `/api/chat` ao enviar uma pergunta. Exige um modelo instalado sem indicação de hospedagem remota. Não segue redirecionamentos nem usa proxy. A pergunta pode ter até 12.000 caracteres e a seleção autorizada, até 6.000. Mudar de contexto revoga a autorização. Fechar o painel não desfaz o envio anterior. O Ollama é um processo independente que precisa ser confiável.
- **Rede.** A filtragem de sub-recursos inclui destinos locais literais conhecidos e uma lista parcial de anúncios. As exceções do escudo não desativam a proteção dos destinos locais. Essa verificação não examina a resolução DNS e não cobre todo o tráfego do motor.
- **Distribuição.** O [iniciador](ATUALIZACOES.md) da versão 0.2.5 verifica o inventário assinado e o conteúdo da pasta da versão em toda abertura. O programa usa a instalação que estava íntegra no momento da verificação. A troca do próprio iniciador, a abertura direta do executável interno ou uma alteração posterior à conferência podem contornar essa proteção. Guarde o portátil em uma pasta com acesso de escrita restrito à sua conta e use o **Walden.exe** da raiz.

A chave em [updater/chave-publica.hex](updater/chave-publica.hex) serve apenas para verificação. A chave privada de publicação não pertence ao repositório. Alterações de chave pública, do iniciador, da origem dos downloads ou das decisões de permissão merecem revisão específica.
