//! Instância única: mutex nomeado do Windows e, para uma 2ª instância trazer a janela da
//! 1ª para a frente, o estado da 1ª numa memória nomeada de 4 bytes (vazia, o PID ou a marca
//! de "fechando").
//!
//! A 2ª instância procura a janela da 1ª (do mesmo PID, sem dono, visível, que não é caixa
//! de diálogo e com o título do app) e a ativa ela mesma: quem acabou de ser aberto pelo
//! usuário tem o direito de trazer uma janela para o primeiro plano. A 1ª avisa no começo do encerramento
//! ([`ClosingNotice`]: a memória passa a dizer "fechando"), antes de gravar os dados com a
//! janela ainda visível; aí a 2ª não procura janela e só espera o mutex, pelo prazo do
//! encerramento. Ela também espera o mutex entre as procuras (a janela da 1ª pode ter sumido
//! com o mutex ainda preso): solto, esta segue como a instância primária. O `unsafe` do
//! Win32 fica só em `win32`.
// Fora do Windows só sobra o esqueleto (sem mutex nem janelas para procurar).
#![cfg_attr(not(windows), allow(dead_code))]

use std::time::Duration;

/// Intervalo entre as procuras da janela (e prazo de cada espera pelo mutex).
const STEP: Duration = Duration::from_millis(100);

/// Nome base dos objetos do app (`Local\…`: por sessão de usuário).
#[cfg(windows)]
const BASE_NAME: &str = r"Local\Metronomo";

/// Uma janela de nível superior (o `HWND` como número; um dublê nos testes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowId(usize);

/// As operações de janela de que a 2ª instância precisa (Win32 real; um dublê nos testes).
trait WindowSystem {
    /// Janela visível, sem dono, que não é caixa de diálogo, do processo `pid` com o título
    /// `title`.
    fn find(&self, pid: u32, title: &str) -> Option<WindowId>;
    fn is_minimized(&self, window: WindowId) -> bool;
    /// Restaura uma janela minimizada (`SW_RESTORE`).
    fn restore(&self, window: WindowId);
    /// Mostra sem mudar o estado (`SW_SHOW`: uma maximizada continua maximizada).
    fn show(&self, window: WindowId);
    fn to_foreground(&self, window: WindowId);
    /// Pede que a janela se repinte toda (área inválida, sem esperar): sob o DWM, trazer uma
    /// janela para a frente não manda `WM_PAINT`, e a 1ª instância parada (sem prazos,
    /// RNF-04) só pintaria com entrada, como o mouse por cima (V13-2).
    fn repaint(&self, window: WindowId);
}

/// O que a memória nomeada diz da 1ª instância.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// Nada publicado (ainda não publicou, a publicação falhou ou não dá para ler).
    Unknown,
    /// Aberta, com este PID.
    Running(u32),
    /// Avisou que está fechando (grava os dados e vai soltar o mutex).
    Closing,
}

impl Owner {
    /// Valor de "fechando" na memória: os PIDs do Windows são múltiplos de 4, nunca este.
    const CLOSING_MARK: u32 = u32::MAX;

    /// Lê o valor da memória (0 = vazia, a marca de "fechando" ou o PID).
    fn decode(raw: u32) -> Self {
        match raw {
            0 => Self::Unknown,
            Self::CLOSING_MARK => Self::Closing,
            pid => Self::Running(pid),
        }
    }
}

/// O que a 2ª instância consulta da 1ª (memória nomeada e mutex; um dublê nos testes).
trait PrimaryProbe {
    /// O que a 1ª instância publicou.
    fn owner(&self) -> Owner;
    /// Espera a 1ª soltar o mutex por até `timeout`; `true` = esta instância ficou com ele.
    fn wait_release(&mut self, timeout: Duration) -> bool;
}

/// Resultado da procura pela 1ª instância (traduzido em [`Handoff`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchOutcome {
    /// A janela da 1ª foi trazida para a frente.
    Shown,
    /// A 1ª fechou e soltou o mutex: esta instância ficou com ele.
    Released,
    /// Nada deu certo no prazo.
    NotShown,
}

/// Restaura só a janela minimizada (nunca `SW_RESTORE` numa maximizada), a traz para a frente
/// e pede que ela se repinte: o quadro pintado já na frente arma a escada de assentamento
/// da 1ª instância (§4.3).
fn activate(windows: &dyn WindowSystem, window: WindowId) {
    if windows.is_minimized(window) {
        windows.restore(window);
    } else {
        windows.show(window);
    }
    windows.to_foreground(window);
    windows.repaint(window);
}

/// Quanto a 2ª instância espera a 1ª.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandoffWait {
    /// A 1ª está aberta (ou nada publicou): até a janela aparecer (ela pode ainda estar
    /// abrindo), contado desde o início da espera, a saída do aviso de "fechando" ou a troca
    /// de PID.
    pub window: Duration,
    /// A 1ª avisou que está fechando: até o mutex ser solto, contado desde o aviso; deve
    /// passar do prazo das gravações do encerramento.
    pub closing: Duration,
}

/// Quantas esperas de `STEP` cabem em `wait` (pelo menos uma).
fn rounds(wait: Duration) -> usize {
    usize::try_from(wait.as_millis() / STEP.as_millis())
        .unwrap_or(usize::MAX)
        .max(1)
}

/// O prazo da espera, em rodadas de `STEP`, para o que a 1ª publica a cada rodada. Só um
/// prazo vale por vez: o da janela conta desde a 1ª rodada, a saída do `Closing` ou a troca
/// de PID (outra instância assumiu); o do encerramento, desde o aviso.
struct Deadline {
    window_rounds: usize,
    closing_rounds: usize,
    /// O que a 1ª publicou na rodada anterior (`None` antes da 1ª).
    last: Option<Owner>,
    /// A rodada em que o prazo atual começou.
    since: usize,
}

impl Deadline {
    fn new(wait: HandoffWait) -> Self {
        Self {
            window_rounds: rounds(wait.window),
            closing_rounds: rounds(wait.closing),
            last: None,
            since: 0,
        }
    }

    /// A rodada em que o prazo de `owner`, publicado na rodada `round`, se esgota.
    fn end(&mut self, round: usize, owner: Owner) -> usize {
        if self.restarts(owner) {
            self.since = round;
        }
        self.last = Some(owner);
        let length = match owner {
            // A janela vai sumir: só o mutex, pelo tempo de a 1ª terminar de gravar.
            Owner::Closing => self.closing_rounds,
            // Aberta (ou sem PID, só o mutex): até a janela aparecer.
            Owner::Running(_) | Owner::Unknown => self.window_rounds,
        };
        self.since.saturating_add(length)
    }

    /// `owner` começa um prazo novo: a 1ª rodada, o aviso, a saída do aviso ou outro PID.
    fn restarts(&self, owner: Owner) -> bool {
        match (self.last, owner) {
            (None, _) => true,
            (Some(Owner::Closing), Owner::Closing) => false,
            (Some(Owner::Closing), _) | (Some(_), Owner::Closing) => true,
            (Some(Owner::Running(before)), Owner::Running(now)) => before != now,
            (Some(_), _) => false,
        }
    }
}

/// Procura a janela da 1ª instância a cada `STEP` e, entre as procuras, espera o mutex (ela
/// pode estar fechando), até o prazo de `wait` que vale para o que a 1ª publica agora
/// ([`Deadline`]).
fn hand_off(
    probe: &mut dyn PrimaryProbe,
    windows: &dyn WindowSystem,
    title: &str,
    wait: HandoffWait,
) -> SearchOutcome {
    let mut deadline = Deadline::new(wait);
    for round in 0_usize.. {
        let owner = probe.owner();
        // Sem PID (ou fechando) não há janela a procurar: só o mutex.
        if let Owner::Running(pid) = owner
            && let Some(window) = windows.find(pid, title)
        {
            activate(windows, window);
            return SearchOutcome::Shown;
        }
        if round >= deadline.end(round, owner) {
            break;
        }
        if probe.wait_release(STEP) {
            return SearchOutcome::Released;
        }
    }
    SearchOutcome::NotShown
}

/// Resultado de `SingleInstance::acquire`.
pub enum Instance {
    /// Esta é a única instância (fica com o mutex enquanto o `InstanceLock` viver).
    Primary(InstanceLock),
    /// Outra instância já está aberta.
    Secondary(RunningInstance),
}

/// O que a 2ª instância conseguiu fazer com a 1ª.
pub enum Handoff {
    /// A janela da 1ª foi trazida para a frente: esta pode sair.
    Shown,
    /// A 1ª fechou enquanto esta esperava: esta segue como a instância primária.
    Primary(InstanceLock),
    /// A janela não apareceu, nem o mutex foi solto, no prazo.
    NotShown,
}

/// Ponto de entrada da instância única.
pub struct SingleInstance;

impl SingleInstance {
    /// Fica com o mutex do app ou descobre a instância que já está aberta. `Err` = não deu
    /// para saber (o app segue sem instância única).
    pub fn acquire() -> Result<Instance, String> {
        #[cfg(windows)]
        {
            Self::acquire_named(BASE_NAME)
        }
        #[cfg(not(windows))]
        {
            Ok(Instance::Primary(InstanceLock::default()))
        }
    }
}

#[cfg(not(windows))]
/// Sem Windows não há instância única.
#[derive(Default)]
pub struct InstanceLock;

#[cfg(not(windows))]
impl InstanceLock {
    pub fn publish_problem(&self) -> Option<&str> {
        None
    }

    pub fn closing_notice(&self) -> ClosingNotice {
        ClosingNotice
    }
}

#[cfg(not(windows))]
/// Sem Windows não há quem avisar.
#[derive(Clone, Default)]
pub struct ClosingNotice;

#[cfg(not(windows))]
impl ClosingNotice {
    pub fn announce(&self) {}
}

#[cfg(not(windows))]
pub struct RunningInstance;

#[cfg(not(windows))]
impl RunningInstance {
    pub fn bring_to_front(self, _title: &str, _wait: HandoffWait) -> Handoff {
        Handoff::NotShown
    }
}

#[cfg(windows)]
pub use win32::{ClosingNotice, InstanceLock, RunningInstance};

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32 {
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use windows::Win32::Foundation::{
        CloseHandle, E_ACCESSDENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND,
        INVALID_HANDLE_VALUE, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0,
    };
    use windows::Win32::Graphics::Gdi::{
        RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
    };
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS,
        MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetClassNameW, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
    };
    use windows::core::{BOOL, HRESULT, HSTRING};

    use super::{
        Handoff, HandoffWait, Instance, Owner, PrimaryProbe, SearchOutcome, SingleInstance,
        WindowId, WindowSystem, hand_off,
    };

    /// Classe das caixas de diálogo do Windows (as mensagens do `rfd` também): uma caixa sem
    /// dono com o título do app não é a janela dele.
    const DIALOG_CLASS: &str = "#32770";

    /// O que fazer com o resultado do `CreateMutexW`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum MutexRole {
        /// Mutex criado agora: esta é a instância primária.
        Owner,
        /// Outra instância está aberta (o mutex já existia, ou ela roda elevada e esta
        /// não pode nem abri-lo: `ERROR_ACCESS_DENIED`).
        Taken,
        /// Outra falha: não dá para saber.
        Unavailable,
    }

    /// `created` = `Ok(já existia?)` ou o erro do `CreateMutexW`.
    fn mutex_role(created: Result<bool, HRESULT>) -> MutexRole {
        match created {
            Ok(false) => MutexRole::Owner,
            Ok(true) => MutexRole::Taken,
            Err(code) if code == E_ACCESSDENIED => MutexRole::Taken,
            Err(_) => MutexRole::Unavailable,
        }
    }

    /// Um handle do kernel, fechado ao soltar.
    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            // SAFETY: o handle é nosso e é fechado uma única vez.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Cria o mutex nomeado já como dono, se ninguém o tem (Win32 real; um dublê nos testes
    /// simula a 1ª instância elevada).
    trait MutexFactory {
        /// O handle e se o mutex já existia, ou o erro do `CreateMutexW`.
        fn create(&self, name: &HSTRING) -> windows::core::Result<(OwnedHandle, bool)>;
    }

    /// O `CreateMutexW` do Windows.
    struct Win32Mutexes;

    impl MutexFactory for Win32Mutexes {
        fn create(&self, name: &HSTRING) -> windows::core::Result<(OwnedHandle, bool)> {
            // SAFETY: nome válido terminado em nulo; atributos padrão.
            let created = unsafe { CreateMutexW(None, true, name) };
            // SAFETY: lido logo após a chamada, na mesma thread.
            let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            created.map(|handle| (OwnedHandle(handle), existed))
        }
    }

    /// Nomes dos objetos nomeados (o mutex e a memória com o PID).
    #[derive(Clone)]
    struct Names {
        mutex: HSTRING,
        memory: HSTRING,
    }

    impl Names {
        fn new(base: &str) -> Self {
            Self {
                mutex: HSTRING::from(format!("{base}.SingleInstance")),
                memory: HSTRING::from(format!("{base}.Instance")),
            }
        }
    }

    /// Mantém o mutex (e a memória com o PID) enquanto existir.
    pub struct InstanceLock {
        mutex: OwnedHandle,
        /// A memória com o PID (`None` se não pôde ser publicada).
        memory: Option<Rc<PidMemory>>,
        /// Por que o PID não foi publicado.
        problem: Option<String>,
    }

    impl InstanceLock {
        /// Fica com o mutex `mutex` (já possuído por esta thread) e publica o PID; uma falha
        /// fica guardada em [`publish_problem`](Self::publish_problem).
        fn publish(mutex: OwnedHandle, names: &Names) -> Self {
            let (memory, problem) = match PidMemory::publish(&names.memory, std::process::id()) {
                Ok(memory) => (Some(Rc::new(memory)), None),
                Err(problem) => (
                    None,
                    Some(format!(
                        "o PID não foi publicado ({problem}); uma 2ª instância não vai achar esta janela"
                    )),
                ),
            };
            Self {
                mutex,
                memory,
                problem,
            }
        }

        /// Por que o PID não foi publicado: a trava vem antes do log, e o `main` registra
        /// depois de instalá-lo.
        pub fn publish_problem(&self) -> Option<&str> {
            self.problem.as_deref()
        }

        /// O aviso de "fechando", para o começo do encerramento.
        pub fn closing_notice(&self) -> ClosingNotice {
            ClosingNotice {
                memory: self.memory.clone(),
            }
        }
    }

    impl Drop for InstanceLock {
        fn drop(&mut self) {
            // Solto antes de fechar: quem espera (uma 2ª instância) recebe o mutex já, sem
            // esperar a thread sair.
            // SAFETY: o mutex foi obtido por esta thread (criado como dono ou esperado).
            let _ = unsafe { ReleaseMutex(self.mutex.0) };
        }
    }

    /// Avisa que esta instância está fechando: a memória troca o PID pela marca de "fechando",
    /// e uma 2ª instância deixa de
    /// procurar a janela (que ainda aparece enquanto os dados são gravados, mas vai sumir) e
    /// só espera o mutex.
    #[derive(Clone, Default)]
    pub struct ClosingNotice {
        /// `None` = o PID nem foi publicado (ou não há instância única): nada a avisar.
        memory: Option<Rc<PidMemory>>,
    }

    impl ClosingNotice {
        pub fn announce(&self) {
            if let Some(memory) = &self.memory
                && let Err(problem) = memory.withdraw()
            {
                log::warn!("instância única: o aviso de encerramento falhou ({problem})");
            }
        }
    }

    /// A memória nomeada de 4 bytes com o PID desta instância; o handle a mantém viva.
    struct PidMemory {
        mapping: OwnedHandle,
        pid: u32,
    }

    impl PidMemory {
        /// Cria a memória `name` (ou abre a da 1ª instância, que pode ainda não a ter
        /// fechado) e grava `pid`.
        fn publish(name: &HSTRING, pid: u32) -> Result<Self, String> {
            // SAFETY: memória do arquivo de paginação (`INVALID_HANDLE_VALUE`), nome válido.
            let mapping = unsafe {
                CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4, name)
            }
            .map(OwnedHandle)
            .map_err(|e| format!("CreateFileMappingW: {}", e.message()))?;
            update_slot(&mapping, |slot| slot.store(pid, Ordering::Release))?;
            Ok(Self { mapping, pid })
        }

        /// Troca o PID pela marca de "fechando", se ainda é o desta instância (uma que
        /// assumiu depois mantém o dela).
        fn withdraw(&self) -> Result<(), String> {
            update_slot(&self.mapping, |slot| {
                let _ = slot.compare_exchange(
                    self.pid,
                    Owner::CLOSING_MARK,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            })
        }
    }

    /// Uma vista dos 4 bytes da memória, desfeita ao soltar.
    struct SlotView(MEMORY_MAPPED_VIEW_ADDRESS);

    impl SlotView {
        fn map(mapping: &OwnedHandle, access: FILE_MAP) -> Result<Self, String> {
            // SAFETY: o mapeamento tem 4 bytes e o handle é válido.
            let view = unsafe { MapViewOfFile(mapping.0, access, 0, 0, 4) };
            if view.Value.is_null() {
                return Err(format!(
                    "MapViewOfFile: {}",
                    windows::core::Error::from_thread().message()
                ));
            }
            Ok(Self(view))
        }

        /// Os 4 bytes, alinhados (a vista começa numa página).
        fn slot(&self) -> *const AtomicU32 {
            self.0.Value.cast::<AtomicU32>()
        }
    }

    impl Drop for SlotView {
        fn drop(&mut self) {
            // SAFETY: a vista veio de `MapViewOfFile` e nenhuma referência a ela sobrevive
            // (as de `load_slot` e `update_slot` não saem da função).
            let _ = unsafe { UnmapViewOfFile(self.0) };
        }
    }

    /// O valor da memória `mapping`, por uma vista só de leitura.
    fn load_slot(mapping: &OwnedHandle) -> Result<u32, String> {
        let view = SlotView::map(mapping, FILE_MAP_READ)?;
        // SAFETY: 4 bytes alinhados, vivos enquanto `view` existe; a vista é só de leitura e
        // a referência só faz a carga atômica (nenhuma escrita).
        Ok(unsafe { &*view.slot() }.load(Ordering::Acquire))
    }

    /// Roda `update` sobre o valor da memória `mapping`, por uma vista de escrita.
    fn update_slot(mapping: &OwnedHandle, update: impl FnOnce(&AtomicU32)) -> Result<(), String> {
        let view = SlotView::map(mapping, FILE_MAP_WRITE)?;
        // SAFETY: 4 bytes alinhados e graváveis, vivos enquanto `view` existe; a referência
        // não sai de `update` (o tempo de vida dela é o da chamada).
        update(unsafe { &*view.slot() });
        Ok(())
    }

    /// O que `PidMemory` gravou (`Unknown` também se a memória não existe ou não abre).
    fn read_owner(name: &HSTRING) -> Owner {
        // SAFETY: nome válido; só leitura.
        let Ok(mapping) = (unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, name) }) else {
            return Owner::Unknown;
        };
        let mapping = OwnedHandle(mapping);
        load_slot(&mapping).map_or(Owner::Unknown, Owner::decode)
    }

    impl SingleInstance {
        /// `acquire` com o nome base dado (os testes usam um nome por processo).
        pub(super) fn acquire_named(base: &str) -> Result<Instance, String> {
            let names = Names::new(base);
            let mutexes: Box<dyn MutexFactory> = Box::new(Win32Mutexes);
            match mutexes.create(&names.mutex) {
                Ok((mutex, existed)) => Ok(match mutex_role(Ok(existed)) {
                    MutexRole::Owner => Instance::Primary(InstanceLock::publish(mutex, &names)),
                    MutexRole::Taken | MutexRole::Unavailable => {
                        Instance::Secondary(RunningInstance {
                            names,
                            mutex: Some(mutex),
                            mutexes,
                        })
                    }
                }),
                Err(e) => match mutex_role(Err(e.code())) {
                    MutexRole::Taken => Ok(Instance::Secondary(RunningInstance {
                        names,
                        mutex: None,
                        mutexes,
                    })),
                    MutexRole::Owner | MutexRole::Unavailable => {
                        Err(format!("CreateMutexW: {}", e.message()))
                    }
                },
            }
        }
    }

    /// A instância que já está aberta.
    pub struct RunningInstance {
        names: Names,
        /// Handle do mutex dela (`None` se ela roda elevada e esta não pôde abri-lo).
        mutex: Option<OwnedHandle>,
        /// Sem o handle, cada espera tenta criar o mutex de novo por aqui.
        mutexes: Box<dyn MutexFactory>,
    }

    impl PrimaryProbe for RunningInstance {
        fn owner(&self) -> Owner {
            read_owner(&self.names.memory)
        }

        fn wait_release(&mut self, timeout: Duration) -> bool {
            let Some(mutex) = &self.mutex else {
                return self.create_after(timeout);
            };
            let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
            // SAFETY: handle válido do mutex, aberto por esta instância.
            let waited = unsafe { WaitForSingleObject(mutex.0, ms) };
            // Abandonado = a 1ª saiu sem soltar: o mutex passa a esta igual.
            waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED
        }
    }

    impl RunningInstance {
        /// Sem o handle do mutex (a 1ª roda elevada), não há em que esperar: tenta criá-lo
        /// de novo e, se esta ficou dona (a 1ª fechou), guarda o handle; senão o fecha e
        /// dorme `timeout`.
        fn create_after(&mut self, timeout: Duration) -> bool {
            if let Ok((mutex, existed)) = self.mutexes.create(&self.names.mutex)
                && mutex_role(Ok(existed)) == MutexRole::Owner
            {
                self.mutex = Some(mutex);
                return true;
            }
            std::thread::sleep(timeout);
            false
        }

        /// Traz a janela `title` da 1ª instância para a frente, esperando até `wait` por ela.
        pub fn bring_to_front(self, title: &str, wait: HandoffWait) -> Handoff {
            self.bring_to_front_with(&Win32Windows, title, wait)
        }

        /// `bring_to_front` com as janelas dadas (um dublê nos testes).
        fn bring_to_front_with(
            mut self,
            windows: &dyn WindowSystem,
            title: &str,
            wait: HandoffWait,
        ) -> Handoff {
            match hand_off(&mut self, windows, title, wait) {
                SearchOutcome::Shown => Handoff::Shown,
                SearchOutcome::NotShown => Handoff::NotShown,
                SearchOutcome::Released => match self.mutex.take() {
                    Some(mutex) => Handoff::Primary(InstanceLock::publish(mutex, &self.names)),
                    None => Handoff::NotShown,
                },
            }
        }
    }

    fn hwnd(window: WindowId) -> HWND {
        HWND(std::ptr::without_provenance_mut(window.0))
    }

    /// O que a procura pela janela leva ao `EnumWindows`.
    struct Search {
        pid: u32,
        title: Vec<u16>,
        found: Option<WindowId>,
    }

    impl Search {
        fn matches(&self, window: HWND) -> bool {
            let mut pid = 0u32;
            // SAFETY: `window` veio do `EnumWindows`; a saída é um local válido.
            unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
            if pid != self.pid {
                return false;
            }
            // SAFETY: consultas sobre uma janela válida, sem ponteiros.
            let owned = unsafe { GetWindow(window, GW_OWNER) }.is_ok();
            // SAFETY: idem.
            if owned || !unsafe { IsWindowVisible(window) }.as_bool() || is_dialog(window) {
                return false;
            }
            let mut text = vec![0u16; self.title.len() + 2];
            // SAFETY: o buffer é um slice válido e a API recebe o tamanho dele.
            let len = unsafe { GetWindowTextW(window, &mut text) };
            usize::try_from(len).is_ok_and(|len| text[..len] == self.title[..])
        }
    }

    /// Uma caixa de diálogo (classe `#32770`), como a mensagem de erro final da 1ª instância.
    fn is_dialog(window: HWND) -> bool {
        let mut class = [0u16; 16];
        // SAFETY: o buffer é um array local e a API recebe o tamanho dele; não manda
        // mensagem à janela.
        let len = unsafe { GetClassNameW(window, &mut class) };
        usize::try_from(len).is_ok_and(|len| {
            DIALOG_CLASS
                .encode_utf16()
                .eq(class[..len.min(class.len())].iter().copied())
        })
    }

    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` é o `&mut Search` passado a `EnumWindows`, vivo durante a chamada.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        if search.matches(window) {
            search.found = Some(WindowId(window.0.addr()));
            return BOOL(0);
        }
        BOOL(1)
    }

    /// As janelas do Windows.
    struct Win32Windows;

    impl WindowSystem for Win32Windows {
        fn find(&self, pid: u32, title: &str) -> Option<WindowId> {
            let mut search = Search {
                pid,
                title: title.encode_utf16().collect(),
                found: None,
            };
            // SAFETY: `visit` só usa `search` durante a chamada; parar cedo devolve erro,
            // ignorado.
            let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
            search.found
        }

        fn is_minimized(&self, window: WindowId) -> bool {
            // SAFETY: consulta sem ponteiros; um handle inválido só responde falso.
            unsafe { IsIconic(hwnd(window)) }.as_bool()
        }

        fn restore(&self, window: WindowId) {
            // SAFETY: sem ponteiros; a versão assíncrona só posta o pedido à thread da janela
            // (de outro processo) sem esperar a resposta, e um handle inválido só falha.
            let _ = unsafe { ShowWindowAsync(hwnd(window), SW_RESTORE) };
        }

        fn show(&self, window: WindowId) {
            // SAFETY: idem.
            let _ = unsafe { ShowWindowAsync(hwnd(window), SW_SHOW) };
        }

        fn to_foreground(&self, window: WindowId) {
            // SAFETY: idem.
            let _ = unsafe { SetForegroundWindow(hwnd(window)) };
        }

        fn repaint(&self, window: WindowId) {
            // SAFETY: sem ponteiros; só invalida a janela (o `WM_PAINT` é da thread dela, sem
            // `RDW_UPDATENOW`: não espera a outra instância), e um handle inválido só falha.
            let _ = unsafe {
                RedrawWindow(
                    Some(hwnd(window)),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
                )
            };
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::tests::FakeWindows;
        use super::*;
        use std::cell::Cell;
        use std::sync::mpsc;
        use windows::Win32::Foundation::{E_FAIL, ERROR_ACCESS_DENIED, LRESULT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, UnregisterClassW,
            WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
        };
        use windows::core::PCWSTR;

        const TEST_WAIT: HandoffWait = HandoffWait {
            window: Duration::from_secs(3),
            closing: Duration::from_secs(3),
        };

        fn base(tag: &str) -> String {
            format!(r"Local\MetronomoTest-{}-{tag}", std::process::id())
        }

        fn secondary(base: &str) -> RunningInstance {
            match SingleInstance::acquire_named(base) {
                Ok(Instance::Secondary(running)) => running,
                Ok(Instance::Primary(_)) => panic!("esperava secundária"),
                Err(e) => panic!("{e}"),
            }
        }

        #[test]
        fn access_denied_means_another_instance_is_open() {
            assert_eq!(mutex_role(Ok(false)), MutexRole::Owner);
            assert_eq!(mutex_role(Ok(true)), MutexRole::Taken);
            // A 1ª roda elevada: esta não pode nem abrir o mutex, mas ele existe.
            assert_eq!(E_ACCESSDENIED, ERROR_ACCESS_DENIED.to_hresult());
            assert_eq!(mutex_role(Err(E_ACCESSDENIED)), MutexRole::Taken);
            assert_eq!(mutex_role(Err(E_FAIL)), MutexRole::Unavailable);
        }

        #[test]
        fn first_is_primary_second_is_secondary_and_primary_again_after_drop() {
            let base = base("ciclo");
            let first = SingleInstance::acquire_named(&base).unwrap();
            assert!(matches!(first, Instance::Primary(_)));
            let running = secondary(&base);
            assert_eq!(
                running.owner(),
                Owner::Running(std::process::id()),
                "PID publicado"
            );
            drop(running);
            drop(first);
            assert!(matches!(
                SingleInstance::acquire_named(&base),
                Ok(Instance::Primary(_))
            ));
        }

        /// A 1ª instância numa thread própria (o mutex é de quem o criou); `closing` = já
        /// avisou que está fechando.
        fn primary_in_thread(
            base: &str,
            closing: bool,
        ) -> (mpsc::Sender<()>, std::thread::JoinHandle<()>) {
            let (ready_tx, ready_rx) = mpsc::channel();
            let (drop_tx, drop_rx) = mpsc::channel::<()>();
            let base = base.to_owned();
            let thread = std::thread::spawn(move || {
                let Ok(Instance::Primary(lock)) = SingleInstance::acquire_named(&base) else {
                    panic!("esperava primária");
                };
                assert_eq!(lock.publish_problem(), None);
                if closing {
                    lock.closing_notice().announce();
                }
                ready_tx.send(()).unwrap();
                let _ = drop_rx.recv();
                drop(lock);
            });
            ready_rx.recv().unwrap();
            (drop_tx, thread)
        }

        #[test]
        fn a_held_mutex_without_a_window_is_not_shown() {
            let base = base("preso");
            let (release, thread) = primary_in_thread(&base, false);
            let windows = FakeWindows::default();
            let outcome = secondary(&base).bring_to_front_with(
                &windows,
                "Metrônomo",
                HandoffWait {
                    window: Duration::from_millis(300),
                    closing: Duration::from_millis(300),
                },
            );
            assert!(matches!(outcome, Handoff::NotShown));
            assert!(windows.asked() >= 1, "procurou a janela pelo PID publicado");
            release.send(()).unwrap();
            thread.join().unwrap();
            assert!(matches!(
                SingleInstance::acquire_named(&base),
                Ok(Instance::Primary(_))
            ));
        }

        #[test]
        fn a_first_instance_that_closes_hands_over_the_mutex() {
            let base = base("fechando");
            let (release, thread) = primary_in_thread(&base, false);
            let running = secondary(&base);
            let closer = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                release.send(()).unwrap();
            });
            let windows = FakeWindows::default();
            let outcome = running.bring_to_front_with(&windows, "Metrônomo", TEST_WAIT);
            closer.join().unwrap();
            thread.join().unwrap();
            let Handoff::Primary(lock) = outcome else {
                panic!("esperava seguir como primária");
            };
            let third = secondary(&base);
            assert_eq!(
                third.owner(),
                Owner::Running(std::process::id()),
                "PID republicado"
            );
            drop(third);
            drop(lock);
        }

        /// A 1ª instância numa thread que termina sem soltar o mutex (`forget` da trava, como
        /// um processo que morre): o mutex fica abandonado.
        fn abandoned_primary(base: &str) {
            let base = base.to_owned();
            std::thread::spawn(move || {
                let Ok(Instance::Primary(lock)) = SingleInstance::acquire_named(&base) else {
                    panic!("esperava primária");
                };
                std::mem::forget(lock);
            })
            .join()
            .unwrap();
        }

        /// A 1ª que morre sem soltar o mutex (`WAIT_ABANDONED`, I11-6): a 2ª o recebe já na 1ª
        /// espera, segue como primária e publica o PID dela.
        #[test]
        fn an_abandoned_mutex_hands_over_on_the_first_wait() {
            let base = base("abandonado");
            abandoned_primary(&base);
            let running = secondary(&base);
            let windows = FakeWindows::default();
            let outcome = running.bring_to_front_with(&windows, "Metrônomo", TEST_WAIT);
            let Handoff::Primary(lock) = outcome else {
                panic!("esperava seguir como primária");
            };
            assert_eq!(
                windows.asked(),
                1,
                "uma procura só: a 1ª espera já deu o mutex"
            );
            let third = secondary(&base);
            assert_eq!(
                third.owner(),
                Owner::Running(std::process::id()),
                "PID publicado"
            );
            drop(third);
            drop(lock);
        }

        /// Fechar e reabrir logo (I6-2): a 1ª avisa antes de gravar os dados, com a janela
        /// ainda visível; a 2ª não a ativa e assume quando o mutex é solto.
        #[test]
        fn a_first_instance_that_announced_closing_is_waited_not_shown() {
            let base = base("avisou");
            let (release, thread) = primary_in_thread(&base, true);
            let running = secondary(&base);
            assert_eq!(running.owner(), Owner::Closing, "o aviso troca o PID");
            let closer = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                release.send(()).unwrap();
            });
            // A janela que está fechando ainda seria achada.
            let windows = FakeWindows::appearing_after(0);
            let outcome = running.bring_to_front_with(&windows, "Metrônomo", TEST_WAIT);
            closer.join().unwrap();
            thread.join().unwrap();
            let Handoff::Primary(lock) = outcome else {
                panic!("esperava seguir como primária");
            };
            assert_eq!(
                windows.asked(),
                0,
                "não procurou a janela que está fechando"
            );
            assert!(windows.calls.borrow().is_empty());
            drop(lock);
        }

        /// Criação do mutex que nega acesso nas `denied` primeiras vezes (a 1ª roda elevada)
        /// e depois cria de verdade (ela fechou).
        struct ElevatedThenClosed {
            denied: usize,
            calls: Rc<Cell<usize>>,
        }

        impl MutexFactory for ElevatedThenClosed {
            fn create(&self, name: &HSTRING) -> windows::core::Result<(OwnedHandle, bool)> {
                let call = self.calls.get();
                self.calls.set(call + 1);
                if call < self.denied {
                    Err(E_ACCESSDENIED.into())
                } else {
                    Win32Mutexes.create(name)
                }
            }
        }

        /// Com a 1ª elevada (sem handle do mutex), a 2ª tenta criá-lo a cada espera e segue
        /// como primária quando ela fecha (I8-5).
        #[test]
        fn without_the_handle_the_mutex_is_created_again_when_the_elevated_first_closes() {
            let base = base("elevada");
            let calls = Rc::new(Cell::new(0));
            let running = RunningInstance {
                names: Names::new(&base),
                mutex: None,
                mutexes: Box::new(ElevatedThenClosed {
                    denied: 3,
                    calls: Rc::clone(&calls),
                }),
            };
            let windows = FakeWindows::default();
            let outcome = running.bring_to_front_with(&windows, "Metrônomo", TEST_WAIT);
            let Handoff::Primary(lock) = outcome else {
                panic!("esperava seguir como primária");
            };
            assert_eq!(calls.get(), 4, "três negadas, a quarta criou");
            let third = secondary(&base);
            assert_eq!(
                third.owner(),
                Owner::Running(std::process::id()),
                "PID publicado"
            );
            drop(third);
            drop(lock);
        }

        /// Um aviso atrasado não apaga o PID de quem assumiu depois.
        #[test]
        fn a_late_notice_keeps_the_pid_of_the_instance_that_took_over() {
            let name = HSTRING::from(format!("{}.Instance", base("aviso-atrasado")));
            let closing = PidMemory::publish(&name, 7).unwrap();
            let took_over = PidMemory::publish(&name, 9).unwrap();
            closing.withdraw().unwrap();
            assert_eq!(read_owner(&name), Owner::Running(9));
            took_over.withdraw().unwrap();
            assert_eq!(read_owner(&name), Owner::Closing);
        }

        /// Sem memória publicada (a publicação falhou) não é "fechando" (I6-8).
        #[test]
        fn a_missing_or_empty_memory_is_unknown_not_closing() {
            let name = HSTRING::from(format!("{}.Instance", base("sem-memoria")));
            assert_eq!(read_owner(&name), Owner::Unknown);
            let memory = PidMemory::publish(&name, 0).unwrap();
            assert_eq!(read_owner(&name), Owner::Unknown, "memória ainda vazia");
            drop(memory);
        }

        /// A publicação do PID que falha (I6-4): a trava guarda o motivo para o log, e o aviso
        /// de "fechando" não tem o que gravar.
        #[test]
        fn a_failed_pid_publication_is_kept_and_the_notice_writes_nothing() {
            // `\` só vale depois do prefixo do espaço de nomes: o nome não pode ser criado.
            let invalid = HSTRING::from(format!(r"{}\a\b", base("sem-pid")));
            let Err(expected) = PidMemory::publish(&invalid, 7) else {
                panic!("esperava a publicação falhar");
            };
            let names = Names {
                memory: invalid.clone(),
                ..Names::new(&base("sem-pid"))
            };
            let (mutex, _) = Win32Mutexes.create(&names.mutex).unwrap();
            let lock = InstanceLock::publish(mutex, &names);
            let problem = lock.publish_problem().expect("motivo guardado");
            assert!(problem.contains(&expected), "{problem}");
            assert!(lock.memory.is_none());
            let notice = lock.closing_notice();
            assert!(notice.memory.is_none(), "nada a avisar");
            notice.announce();
            assert_eq!(read_owner(&invalid), Owner::Unknown, "nada gravado");
        }

        /// Janelas reais de nível superior, destruídas (e a classe desregistrada) ao soltar.
        struct RealWindows {
            class: HSTRING,
            created: Vec<HWND>,
        }

        unsafe extern "system" fn test_window_proc(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            // SAFETY: repassa a mensagem recebida, com os mesmos argumentos.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }

        impl RealWindows {
            fn register(class: &str) -> Self {
                let class = HSTRING::from(class);
                let description = WNDCLASSW {
                    lpfnWndProc: Some(test_window_proc),
                    lpszClassName: PCWSTR(class.as_ptr()),
                    ..WNDCLASSW::default()
                };
                // SAFETY: a descrição e o nome da classe vivem durante a chamada.
                assert_ne!(unsafe { RegisterClassW(&raw const description) }, 0);
                Self {
                    class,
                    created: Vec::new(),
                }
            }

            /// Uma janela `class` (a do teste se `None`) com `title`, sem ativar.
            fn create(
                &mut self,
                class: Option<&HSTRING>,
                title: &str,
                visible: bool,
                owner: Option<HWND>,
            ) -> HWND {
                let class = class.unwrap_or(&self.class);
                let style = if visible {
                    WS_POPUP | WS_VISIBLE
                } else {
                    WS_POPUP
                };
                // SAFETY: classe registrada (ou do sistema) e textos válidos durante a
                // chamada; sem parâmetro de criação.
                let window = unsafe {
                    CreateWindowExW(
                        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                        class,
                        &HSTRING::from(title),
                        style,
                        0,
                        0,
                        40,
                        40,
                        owner,
                        None,
                        None,
                        None,
                    )
                }
                .unwrap();
                self.created.push(window);
                window
            }
        }

        impl Drop for RealWindows {
            fn drop(&mut self) {
                // As com dono primeiro (a ordem inversa da criação).
                for window in self.created.drain(..).rev() {
                    // SAFETY: janela criada por esta thread.
                    let _ = unsafe { DestroyWindow(window) };
                }
                // SAFETY: nome da classe registrada acima; sem janelas dela.
                let _ = unsafe { UnregisterClassW(&self.class, None) };
            }
        }

        /// `Win32Windows::find` com janelas reais (I6-6): só a visível, sem dono, que não é
        /// caixa de diálogo e com o título exato.
        #[test]
        fn find_accepts_only_the_visible_unowned_app_window_with_the_exact_title() {
            let pid = std::process::id();
            let app = format!("Metrônomo teste {pid}");
            let mut real = RealWindows::register(&format!("MetronomoTesteJanela{pid}"));
            let title = |case: &str| format!("{app} {case}");
            let find = |case: &str| Win32Windows.find(pid, &title(case));

            let shown = real.create(None, &title("visível"), true, None);
            assert_eq!(find("visível"), Some(WindowId(shown.0.addr())));

            real.create(None, &title("com dono"), true, Some(shown));
            assert_eq!(find("com dono"), None, "janela com dono");

            real.create(None, &title("oculta"), false, None);
            assert_eq!(find("oculta"), None, "janela oculta");

            real.create(None, &format!("{} (2)", title("longa")), true, None);
            assert_eq!(find("longa"), None, "título mais longo que contém o do app");

            let dialog = HSTRING::from(DIALOG_CLASS);
            real.create(Some(&dialog), &title("caixa"), true, None);
            assert_eq!(find("caixa"), None, "caixa de mensagem (#32770)");

            assert_eq!(
                Win32Windows.find(pid.wrapping_add(1), &title("visível")),
                None,
                "outro processo"
            );
        }

        /// `Win32Windows::repaint` deixa a janela com área inválida, e a thread dela recebe um
        /// `WM_PAINT` (o quadro que a 1ª instância parada pinta já na frente, V13-2).
        #[test]
        fn repaint_queues_a_paint_with_an_invalid_area() {
            use windows::Win32::Foundation::RECT;
            use windows::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
            use windows::Win32::UI::WindowsAndMessaging::{
                MSG, PM_NOREMOVE, PeekMessageW, WM_PAINT,
            };
            let pid = std::process::id();
            let mut real = RealWindows::register(&format!("MetronomoTesteRepinta{pid}"));
            let window = real.create(None, "Metrônomo teste repintura", true, None);
            // SAFETY: janela desta thread; sem retângulo (valida tudo).
            let _ = unsafe { ValidateRect(Some(window), None) };
            let mut area = RECT::default();
            // SAFETY: janela desta thread e saída local válida.
            let dirty = |area: &mut RECT| unsafe { GetUpdateRect(window, Some(area), false) };
            assert!(!dirty(&mut area).as_bool(), "validada, nada a pintar");
            Win32Windows.repaint(WindowId(window.0.addr()));
            assert!(dirty(&mut area).as_bool(), "a janela toda inválida");
            assert!(area.right > area.left && area.bottom > area.top);
            let mut message = MSG::default();
            // SAFETY: saída local válida; só espia a fila desta thread.
            let queued = unsafe {
                PeekMessageW(
                    &raw mut message,
                    Some(window),
                    WM_PAINT,
                    WM_PAINT,
                    PM_NOREMOVE,
                )
            };
            assert!(queued.as_bool(), "WM_PAINT na fila da thread da janela");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// Janelas de mentira: a janela aparece depois de `appears_after` procuras.
    #[derive(Default)]
    pub(super) struct FakeWindows {
        pub appears_after: Option<usize>,
        pub minimized: bool,
        asked: Cell<usize>,
        pub calls: RefCell<Vec<&'static str>>,
    }

    impl FakeWindows {
        /// A janela aparece na procura de número `after + 1`.
        pub fn appearing_after(after: usize) -> Self {
            Self {
                appears_after: Some(after),
                ..Self::default()
            }
        }

        pub fn asked(&self) -> usize {
            self.asked.get()
        }
    }

    impl WindowSystem for FakeWindows {
        fn find(&self, pid: u32, title: &str) -> Option<WindowId> {
            assert_eq!(title, "Metrônomo");
            let asked = self.asked.get();
            self.asked.set(asked + 1);
            self.appears_after
                .filter(|&after| asked >= after)
                .map(|_| WindowId(usize::try_from(pid).unwrap()))
        }

        fn is_minimized(&self, _window: WindowId) -> bool {
            self.minimized
        }

        fn restore(&self, _window: WindowId) {
            self.calls.borrow_mut().push("restore");
        }

        fn show(&self, _window: WindowId) {
            self.calls.borrow_mut().push("show");
        }

        fn to_foreground(&self, _window: WindowId) {
            self.calls.borrow_mut().push("foreground");
        }

        fn repaint(&self, _window: WindowId) {
            self.calls.borrow_mut().push("repaint");
        }
    }

    /// A 1ª instância de mentira: PID, quando avisa que está fechando (o PID some), quando
    /// outra instância assume (com o PID dela) e quando solta o mutex (contados em esperas).
    struct FakePrimary {
        pid: Option<u32>,
        closing_after: Option<usize>,
        took_over: Option<(usize, u32)>,
        released_after: Option<usize>,
        waits: usize,
    }

    impl PrimaryProbe for FakePrimary {
        fn owner(&self) -> Owner {
            if let Some((after, pid)) = self.took_over
                && self.waits >= after
            {
                Owner::Running(pid)
            } else if self.closing_after.is_some_and(|after| self.waits >= after) {
                Owner::Closing
            } else {
                self.pid.map_or(Owner::Unknown, Owner::Running)
            }
        }

        fn wait_release(&mut self, timeout: Duration) -> bool {
            assert_eq!(timeout, STEP);
            self.waits += 1;
            self.released_after.is_some_and(|after| self.waits > after)
        }
    }

    fn primary(pid: Option<u32>) -> FakePrimary {
        FakePrimary {
            pid,
            closing_after: None,
            took_over: None,
            released_after: None,
            waits: 0,
        }
    }

    /// Os mesmos 3 s para os dois casos.
    const WAIT: HandoffWait = HandoffWait {
        window: Duration::from_secs(3),
        closing: Duration::from_secs(3),
    };

    /// Os prazos do app: 4 s pela janela, 12 s pelo encerramento.
    const APP_WAIT: HandoffWait = HandoffWait {
        window: Duration::from_secs(4),
        closing: Duration::from_secs(12),
    };

    #[test]
    fn a_minimized_window_is_restored_and_brought_forward() {
        let windows = FakeWindows {
            appears_after: Some(0),
            minimized: true,
            ..FakeWindows::default()
        };
        let outcome = hand_off(&mut primary(Some(7)), &windows, "Metrônomo", WAIT);
        assert_eq!(outcome, SearchOutcome::Shown);
        assert_eq!(
            *windows.calls.borrow(),
            ["restore", "foreground", "repaint"]
        );
    }

    #[test]
    fn a_maximized_or_normal_window_is_only_shown() {
        let windows = FakeWindows {
            appears_after: Some(0),
            ..FakeWindows::default()
        };
        assert_eq!(
            hand_off(&mut primary(Some(7)), &windows, "Metrônomo", WAIT),
            SearchOutcome::Shown
        );
        assert_eq!(
            *windows.calls.borrow(),
            ["show", "foreground", "repaint"],
            "sem SW_RESTORE: a maximizada continua maximizada"
        );
    }

    #[test]
    fn waits_for_the_window_of_a_first_instance_still_opening() {
        let windows = FakeWindows {
            appears_after: Some(5),
            ..FakeWindows::default()
        };
        let mut probe = primary(Some(7));
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", WAIT),
            SearchOutcome::Shown
        );
        assert_eq!(windows.asked(), 6);
        assert_eq!(probe.waits, 5, "100 ms entre as procuras");
    }

    #[test]
    fn no_window_within_the_deadline_is_not_shown() {
        let windows = FakeWindows::default();
        let mut probe = primary(Some(7));
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", WAIT),
            SearchOutcome::NotShown
        );
        assert_eq!(probe.waits, 30, "3 s em passos de 100 ms");
        assert!(windows.calls.borrow().is_empty());
    }

    #[test]
    fn without_the_pid_the_window_is_never_looked_up() {
        let windows = FakeWindows {
            appears_after: Some(0),
            ..FakeWindows::default()
        };
        assert_eq!(
            hand_off(&mut primary(None), &windows, "Metrônomo", WAIT),
            SearchOutcome::NotShown
        );
        assert_eq!(windows.asked(), 0);
    }

    #[test]
    fn a_first_instance_closing_releases_the_mutex_to_this_one() {
        let windows = FakeWindows::default();
        let mut probe = FakePrimary {
            released_after: Some(2),
            ..primary(Some(7))
        };
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", WAIT),
            SearchOutcome::Released
        );
        assert_eq!(probe.waits, 3);
    }

    /// Fechar e reabrir logo (I6-2): a 1ª avisa que está fechando (o PID some) com a janela
    /// ainda visível; a 2ª para de procurá-la e assume quando o mutex é solto.
    #[test]
    fn a_first_instance_that_announces_closing_is_not_looked_up_again() {
        // A janela da 1ª, ainda abrindo, aparece na 3ª procura; o aviso vem antes.
        let windows = FakeWindows {
            appears_after: Some(2),
            ..FakeWindows::default()
        };
        let mut probe = FakePrimary {
            closing_after: Some(1),
            released_after: Some(4),
            ..primary(Some(7))
        };
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", WAIT),
            SearchOutcome::Released
        );
        assert_eq!(windows.asked(), 1, "sem procura depois do aviso");
        assert!(windows.calls.borrow().is_empty(), "nada foi ativado");
        assert_eq!(probe.waits, 5);
    }

    /// A 1ª avisou que está fechando e ainda grava (até 10 s): a 2ª espera o mutex além dos
    /// 4 s da janela e assume quando ele é solto, aos 8 s (I6-7).
    #[test]
    fn a_first_instance_still_saving_after_the_window_deadline_hands_over() {
        let windows = FakeWindows::default();
        let mut probe = FakePrimary {
            closing_after: Some(10),
            released_after: Some(80),
            ..primary(Some(7))
        };
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", APP_WAIT),
            SearchOutcome::Released
        );
        assert_eq!(probe.waits, 81);
        assert_eq!(windows.asked(), 10, "só procurou antes do aviso");
    }

    /// O prazo do encerramento conta desde o aviso; sem o mutex nele, desiste.
    #[test]
    fn the_closing_deadline_counts_from_the_notice() {
        let windows = FakeWindows::default();
        let mut probe = FakePrimary {
            closing_after: Some(30),
            ..primary(Some(7))
        };
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", APP_WAIT),
            SearchOutcome::NotShown
        );
        assert_eq!(probe.waits, 30 + 120, "3 s procurando + 12 s desde o aviso");
    }

    /// Outra instância assume depois do aviso (I7-2): o prazo da janela recomeça com o PID
    /// novo, não conta desde o início da espera.
    #[test]
    fn the_window_deadline_restarts_when_another_instance_takes_over() {
        let windows = FakeWindows::appearing_after(15);
        let mut probe = FakePrimary {
            closing_after: Some(10),
            took_over: Some((60, 9)),
            ..primary(Some(7))
        };
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", APP_WAIT),
            SearchOutcome::Shown
        );
        assert_eq!(
            probe.waits, 65,
            "janela achada 5 procuras depois de assumir"
        );
        assert_eq!(windows.asked(), 16, "10 antes do aviso, 6 com o PID novo");
    }

    /// Nada publicado (a publicação do PID falhou) não é "fechando": valem os 4 s, sem
    /// procurar janela (I6-8).
    #[test]
    fn an_unknown_first_instance_gets_only_the_window_deadline() {
        let windows = FakeWindows::appearing_after(0);
        let mut probe = primary(None);
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", APP_WAIT),
            SearchOutcome::NotShown
        );
        assert_eq!(probe.waits, 40);
        assert_eq!(windows.asked(), 0);
    }

    /// A memória guarda vazio, PID ou a marca de "fechando", sem confundir os três.
    #[test]
    fn the_memory_value_tells_empty_running_and_closing_apart() {
        assert_eq!(Owner::decode(0), Owner::Unknown);
        assert_eq!(Owner::decode(4242), Owner::Running(4242));
        assert_eq!(Owner::decode(Owner::CLOSING_MARK), Owner::Closing);
    }

    /// Sem aviso, a 1ª viva sem janela continua valendo os 4 s.
    #[test]
    fn without_the_notice_only_the_window_deadline_applies() {
        let windows = FakeWindows::default();
        let mut probe = primary(Some(7));
        assert_eq!(
            hand_off(&mut probe, &windows, "Metrônomo", APP_WAIT),
            SearchOutcome::NotShown
        );
        assert_eq!(probe.waits, 40);
    }
}
