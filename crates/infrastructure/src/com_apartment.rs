//! O apartamento COM multithread (MTA) da thread de controle de áudio, com o `unsafe` do COM
//! (só aqui; `audio_control` não tem `unsafe`).
//!
//! A thread entra no MTA antes de qualquer chamada do cpal: o cpal chama
//! `CoInitializeEx(STA)` na 1ª chamada de cada thread e não desfaz; numa thread já no MTA
//! isso só devolve `RPC_E_CHANGED_MODE` (tolerado pelo cpal) e ela continua no MTA. Uma
//! thread de controle STA fazia toda reabertura falhar (V1); o padrão do Windows também não
//! é mais ativado pela via assíncrona do cpal (ver `default_route`, V13-1).
#![allow(unsafe_code)]

/// Apartamento COM multithread da thread atual (desfeito ao sair).
pub(crate) struct MultiThreadedApartment(bool);

impl MultiThreadedApartment {
    #[cfg(windows)]
    pub fn enter() -> Self {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: inicializa o COM desta thread recém-criada; sem ponteiros envolvidos.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_err() {
            log::warn!("CoInitializeEx(MTA) na thread de áudio: {result:?}");
        }
        Self(result.is_ok())
    }

    #[cfg(not(windows))]
    pub fn enter() -> Self {
        Self(false)
    }

    /// A thread atual entrou ela mesma no MTA (testes; o MTA implícito, de uma thread sem COM
    /// num processo em que outra entrou, não conta).
    #[cfg(all(test, windows))]
    pub fn is_current() -> bool {
        use windows::Win32::System::Com::{
            APTTYPE, APTTYPE_MTA, APTTYPEQUALIFIER, APTTYPEQUALIFIER_IMPLICIT_MTA,
            CoGetApartmentType,
        };
        let mut kind = APTTYPE::default();
        let mut qualifier = APTTYPEQUALIFIER::default();
        // SAFETY: as duas saídas são locais válidas desta função.
        let got = unsafe { CoGetApartmentType(&mut kind, &mut qualifier) };
        got.is_ok() && kind == APTTYPE_MTA && qualifier != APTTYPEQUALIFIER_IMPLICIT_MTA
    }
}

impl Drop for MultiThreadedApartment {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.0 {
            // SAFETY: par do `CoInitializeEx` bem-sucedido nesta mesma thread.
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn entering_puts_the_thread_in_the_multithreaded_apartment() {
        std::thread::spawn(|| {
            assert!(!MultiThreadedApartment::is_current(), "antes, fora do MTA");
            let apartment = MultiThreadedApartment::enter();
            assert!(MultiThreadedApartment::is_current());
            drop(apartment);
        })
        .join()
        .unwrap();
    }
}
