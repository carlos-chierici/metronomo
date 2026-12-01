//! Ciclo de vida do stream (§4.4): abertura (a 1ª adiada à espera da voz), perda, novas
//! tentativas com espera crescente, orçamento de reaberturas imediatas, reabertura para
//! instalar a voz e o que o usuário vê (`AudioPhase`).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::BufferMargin;

use crate::deadlines::Deadlines;
use crate::ports::{AudioPort, LostReason, PortHealth, StreamInfo, VoiceSamples};

/// Fase da saída de áudio, como o usuário vê.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioPhase {
    Opening,
    Ready,
    Retrying { until: Instant, reason: LostReason },
    Failed(LostReason),
}

/// Fatos do stream que o serviço repassa ao controlador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StreamEvent {
    /// O stream (re)abriu; `announce` = era uma recuperação que o usuário percebeu.
    Ready {
        announce: bool,
    },
    /// O stream antigo foi perdido ou fechado: o que estava agendado pode não ter soado.
    Interrupted,
    /// Reabertura pedida pelo usuário (trocar a saída ou a margem, “Tentar novamente”, Play
    /// ou Preview — “Testar som” e a pré-escuta do timbre) a partir de `Failed`.
    Reopening,
    Retrying(String),
    Failed(String),
}

/// O que o serviço precisa fazer depois de uma perda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LossOutcome {
    /// Vai tentar de novo (agora ou depois da espera).
    WillRetry,
    /// Desistiu: a reprodução deve ser abortada e o stream perdido, fechado.
    GaveUp,
}

/// Reaberturas imediatas depois de perdas: no máximo `LIMIT` numa janela de `WINDOW`.
/// Uma reabertura devolvida (`refund`) não conta: a saída mudou (`Invalidated`) e o stream
/// novo abriu bem.
#[derive(Clone, Debug, Default)]
struct ReopenBudget {
    spent: VecDeque<Instant>,
}

impl ReopenBudget {
    const LIMIT: usize = 3;
    const WINDOW: Duration = Duration::from_secs(30);

    /// Gasta uma reabertura; `false` se o orçamento da janela acabou.
    fn try_spend(&mut self, now: Instant) -> bool {
        while self
            .spent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Self::WINDOW)
        {
            self.spent.pop_front();
        }
        if self.spent.len() >= Self::LIMIT {
            return false;
        }
        self.spent.push_back(now);
        true
    }

    /// Devolve a última reabertura gasta.
    fn refund(&mut self) {
        self.spent.pop_back();
    }

    fn clear(&mut self) {
        self.spent.clear();
    }
}

/// Voz entregue à porta, do ponto de vista da instalação.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VoiceStage {
    /// Nenhuma voz entregue (ou já instalada num stream aberto).
    Settled,
    /// Pronta, esperando o motor parar para reabrir o stream com ela.
    Waiting,
    /// Numa abertura em andamento que a leva (a 1ª, adiada, ou uma reabertura).
    Opening,
}

pub(crate) struct StreamSupervisor {
    device: Option<String>,
    margin: BufferMargin,
    phase: AudioPhase,
    stream: Option<StreamInfo>,
    /// A próxima abertura bem-sucedida é uma recuperação a anunciar.
    announce: bool,
    /// Tentativas com espera crescente (Busy / HostUnavailable).
    backoff: u8,
    /// Reaberturas imediatas depois de perdas.
    budget: ReopenBudget,
    /// A reabertura em andamento veio de um `Invalidated` num stream que já tinha
    /// assentado: se abrir, ela volta ao orçamento.
    refund_on_open: bool,
    ready_since: Option<Instant>,
    /// Já abriu alguma vez (a 1ª abertura, mesmo depois de esperas, não é “reconexão”).
    ever_ready: bool,
    voice: VoiceStage,
    /// A 1ª abertura espera a voz até este prazo (§4.4 passo 6): sem a espera, cada partida
    /// ativaria o dispositivo duas vezes (sem a voz e de novo com ela, A13-1).
    deferred: Option<Instant>,
    events: Vec<StreamEvent>,
}

impl StreamSupervisor {
    const BACKOFF: [Duration; 4] = [
        Duration::from_millis(500),
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(4),
    ];
    /// Um stream saudável por este tempo zera as esperas crescentes.
    const HEALTHY: Duration = Duration::from_secs(10);
    /// Um stream invalidado antes deste tempo não devolve a reabertura (sem laço
    /// abre → invalida → abre sem fim).
    const SETTLED: Duration = Duration::from_secs(1);
    /// Quanto a 1ª abertura espera a voz ainda em síntese.
    pub const VOICE_WAIT: Duration = Duration::from_secs(2);

    /// Abre já (nenhuma voz a caminho).
    pub fn new(port: &mut dyn AudioPort, device: Option<String>, margin: BufferMargin) -> Self {
        let mut supervisor = Self::with_output(device, margin);
        supervisor.request_open(port);
        supervisor
    }

    /// A voz ainda está sendo sintetizada: a 1ª abertura espera por ela até o primeiro de
    /// chegar a voz ([`Self::install_voice`]), ela falhar ([`Self::voice_unavailable`]), um
    /// comando precisar do áudio ([`Self::wake`]) ou passar [`Self::VOICE_WAIT`] (prazo
    /// conferido em [`Self::check`]). Até lá a fase é `Opening`.
    pub fn awaiting_voice(device: Option<String>, margin: BufferMargin, now: Instant) -> Self {
        Self {
            deferred: Some(now + Self::VOICE_WAIT),
            ..Self::with_output(device, margin)
        }
    }

    fn with_output(device: Option<String>, margin: BufferMargin) -> Self {
        Self {
            device,
            margin,
            phase: AudioPhase::Opening,
            stream: None,
            announce: false,
            backoff: 0,
            budget: ReopenBudget::default(),
            refund_on_open: false,
            ready_since: None,
            ever_ready: false,
            voice: VoiceStage::Settled,
            deferred: None,
            events: Vec::new(),
        }
    }

    /// Pede a abertura à porta (a voz entregue a ela vai junto); a 1ª, se adiada, deixa de
    /// esperar.
    fn request_open(&mut self, port: &mut dyn AudioPort) {
        self.deferred = None;
        if self.voice == VoiceStage::Waiting {
            self.voice = VoiceStage::Opening;
        }
        port.request_open(self.device.clone(), self.margin);
    }

    /// A 1ª abertura, se ainda espera a voz, sai agora.
    fn open_deferred(&mut self, port: &mut dyn AudioPort) {
        if self.deferred.is_some() {
            self.request_open(port);
        }
    }

    pub fn phase(&self) -> &AudioPhase {
        &self.phase
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.phase, AudioPhase::Ready)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.phase, AudioPhase::Failed(_))
    }

    /// Stream aberto (só em `Ready`).
    pub fn stream(&self) -> Option<&StreamInfo> {
        self.stream.as_ref()
    }

    /// A voz já está com a porta, esperando o motor parar ou a reabertura terminar.
    pub fn voice_pending(&self) -> bool {
        self.voice != VoiceStage::Settled
    }

    #[cfg(test)]
    pub fn voice_waiting(&self) -> bool {
        self.voice == VoiceStage::Waiting
    }

    pub fn take_events(&mut self) -> Vec<StreamEvent> {
        std::mem::take(&mut self.events)
    }

    /// Pedido do usuário (outra saída, “Tentar novamente”): tudo do zero.
    fn reset_attempts(&mut self) {
        self.backoff = 0;
        self.budget.clear();
        self.refund_on_open = false;
    }

    fn reopen(&mut self, port: &mut dyn AudioPort, announce: bool) {
        self.phase = AudioPhase::Opening;
        self.stream = None;
        self.ready_since = None;
        self.announce |= announce && self.ever_ready;
        self.request_open(port);
        self.events.push(StreamEvent::Interrupted);
    }

    /// Reabertura pedida pelo usuário: contadores zerados; depois de uma falha, avisa que
    /// está reabrindo (o aviso de falha sai).
    fn user_reopen(&mut self, port: &mut dyn AudioPort) {
        let was_failed = self.is_failed();
        self.reset_attempts();
        self.reopen(port, true);
        if was_failed {
            self.events.push(StreamEvent::Reopening);
        }
    }

    /// Outro dispositivo ou margem: reabre.
    pub fn select_output(
        &mut self,
        port: &mut dyn AudioPort,
        device: Option<String>,
        margin: BufferMargin,
    ) {
        if device == self.device && margin == self.margin {
            return;
        }
        self.device = device;
        self.margin = margin;
        if self.deferred.is_some() {
            // A 1ª abertura ainda espera a voz: ela já sai com a saída nova.
            return;
        }
        self.user_reopen(port);
    }

    /// “Tentar novamente” (ou Play e Preview — “Testar som”, pré-escuta — depois de uma
    /// falha). Sem efeito fora de `Failed`.
    pub fn retry(&mut self, port: &mut dyn AudioPort) {
        if self.is_failed() {
            self.user_reopen(port);
        }
    }

    /// Um comando precisa do áudio (Play, Preview, Notify): a 1ª abertura, se ainda espera a
    /// voz, sai agora (a voz entra depois, ao parar); depois de uma falha, reabre.
    pub fn wake(&mut self, port: &mut dyn AudioPort) {
        self.open_deferred(port);
        self.retry(port);
    }

    /// A síntese falhou: a 1ª abertura não espera mais.
    pub fn voice_unavailable(&mut self, port: &mut dyn AudioPort) {
        self.open_deferred(port);
    }

    /// Voz pronta: entra na próxima abertura — já, se a 1ª ainda espera por ela; senão na
    /// reabertura com o motor parado (`idle` = parado e em silêncio).
    pub fn install_voice(
        &mut self,
        port: &mut dyn AudioPort,
        voice: Arc<VoiceSamples>,
        idle: bool,
    ) {
        port.install_voice(voice);
        self.voice = VoiceStage::Waiting;
        self.open_deferred(port);
        self.reopen_for_voice(port, idle);
    }

    /// Reabre para a voz quando o motor ficou parado de verdade (fade e sons curtos
    /// terminados).
    pub fn reopen_for_voice(&mut self, port: &mut dyn AudioPort, idle: bool) {
        if self.voice == VoiceStage::Waiting && idle && self.is_ready() {
            self.reopen(port, false);
        }
    }

    /// Resposta `Opened`.
    pub fn opened(&mut self, info: StreamInfo, now: Instant) {
        self.phase = AudioPhase::Ready;
        self.stream = Some(info);
        self.ready_since = Some(now);
        self.ever_ready = true;
        if self.voice == VoiceStage::Opening {
            self.voice = VoiceStage::Settled;
        }
        if std::mem::take(&mut self.refund_on_open) {
            self.budget.refund();
        }
        let announce = std::mem::take(&mut self.announce);
        self.events.push(StreamEvent::Ready { announce });
    }

    /// Perda do stream aberto ou falha ao abrir.
    ///
    /// Ocupado/indisponível: esperas crescentes. Perda do stream aberto (ou esperas
    /// esgotadas): reabre já, dentro do orçamento (3 em 30 s). Falha ao abrir sem nova
    /// espera, ou orçamento esgotado: `Failed`.
    pub fn lost(
        &mut self,
        port: &mut dyn AudioPort,
        reason: LostReason,
        now: Instant,
        during_open: bool,
    ) -> LossOutcome {
        let ready_for = self.ready_since.map(|t| now.saturating_duration_since(t));
        if ready_for.is_some_and(|d| d >= Self::HEALTHY) {
            self.backoff = 0;
        }
        // A reabertura anterior não chegou a abrir (ou já abriu): não há o que devolver.
        self.refund_on_open = false;
        self.stream = None;
        self.ready_since = None;
        self.announce = self.ever_ready;
        if self.voice == VoiceStage::Opening {
            // A voz continua com a porta e entra na próxima abertura.
            self.voice = VoiceStage::Waiting;
        }
        let outcome = if reason.is_retryable()
            && let Some(wait) = Self::BACKOFF.get(usize::from(self.backoff))
        {
            self.backoff += 1;
            self.events.push(StreamEvent::Interrupted);
            self.events.push(StreamEvent::Retrying(reason.message()));
            self.phase = AudioPhase::Retrying {
                until: now + *wait,
                reason,
            };
            LossOutcome::WillRetry
        } else if !during_open && self.budget.try_spend(now) {
            // A saída mudou num stream que já tocava: se o novo abrir, não conta.
            self.refund_on_open =
                reason == LostReason::Invalidated && ready_for.is_some_and(|d| d >= Self::SETTLED);
            self.reopen(port, true);
            LossOutcome::WillRetry
        } else {
            self.events.push(StreamEvent::Interrupted);
            self.events.push(StreamEvent::Failed(reason.message()));
            self.phase = AudioPhase::Failed(reason);
            LossOutcome::GaveUp
        };
        // A lista de dispositivos pode ter mudado (fone desconectado). Pedida depois da
        // reabertura: a enumeração não atrasa a abertura na thread de controle.
        port.request_devices();
        outcome
    }

    /// Saúde do stream aberto, fim da espera de uma nova tentativa e da espera da voz pela
    /// 1ª abertura (vencida, abre sem a voz, que entra ao parar).
    pub fn check(
        &mut self,
        port: &mut dyn AudioPort,
        now: Instant,
        deadlines: &mut Deadlines,
    ) -> Option<LossOutcome> {
        if let Some(until) = self.deferred {
            if now >= until {
                self.request_open(port);
            } else {
                deadlines.add(Some(until));
            }
        }
        if self.is_ready()
            && let PortHealth::Lost(reason) = port.health()
        {
            return Some(self.lost(port, reason, now, false));
        }
        if let AudioPhase::Retrying { until, .. } = self.phase {
            if now >= until {
                self.reopen(port, true);
            } else {
                deadlines.add(Some(until));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::SimulatedAudioPort;

    #[test]
    fn busy_backs_off_then_fails_and_retry_resets() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        sim.borrow_mut().auto_open = false;
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        for attempt in 0..4 {
            assert_eq!(
                s.lost(&mut port, LostReason::Busy, t0, true),
                LossOutcome::WillRetry,
                "{attempt}"
            );
        }
        assert_eq!(
            s.lost(&mut port, LostReason::Busy, t0, true),
            LossOutcome::GaveUp
        );
        assert!(s.is_failed());
        s.retry(&mut port);
        assert!(s.take_events().contains(&StreamEvent::Reopening));
        assert_eq!(
            s.lost(&mut port, LostReason::Busy, t0, true),
            LossOutcome::WillRetry
        );
        match s.phase() {
            AudioPhase::Retrying { until, .. } => {
                assert_eq!(*until, t0 + Duration::from_millis(500))
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn retry_does_nothing_outside_failed() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.opened(StreamInfo::default(), Instant::now());
        let opens = sim.borrow().open_requests;
        s.retry(&mut port);
        assert_eq!(sim.borrow().open_requests, opens);
        assert!(!s.take_events().contains(&StreamEvent::Reopening));
    }

    #[test]
    fn backoff_survives_short_lived_opens_and_resets_after_10_s() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        sim.borrow_mut().auto_open = false;
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        // Abre e perde por ocupado logo em seguida, várias vezes: as esperas crescem e
        // terminam em falha (sem laço Opening → Ready → Retrying sem fim).
        let t1 = t0 + Duration::from_secs(1);
        let mut outcomes = Vec::new();
        // 4 esperas, 3 reaberturas imediatas (o orçamento) e a desistência.
        for _ in 0..8 {
            s.opened(StreamInfo::default(), t0);
            outcomes.push(s.lost(&mut port, LostReason::Busy, t1, false));
        }
        assert_eq!(outcomes.last(), Some(&LossOutcome::GaveUp));
        assert!(
            outcomes[..7].iter().all(|o| *o == LossOutcome::WillRetry),
            "{outcomes:?}"
        );
        // Com 10 s saudável, a contagem recomeça: volta a esperar 0,5 s.
        s.retry(&mut port);
        for _ in 0..4 {
            s.opened(StreamInfo::default(), t0);
            s.lost(&mut port, LostReason::Busy, t1, false);
        }
        s.opened(StreamInfo::default(), t0);
        let t11 = t0 + Duration::from_secs(11);
        assert_eq!(
            s.lost(&mut port, LostReason::Busy, t11, false),
            LossOutcome::WillRetry
        );
        assert!(matches!(
            s.phase(),
            AudioPhase::Retrying { until, .. } if *until == t11 + Duration::from_millis(500)
        ));
    }

    #[test]
    fn losses_reopen_within_the_budget_then_give_up_and_request_devices_after_reopening() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        sim.borrow_mut().auto_open = false;
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.opened(StreamInfo::default(), t0);
        assert_eq!(
            s.lost(&mut port, LostReason::DeviceGone, t0, false),
            LossOutcome::WillRetry
        );
        assert_eq!(
            sim.borrow().requests,
            vec!["open", "open", "devices"],
            "enumeração depois da reabertura"
        );
        // 3 reaberturas em 30 s; a 4ª perda desiste.
        for i in 1..3u64 {
            s.opened(StreamInfo::default(), t0 + Duration::from_secs(i));
            assert_eq!(
                s.lost(
                    &mut port,
                    LostReason::DeviceGone,
                    t0 + Duration::from_secs(i),
                    false
                ),
                LossOutcome::WillRetry,
                "{i}"
            );
        }
        let t3 = t0 + Duration::from_secs(3);
        s.opened(StreamInfo::default(), t3);
        assert_eq!(
            s.lost(&mut port, LostReason::DeviceGone, t3, false),
            LossOutcome::GaveUp
        );
        assert!(s.stream().is_none());
        assert_eq!(sim.borrow().device_requests, 4);
        assert!(s.take_events().contains(&StreamEvent::Interrupted));
    }

    #[test]
    fn the_budget_frees_up_after_30_s() {
        let (mut port, _) = SimulatedAudioPort::new(8);
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        for i in 0..3u64 {
            let at = t0 + Duration::from_secs(i);
            s.opened(StreamInfo::default(), at);
            s.lost(&mut port, LostReason::DeviceGone, at, false);
        }
        // A 1ª reabertura (em t0) saiu da janela.
        let t30 = t0 + Duration::from_secs(30);
        s.opened(StreamInfo::default(), t30);
        assert_eq!(
            s.lost(&mut port, LostReason::DeviceGone, t30, false),
            LossOutcome::WillRetry
        );
    }

    #[test]
    fn lost_then_invalidated_two_seconds_later_keeps_playing() {
        let (mut port, _) = SimulatedAudioPort::new(8);
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.opened(StreamInfo::default(), t0);
        // Fone USB desconectado: reabre no padrão.
        assert_eq!(
            s.lost(&mut port, LostReason::DeviceGone, t0, false),
            LossOutcome::WillRetry
        );
        s.opened(StreamInfo::default(), t0);
        // 2 s depois o Windows troca o padrão: reabre de novo, sem cair em `Failed`.
        let t2 = t0 + Duration::from_secs(2);
        assert_eq!(
            s.lost(&mut port, LostReason::Invalidated, t2, false),
            LossOutcome::WillRetry
        );
        s.opened(StreamInfo::default(), t2);
        assert!(s.is_ready());
        // Invalidações seguidas de abertura bem-sucedida não gastam o orçamento.
        for i in 3..10u64 {
            let at = t0 + Duration::from_secs(i);
            assert_eq!(
                s.lost(&mut port, LostReason::Invalidated, at, false),
                LossOutcome::WillRetry,
                "{i}"
            );
            s.opened(StreamInfo::default(), at);
        }
    }

    #[test]
    fn invalidations_right_after_opening_still_spend_the_budget() {
        let (mut port, _) = SimulatedAudioPort::new(8);
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        let mut outcomes = Vec::new();
        for _ in 0..4 {
            s.opened(StreamInfo::default(), t0);
            outcomes.push(s.lost(&mut port, LostReason::Invalidated, t0, false));
        }
        assert_eq!(
            outcomes,
            [
                LossOutcome::WillRetry,
                LossOutcome::WillRetry,
                LossOutcome::WillRetry,
                LossOutcome::GaveUp
            ],
            "sem laço abre → invalida sem fim"
        );
    }

    #[test]
    fn selecting_an_output_after_a_failure_announces_the_reopen() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        sim.borrow_mut().auto_open = false;
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.lost(&mut port, LostReason::DeviceGone, t0, true);
        assert!(s.is_failed());
        s.take_events();
        s.select_output(&mut port, Some("outro".into()), BufferMargin::default());
        assert!(s.take_events().contains(&StreamEvent::Reopening));
        s.select_output(&mut port, None, BufferMargin::default());
        assert!(
            !s.take_events().contains(&StreamEvent::Reopening),
            "fora de `Failed` não há aviso de falha a trocar"
        );
    }

    #[test]
    fn first_open_is_not_announced_but_recovery_is() {
        let (mut port, _) = SimulatedAudioPort::new(8);
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.lost(&mut port, LostReason::Busy, t0, true);
        s.take_events();
        s.opened(StreamInfo::default(), t0);
        assert_eq!(
            s.take_events(),
            vec![StreamEvent::Ready { announce: false }]
        );
        s.lost(&mut port, LostReason::DeviceGone, t0, false);
        s.opened(StreamInfo::default(), t0);
        assert!(
            s.take_events()
                .contains(&StreamEvent::Ready { announce: true })
        );
    }

    #[test]
    fn voice_is_pending_until_the_stream_reopens_with_it() {
        let (mut port, sim) = SimulatedAudioPort::new(8);
        sim.borrow_mut().auto_open = false;
        let t0 = Instant::now();
        let mut s = StreamSupervisor::new(&mut port, None, BufferMargin::default());
        s.opened(StreamInfo::default(), t0);
        s.install_voice(&mut port, Arc::new(VoiceSamples::default()), false);
        assert!(
            s.voice_waiting() && s.voice_pending(),
            "espera o motor parar"
        );
        s.reopen_for_voice(&mut port, true);
        assert!(!s.voice_waiting() && s.voice_pending(), "reabrindo");
        s.opened(StreamInfo::default(), t0);
        assert!(!s.voice_pending());
    }
}
