//! Additional Windows process mitigations for Servo's script and layout workers.
//! These flags deliberately leave JIT enabled. They cannot restrict filesystem
//! or network access like a full AppContainer sandbox.
//!
//! Desde a Entrega 2 (Frente A), o processo de conteúdo nasce em um AppContainer
//! próprio (`Walden.Conteudo`): o lançamento é feito pelo servo-constellation no
//! patch padrão de scripts/motor.py, e restrict_content() falha fechado quando o
//! token do processo não confirma o container. LPAC segue descartado: o conjunto
//! lpac* necessário (D3D11, fontes e plugins de mídia dependem de ACEs de
//! ALL APPLICATION PACKAGES, que o LPAC nega) não pode ser confirmado sem a
//! validação em Windows. As provas da PoC da Entrega 1 continuam aqui, atrás de
//! WALDEN_POC_APPCONTAINER=1.
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessMitigationPolicy, ProcessChildProcessPolicy,
    ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetProcessMitigationPolicy,
};

pub fn configure_libraries() -> std::io::Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    let exe = std::env::current_exe()?;
    if exe.file_name().is_some_and(|n| n == "WaldenApp.exe") {
        // SAFETY: this process is starting, before any of Servo's worker threads.
        if unsafe {
            SetDefaultDllDirectories(
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        // Only the packaged media plugins may be discovered here. The developer
        // executable still uses the SDK configured by ambiente.ps1.
        for name in [
            "GST_PLUGIN_PATH",
            "GST_PLUGIN_PATH_1_0",
            "GST_PLUGIN_SYSTEM_PATH",
            "GST_PLUGIN_SYSTEM_PATH_1_0",
        ] {
            // SAFETY: on Windows before starting the event loop or worker threads.
            unsafe {
                std::env::set_var(name, "");
            }
        }
    }
    Ok(())
}

pub fn restrict_content() -> std::io::Result<()> {
    // Entrega 2 (Frente A): o conteúdo só roda dentro do AppContainer
    // Walden.Conteudo, criado no lançamento pelo servo-constellation (patch
    // padrão de scripts/motor.py). A confirmação aqui, antes de
    // servo::run_content_process, falha fechado: fora de um AppContainer, ou
    // quando o SID do token e o SID derivado do perfil Walden.Conteudo não
    // estão ambos presentes e iguais — TokenIsAppContainer sozinho aceita
    // qualquer AppContainer, e um None de qualquer lado (captura ou derivação
    // indisponível) nega, nunca passa.
    let estado = container_state();
    if !estado.em_container || estado.sid.is_none() || estado.sid != sid_do_perfil() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "processo de conteúdo fora do AppContainer Walden.Conteudo",
        ));
    }
    // The three structures in the SDK each contain a single 32-bit Flags union.
    // Preserve stronger inherited restrictions, then read the effective policy.
    for (policy, required) in [
        (ProcessChildProcessPolicy, 1u32),       // NoChildProcessCreation
        (ProcessExtensionPointDisablePolicy, 1), // DisableExtensionPoints
        (ProcessImageLoadPolicy, 3),             // NoRemoteImages | NoLowMandatoryLabelImages
    ] {
        let get = || {
            let mut flags = 0u32;
            // SAFETY: own process, exact DWORD size and a writable backing value.
            let ok = unsafe {
                GetProcessMitigationPolicy(
                    GetCurrentProcess(),
                    policy,
                    (&raw mut flags).cast(),
                    size_of::<u32>(),
                )
            };
            if ok == 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(flags)
            }
        };
        let flags = get()? | required;
        // SAFETY: flags and policy refer to matching Win32 structures above.
        if unsafe {
            SetProcessMitigationPolicy(policy, (&raw const flags).cast(), size_of::<u32>())
        } == 0
            || get()? & required != required
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

// ===== Prova de conceito: AppContainer (Entrega 1, Frente A) =====

/// Ativa as provas de diagnóstico da PoC (Entrega 1). O container em si é
/// padrão desde a Entrega 2; a variável liga apenas as sondas e os registros.
const POC_ENV: &str = "WALDEN_POC_APPCONTAINER";
/// Perfil AppContainer do processo de conteúdo. O nome precisa ser igual
/// ao do lançamento (scripts/motor.py, módulo walden_appcontainer).
const PERFIL: &str = "Walden.Conteudo";

/// As provas de diagnóstico da PoC estão ativas nesta execução?
fn poc_ativa() -> bool {
    std::env::var(POC_ENV).as_deref() == Ok("1")
}

struct ContainerState {
    em_container: bool,
    sid: Option<String>,
    integridade: Option<String>,
}

/// Entrega 2 (Frente A): garante ao SID do container a leitura/execução
/// (nunca gravação) da pasta de instalação e dos diretórios de plugins do
/// GStreamer configurados no ambiente. O roteiro de validação concede o
/// mesmo acesso para quem roda o checkout (reversível ao final); o
/// aplicativo garante o próprio caminho de execução — quem usa o pacote
/// sem rodar o roteiro também precisa do acesso, senão o processo de
/// conteúdo não lê o Walden nem os plugins de mídia. O mecanismo é o
/// mesmo do roteiro (`icacls`), idempotente: a ACE do SID é substituída,
/// nunca duplicada. A falha do `icacls` fica registrada e a inicialização
/// segue: em `C:\Program Files` a concessão nem é necessária ("Todos os
/// pacotes de aplicativos" já lê por herança). Se o conteúdo não subir, o
/// tempo limite do canal de bootstrap mostra o erro pela superfície
/// existente da interface.
pub fn conceder_leitura_instalacao() {
    use std::os::windows::process::CommandExt;
    let Some(sid) = sid_do_perfil() else {
        eprintln!(
            "Aviso: SID do AppContainer Walden.Conteudo indisponível; a concessão de leitura da instalação ficou sem aplicar."
        );
        return;
    };
    let mut pastas: Vec<std::path::PathBuf> = Vec::new();
    if let Some(diretorio) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
    {
        pastas.push(diretorio);
    }
    // No pacote, configure_libraries zera estas variáveis para o executável
    // da interface (os plugins descobertos ficam na pasta de aplicação, já
    // coberta acima); no desenvolvimento, o SDK configurado por ambiente.ps1
    // entra aqui e recebe a mesma concessão do roteiro de validação.
    for nome in [
        "GST_PLUGIN_PATH",
        "GST_PLUGIN_PATH_1_0",
        "GST_PLUGIN_SYSTEM_PATH",
        "GST_PLUGIN_SYSTEM_PATH_1_0",
    ] {
        if let Ok(valor) = std::env::var(nome) {
            if !valor.is_empty() {
                pastas.push(std::path::PathBuf::from(valor));
            }
        }
    }
    // Caminho completo do sistema: um icacls.exe na pasta do aplicativo não
    // pode vencer a busca de executáveis (reproduzido pelo mantenedor).
    let icacls = std::env::var("SystemRoot")
        .ok()
        .map(|raiz| {
            std::path::Path::new(&raiz)
                .join("System32")
                .join("icacls.exe")
        })
        .unwrap_or_else(|| std::path::PathBuf::from("icacls.exe"));
    for pasta in pastas {
        if !pasta.is_dir() {
            continue;
        }
        let resultado = std::process::Command::new(&icacls)
            // .arg consome o valor: pasta.display() é usado de novo abaixo
            // (E0382), então empresta.
            .arg(&pasta)
            .arg("/grant")
            .arg(format!("*{sid}:(OI)(CI)(RX)"))
            // CREATE_NO_WINDOW: sem a bandeira o icacls pisca um console a
            // cada chamada e leva de 330 a 650 ms (a mesma constante já é
            // usada em src/updates.rs; com ela, de 56 a 60 ms).
            .creation_flags(0x0800_0000)
            .output();
        // let…else não liga o erro (err não existe no ramo else, E0425):
        // match mantém o aviso com a causa.
        let saida = match resultado {
            Ok(saida) => saida,
            Err(err) => {
                eprintln!("Aviso: icacls indisponível para {}: {err}", pasta.display());
                continue;
            }
        };
        if !saida.status.success() {
            // Pasta cujas permissões o usuário não pode alterar (código 5,
            // "Acesso negado"): registra e segue.
            eprintln!(
                "Aviso: icacls falhou em {}: {}",
                pasta.display(),
                String::from_utf8_lossy(&saida.stderr).trim()
            );
        }
    }
}

/// Publica o descritor de segurança do canal de bootstrap do `ipc-channel`
/// remendado por scripts/motor.py. Somente o pipe do `IpcOneShotServer`
/// recebe o descritor; sem ele o processo de conteúdo leva 0x80070005 ao
/// abrir o canal e a interface fica parada em `accept()`. Formato testado
/// pelo mantenedor em Windows 11: acesso geral a SYSTEM e ao usuário,
/// leitura/gravação ao contêiner:
/// `D:(A;;GA;;;SY)(A;;GA;;;<SID do usuário>)(A;;GRGW;;;<SID do contêiner>)`.
/// A ausência de qualquer SID deixa o canal sem descritor: o conteúdo não
/// conecta e o tempo limite do lançamento mostra o erro.
pub fn publicar_sdl_do_canal() {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let Some(container) = sid_do_perfil() else {
        eprintln!(
            "Aviso: SID do AppContainer Walden.Conteudo indisponível; o canal de bootstrap fica sem descritor para o contêiner."
        );
        return;
    };
    let mut token = std::ptr::null_mut();
    // SAFETY: consulta de somente leitura ao token do próprio processo.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        eprintln!(
            "Aviso: token do usuário indisponível; o canal de bootstrap fica sem descritor para o contêiner."
        );
        return;
    }
    // Consulta em duas chamadas, como em container_state(): primeiro o
    // tamanho necessário, depois a captura em buffer completo.
    let mut tamanho = 0u32;
    let _ = unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut tamanho) };
    let mut usuario = None;
    if tamanho > 0 {
        let mut buffer = vec![0u8; tamanho as usize];
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                tamanho,
                &mut tamanho,
            )
        };
        if ok != 0 {
            // SAFETY: a consulta preencheu a estrutura no início do buffer.
            let registro = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
            if !registro.User.Sid.is_null() {
                usuario = sid_para_texto(registro.User.Sid);
            }
        }
    }
    // SAFETY: token aberto acima, apenas consulta.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
    let Some(usuario) = usuario else {
        eprintln!(
            "Aviso: SID do usuário indisponível; o canal de bootstrap fica sem descritor para o contêiner."
        );
        return;
    };
    // SAFETY: na inicialização da interface, antes de threads de trabalho.
    unsafe {
        std::env::set_var(
            "WALDEN_IPC_SERVER_SDDL",
            format!("D:(A;;GA;;;SY)(A;;GA;;;{usuario})(A;;GRGW;;;{container})"),
        );
    }
}

/// Provas 1 e 4 executadas dentro do processo de conteúdo, antes de o
/// Servo iniciar. Nenhuma prova derruba o processo: cada resultado é um
/// dado para VALIDACAO.md, não um erro fatal.
pub fn poc_provas_conteudo() {
    if !poc_ativa() {
        return;
    }
    let mut linhas = vec![format!(
        "poc-inicio {}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    )];
    let token = container_state();
    linhas.push(format!("prova1-appcontainer {}", token.em_container));
    if let Some(sid) = token.sid.as_ref() {
        linhas.push(format!("prova1-sid {sid}"));
    }
    if let Some(integridade) = token.integridade.as_ref() {
        linhas.push(format!("prova1-integridade {integridade}"));
    }
    linhas.push(format!("prova4-perfil {}", poc_sonda_perfil()));
    linhas.push(format!("prova4-leitura {}", poc_sonda_leitura()));
    linhas.push(format!("prova4-instalacao {}", poc_sonda_instalacao()));
    linhas.push(format!("prova4-execucao {}", poc_sonda_execucao()));
    poc_registrar(linhas, &token);
}

fn container_state() -> ContainerState {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
        TOKEN_APPCONTAINER_INFORMATION, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenAppContainerSid,
        TokenIntegrityLevel, TokenIsAppContainer,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut resultado = ContainerState {
        em_container: false,
        sid: None,
        integridade: None,
    };
    let mut token = std::ptr::null_mut();
    // SAFETY: consulta de somente leitura ao token do próprio processo.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return resultado;
    }
    let mut em_container: u32 = 0;
    let mut tamanho = 0u32;
    // SAFETY: endereço e tamanho exatos da estrutura esperada.
    let ok = unsafe {
        // TokenIsAppContainer devolve um DWORD único (a estrutura
        // TOKEN_IS_APPCONTAINER_INFO não existe no windows-sys 0.61).
        GetTokenInformation(
            token,
            TokenIsAppContainer,
            (&raw mut em_container).cast(),
            size_of::<u32>() as u32,
            &mut tamanho,
        )
    };
    resultado.em_container = ok != 0 && em_container != 0;

    // Buffer genérico: TokenIntegrityLevel devolve a estrutura seguida do
    // SID dentro do mesmo buffer.
    let mut buffer = [0u8; 256];
    if resultado.em_container {
        // O SID do container é escrito pelo sistema logo após a estrutura
        // TOKEN_APPCONTAINER_INFORMATION, dentro do MESMO buffer: uma
        // chamada com local só da estrutura falha por buffer insuficiente
        // e nunca devolve o SID. Consulta em duas chamadas: primeiro o
        // tamanho necessário, depois a captura com buffer completo.
        tamanho = 0;
        let _ = unsafe {
            GetTokenInformation(
                token,
                TokenAppContainerSid,
                std::ptr::null_mut(),
                0,
                &mut tamanho,
            )
        };
        if tamanho > 0 {
            let mut sid_buffer = vec![0u8; tamanho as usize];
            let ok = unsafe {
                GetTokenInformation(
                    token,
                    TokenAppContainerSid,
                    sid_buffer.as_mut_ptr().cast(),
                    tamanho,
                    &mut tamanho,
                )
            };
            if ok != 0 {
                // SAFETY: a consulta preencheu a estrutura no início do buffer.
                let container =
                    unsafe { &*sid_buffer.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>() };
                if !container.TokenAppContainer.is_null() {
                    resultado.sid = sid_para_texto(container.TokenAppContainer);
                }
            }
        }
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenIntegrityLevel,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut tamanho,
            )
        };
        if ok != 0 {
            let rotulo = unsafe { (&*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label };
            if !rotulo.Sid.is_null() {
                // SAFETY: SID devolvido pela consulta; a última
                // subautoridade do rótulo é o nível de integridade.
                let rid = unsafe {
                    let contador = *GetSidSubAuthorityCount(rotulo.Sid) as usize;
                    if contador > 0 {
                        *GetSidSubAuthority(rotulo.Sid, (contador - 1) as u32)
                    } else {
                        0
                    }
                };
                resultado.integridade = Some(format!("0x{rid:04x}"));
            }
        }
    }
    // SAFETY: token aberto acima, apenas consulta.
    unsafe { CloseHandle(token) };
    resultado
}

/// Converte um SID na forma textual (`S-1-…`) usada nos registros e na
/// comparação do gate com o SID derivado do perfil.
fn sid_para_texto(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;

    let mut texto: *mut u16 = std::ptr::null_mut();
    // SAFETY: SID válido devolvido por uma consulta ou pela derivação.
    if unsafe { ConvertSidToStringSidW(sid, &mut texto) } == 0 || texto.is_null() {
        return None;
    }
    unsafe {
        let mut fim = 0usize;
        while *texto.add(fim) != 0 {
            fim += 1;
        }
        let saida = String::from_utf16_lossy(std::slice::from_raw_parts(texto, fim));
        LocalFree(texto.cast());
        saida.into()
    }
}

type DerivarSidDoPerfilFn =
    unsafe extern "system" fn(*const u16, *mut windows_sys::Win32::Security::PSID) -> u32;

/// O SID do AppContainer do perfil Walden.Conteudo, derivado do nome pela
/// API do Windows na mesma forma textual de container_state(). None quando
/// a derivação não está disponível — o gate falha fechado sem a comparação.
fn sid_do_perfil() -> Option<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::PSID;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    // A derivação vive no KernelBase nas versões atuais, com a Userenv como
    // reserva; sem a API, o gate não tem com o que comparar e falha fechado.
    let nome: Vec<u16> = PERFIL.encode_utf16().chain([0]).collect();
    for biblioteca in ["KernelBase.dll", "Userenv.dll"] {
        let modulo: Vec<u16> = biblioteca.encode_utf16().chain([0]).collect();
        // SAFETY: nome de DLL do sistema terminado em nulo.
        let base = unsafe { LoadLibraryW(modulo.as_ptr()) };
        if base.is_null() {
            continue;
        }
        // SAFETY: nome da função do sistema terminado em nulo.
        let Some(derivar) = (unsafe {
            GetProcAddress(
                base,
                c"DeriveAppContainerSidFromAppContainerName".as_ptr().cast(),
            )
        }) else {
            continue;
        };
        let derivar: DerivarSidDoPerfilFn = unsafe { core::mem::transmute(derivar) };
        let mut sid: PSID = std::ptr::null_mut();
        // SAFETY: nome do perfil terminado em nulo; a saída é um SID alocado
        // pela API e liberado abaixo.
        let status = unsafe { derivar(nome.as_ptr(), &mut sid) };
        if status != 0 || sid.is_null() {
            continue;
        }
        let texto = sid_para_texto(sid);
        unsafe { LocalFree(sid.cast()) };
        return texto;
    }
    None
}

/// Tenta gravar um arquivo sonda e relata o resultado com o código do
/// sistema (5 = acesso negado). 3 (caminho inexistente) deixa a prova
/// inconclusiva e é resolvido pelo roteiro de validação.
fn poc_sonda(caminho: &std::path::Path) -> String {
    match std::fs::write(caminho, b"sonda") {
        Ok(()) => {
            // Limpa somente o arquivo que a própria sonda criou.
            let _ = std::fs::remove_file(caminho);
            "PERMITIDA (inesperado)".into()
        }
        Err(e) if e.raw_os_error() == Some(5) => "negada".into(),
        Err(e) if e.raw_os_error() == Some(3) => "inconclusiva (caminho inexistente)".into(),
        Err(e) => format!("inconclusiva ({e})"),
    }
}

/// Prova 4a: o perfil do usuário em %LOCALAPPDATA%\Walden não entra na
/// DACL de AppContainers padrão.
fn poc_sonda_perfil() -> String {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return "inconclusiva (LOCALAPPDATA ausente)".into();
    };
    poc_sonda(
        &std::path::Path::new(&base)
            .join("Walden")
            .join("poc-sonda.tmp"),
    )
}

/// Prova 4b: a pasta de instalação recebe, do roteiro de validação, apenas
/// leitura/execução para o SID do container.
fn poc_sonda_instalacao() -> String {
    match std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
    {
        Some(diretorio) => poc_sonda(&diretorio.join("poc-sonda.tmp")),
        None => "inconclusiva (sem pasta de instalação)".into(),
    }
}

/// Prova 4a (leitura): tentativa de LER o perfil do usuário em
/// %LOCALAPPDATA%\Walden. A listagem mede o direito de leitura da pasta;
/// quando ela é permitida, um arquivo existente também é lido. Um
/// AppContainer comum pode não negar essa leitura — a sonda mede, não
/// presume.
fn poc_sonda_leitura() -> String {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return "inconclusiva (LOCALAPPDATA ausente)".into();
    };
    let perfil = std::path::Path::new(&base).join("Walden");
    match std::fs::read_dir(&perfil) {
        Err(e) if e.raw_os_error() == Some(5) => "negada (listagem)".into(),
        Err(e) if e.raw_os_error() == Some(2) || e.raw_os_error() == Some(3) => {
            "inconclusiva (pasta inexistente)".into()
        }
        Err(e) => format!("inconclusiva ({e})"),
        Ok(entradas) => {
            for entrada in entradas.flatten() {
                let caminho = entrada.path();
                if caminho.is_file() {
                    return match std::fs::read(&caminho) {
                        Ok(_) => "PERMITIDA (inesperado)".into(),
                        Err(e) if e.raw_os_error() == Some(5) => "negada (arquivo)".into(),
                        Err(e) => format!("inconclusiva ({e})"),
                    };
                }
            }
            "inconclusiva (sem arquivo para ler)".into()
        }
    }
}

/// Prova 4c: a execução de programas já é negada pelo mitigador
/// NoChildProcessCreation (restrict_content). O AppContainer é uma segunda
/// camada: um processo filho herdaria as restrições do container.
fn poc_sonda_execucao() -> String {
    match std::process::Command::new("cmd.exe")
        .arg("/c")
        .arg("echo")
        .arg("sonda")
        .spawn()
    {
        Ok(mut filho) => {
            let _ = filho.kill();
            let _ = filho.wait();
            "PERMITIDA (inesperado)".into()
        }
        Err(e) if e.raw_os_error() == Some(5) => "negada (NoChildProcessCreation)".into(),
        Err(e) => format!("inconclusiva ({e})"),
    }
}

/// Grava as provas na pasta AC do próprio container (escrita permitida por
/// definição) ou, fora do container, em %TEMP%. Um arquivo por processo.
fn poc_registrar(linhas: Vec<String>, token: &ContainerState) {
    let destino = if token.em_container {
        std::env::var_os("LOCALAPPDATA").map(|base| {
            std::path::Path::new(&base)
                .join("Packages")
                .join(PERFIL)
                .join("AC")
                .join("poc-conteudo.log")
        })
    } else {
        None
    };
    let destino = destino.or_else(|| {
        std::env::var_os("TEMP")
            .or_else(|| std::env::var_os("TMP"))
            .map(|temp| std::path::Path::new(&temp).join("walden-poc-conteudo.log"))
    });
    let Some(destino) = destino else {
        return;
    };
    if let Some(pasta) = destino.parent() {
        let _ = std::fs::create_dir_all(pasta);
    }
    let destino = destino.with_file_name(format!("poc-conteudo-{}.log", std::process::id()));
    let registro = linhas.join("\n");
    let _ = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&destino)
        .and_then(|mut arquivo| {
            use std::io::Write;
            arquivo.write_all(registro.as_bytes())?;
            arquivo.write_all(b"\n")
        });
}
