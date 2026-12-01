//! Seguir o dispositivo padrão do Windows (V13-1).
//!
//! O padrão é aberto pelo endpoint que era o padrão na abertura (`IMMDevice::Activate`,
//! síncrono na thread de controle, no MTA), e não pelo dispositivo “padrão” virtual do cpal:
//! esse ativa o cliente com `ActivateAudioInterfaceAsync`, cujo trabalho roda nas threads do
//! pool do Windows, e registra um `IMMNotificationClient` cujos avisos de estado
//! (`OnDeviceStateChanged`/`OnDeviceRemoved`) chamam `CoInitializeEx(STA)` na thread do
//! Windows que os entrega, sem desfazer. Uma thread do pool que vira STA faz toda
//! `ActivateAudioInterfaceAsync` seguinte do processo falhar com `RPC_E_CHANGED_MODE` (até
//! fechar o app). Sem o monitor do cpal, a troca do padrão é vista aqui, por consulta
//! periódica na thread de controle, e informada pelo mesmo caminho dos erros do cpal (§4.4).

use crate::stream_callback::StreamErrors;

/// Para onde a rota informa a troca do padrão: o estado de erro do stream
/// ([`StreamErrors`]; um dublê nos testes).
pub(crate) trait LossReport {
    /// Informa a perda; `true` se ela foi aceita (a 1ª perda do stream).
    fn report(&mut self, error: &cpal::Error) -> bool;
    /// O stream já foi dado como perdido (por outro erro).
    fn already_lost(&self) -> bool;
}

impl LossReport for StreamErrors {
    fn report(&mut self, error: &cpal::Error) -> bool {
        StreamErrors::report(self, error)
    }

    fn already_lost(&self) -> bool {
        StreamErrors::already_lost(self)
    }
}

/// O stream toca no padrão do Windows: confere se o padrão mudou e, se mudou, informa uma
/// vez, como o cpal informaria (`StreamInvalidated` com outro padrão, `DeviceNotAvailable`
/// sem nenhum); o port reabre no padrão novo. Depois de informar, ou com o stream já perdido
/// por outro erro, não há mais o que conferir ([`Self::pending`]) e o padrão não é consultado.
pub(crate) struct DefaultRoute {
    /// O endpoint que era o padrão quando o stream abriu.
    endpoint: String,
    /// Quem recebe a mudança.
    sink: Box<dyn LossReport>,
    /// A troca já foi informada.
    reported: bool,
}

impl DefaultRoute {
    pub fn new(endpoint: String, sink: impl LossReport + 'static) -> Self {
        Self {
            endpoint,
            sink: Box::new(sink),
            reported: false,
        }
    }

    /// Ainda há o que conferir: a troca não foi informada e o stream segue vivo.
    pub fn pending(&self) -> bool {
        !self.reported && !self.sink.already_lost()
    }

    /// Confere o padrão atual, pedido a `current` só se ainda há o que conferir (`None` = não
    /// há nenhum). O log diz de qual endpoint para qual, só se a troca foi aceita como a perda
    /// do stream.
    pub fn check(&mut self, current: impl FnOnce() -> Option<String>) {
        if !self.pending() {
            return;
        }
        let current = current();
        let kind = match current.as_deref() {
            Some(id) if id == self.endpoint => return,
            Some(_) => cpal::ErrorKind::StreamInvalidated,
            None => cpal::ErrorKind::DeviceNotAvailable,
        };
        self.reported = true;
        if self.sink.report(&cpal::Error::new(kind)) {
            let now = current.map_or_else(
                || "nenhum dispositivo padrão".to_owned(),
                |id| format!("“{id}”"),
            );
            log::info!(
                "o dispositivo de áudio padrão mudou de “{}” para {now}; o stream será refeito",
                self.endpoint
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream_callback::LostCode;
    use crate::stream_callback::tests::runner;
    use crate::test_support::{CapturedLog, NoWake};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Arc;

    /// Dublê do estado de erro: guarda o que foi informado; `lost` simula a perda por outro
    /// erro.
    #[derive(Clone, Default)]
    struct Recorder {
        seen: Rc<RefCell<Vec<cpal::ErrorKind>>>,
        lost: Rc<Cell<bool>>,
    }

    impl LossReport for Recorder {
        fn report(&mut self, error: &cpal::Error) -> bool {
            self.seen.borrow_mut().push(error.kind());
            !self.lost.replace(true)
        }

        fn already_lost(&self) -> bool {
            self.lost.get()
        }
    }

    fn route() -> (DefaultRoute, Recorder) {
        let recorder = Recorder::default();
        (DefaultRoute::new("fone".into(), recorder.clone()), recorder)
    }

    fn now(id: Option<&str>) -> impl FnOnce() -> Option<String> {
        let id = id.map(str::to_owned);
        move || id
    }

    #[test]
    fn same_default_reports_nothing() {
        let (mut route, recorder) = route();
        route.check(now(Some("fone")));
        route.check(now(Some("fone")));
        assert!(recorder.seen.borrow().is_empty());
        assert!(route.pending());
    }

    /// Outro padrão: “a saída mudou”, uma vez só (o port já reabre), e o padrão não é mais
    /// consultado (I13-4).
    #[test]
    fn another_default_invalidates_the_stream_once() {
        let (mut route, recorder) = route();
        route.check(now(Some("caixas")));
        assert!(!route.pending());
        route.check(|| panic!("consultado depois de informar"));
        assert_eq!(
            *recorder.seen.borrow(),
            [cpal::ErrorKind::StreamInvalidated]
        );
    }

    #[test]
    fn no_default_left_means_the_device_is_gone() {
        let (mut route, recorder) = route();
        route.check(now(None));
        assert_eq!(
            *recorder.seen.borrow(),
            [cpal::ErrorKind::DeviceNotAvailable]
        );
    }

    /// Com o stream já perdido por outro erro, nada a conferir: o padrão não é consultado
    /// (I13-2, I13-4).
    #[test]
    fn a_stream_lost_by_another_error_is_not_checked() {
        let (mut route, recorder) = route();
        recorder.lost.set(true);
        assert!(!route.pending());
        route.check(|| panic!("consultado com o stream perdido"));
        assert!(recorder.seen.borrow().is_empty());
    }

    /// O dispositivo sumiu (`DeviceGone`) e a troca do padrão chega depois, antes de a rota
    /// saber: a perda continua `DeviceGone` e o log não registra a troca (I13-2).
    #[test]
    fn a_change_after_the_device_was_gone_keeps_the_loss_and_logs_nothing() {
        CapturedLog::install();
        let (_, ends) = runner();
        let errors = StreamErrors::new(Arc::clone(&ends.shared), Arc::new(NoWake));
        let mut route = DefaultRoute::new("fone I13-2".into(), errors);
        // O callback de erro do cpal, sobre o mesmo estado.
        let cpal_side = StreamErrors::new(Arc::clone(&ends.shared), Arc::new(NoWake));
        // A rota já perguntou pelo padrão quando o callback do cpal informa a perda.
        route.check(|| {
            assert!(cpal_side.report(&cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable)));
            Some("caixas I13-2".into())
        });
        assert_eq!(ends.shared.lost(), LostCode::DeviceGone);
        assert!(
            !CapturedLog::contains("“fone I13-2”"),
            "sem a linha da troca"
        );
    }

    /// A troca vai para o log com o endpoint anterior e o novo, ou “nenhum dispositivo
    /// padrão” (I13-3).
    #[test]
    fn the_change_is_logged_from_which_endpoint_to_which() {
        CapturedLog::install();
        for (to, shown) in [
            (Some("caixas I13-3"), "“caixas I13-3”"),
            (None, "nenhum dispositivo padrão"),
        ] {
            let (_, ends) = runner();
            let errors = StreamErrors::new(Arc::clone(&ends.shared), Arc::new(NoWake));
            let from = format!("fone I13-3 {to:?}");
            let mut route = DefaultRoute::new(from.clone(), errors);
            route.check(now(to));
            assert!(
                CapturedLog::contains(&format!("de “{from}” para {shown}")),
                "{shown}"
            );
        }
    }
}
