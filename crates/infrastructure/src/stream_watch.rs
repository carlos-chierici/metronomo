//! Guardas do stream do lado da UI (§4.4): o watchdog (sem progresso → travado), a média
//! móvel da latência e o registro no log dos contadores informativos, das aberturas, das
//! falhas de abertura e das perdas.

use std::time::{Duration, Instant};

use application::ports::{LostReason, StreamInfo};
use domain::Noun;

use crate::crash::{self, PanicSpot};
use crate::stream_callback::{Progress, StreamShared};

/// Decide se o stream ativo travou: sem avanço de quadros por 1,5 s, ou sem nenhum
/// callback novo 3 s depois de ativar ou abrir (vale também ao reativar um stream que já
/// tocou: a referência é o número de callbacks no momento da ativação).
#[derive(Clone, Copy, Debug)]
pub(crate) struct StreamWatchdog {
    active: bool,
    armed_at: Instant,
    callbacks_at_arm: u64,
    last_frames: u64,
    last_progress: Instant,
}

impl StreamWatchdog {
    /// Ativo e sem avanço de quadros por este tempo: travado.
    pub const STALL: Duration = Duration::from_millis(1500);
    /// Ativo e sem nenhum callback novo este tempo depois de ativar ou abrir: travado.
    pub const FIRST_CALLBACK: Duration = Duration::from_secs(3);

    pub fn new(now: Instant) -> Self {
        Self {
            active: false,
            armed_at: now,
            callbacks_at_arm: 0,
            last_frames: 0,
            last_progress: now,
        }
    }

    /// Stream novo (contadores do zero) com o estado ativo pedido.
    pub fn opened(&mut self, active: bool, now: Instant) {
        self.set_active(active, Progress::default(), now);
    }

    /// Ativou ou pausou; `progress` = contadores do stream neste instante.
    pub fn set_active(&mut self, active: bool, progress: Progress, now: Instant) {
        self.active = active;
        self.armed_at = now;
        self.callbacks_at_arm = progress.callbacks;
        self.last_frames = progress.frames;
        self.last_progress = now;
    }

    /// `true` = travado: o prazo de [`Self::next_check`] chegou com os contadores de agora.
    pub fn stalled(&mut self, progress: Progress, now: Instant) -> bool {
        if !self.active {
            self.last_progress = now;
            return false;
        }
        if progress.callbacks != self.callbacks_at_arm && progress.frames != self.last_frames {
            self.last_frames = progress.frames;
            self.last_progress = now;
        }
        self.next_check(progress).is_some_and(|at| now >= at)
    }

    /// Quando o stream ativo passa a contar como travado, se nada mudar até lá (a UI precisa
    /// rodar nesse instante para consultar a saúde, mesmo ociosa): 3 s depois de armar sem
    /// callback novo, senão 1,5 s depois do último avanço de quadros visto. Quadros que
    /// avançaram depois da última consulta só adiantam o prazo (a consulta o renova).
    /// `None` = inativo (pausado não trava).
    pub fn next_check(&self, progress: Progress) -> Option<Instant> {
        if !self.active {
            None
        } else if progress.callbacks == self.callbacks_at_arm {
            // Nenhum callback desde a ativação/abertura.
            Some(self.armed_at + Self::FIRST_CALLBACK)
        } else {
            Some(self.last_progress + Self::STALL)
        }
    }
}

/// Média móvel exponencial de `playback − callback`, mantida entre recriações (o limite
/// da compensação visual negativa não salta).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LatencyAverage {
    ms: Option<f32>,
}

impl LatencyAverage {
    /// Peso de cada leitura.
    const WEIGHT: f32 = 0.1;

    /// Uma leitura em µs (0 = o driver ainda não informou).
    pub fn sample(&mut self, us: u32) {
        if us == 0 {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let ms = us as f32 / 1000.0;
        self.ms = Some(match self.ms {
            Some(avg) => avg + (ms - avg) * Self::WEIGHT,
            None => ms,
        });
    }

    pub fn ms(&self) -> Option<f32> {
        self.ms
    }
}

/// Quando registrar os estalos (xruns) de um stream: o total só vai para o log ao alcançar
/// uma nova potência de 2 (1, 2, 4, 8…) e uma vez ao fechar o stream. Um driver que estala
/// a cada callback não inunda o log com uma linha por quadro.
#[derive(Clone, Copy, Debug)]
struct XrunReport {
    /// Próximo total que vale uma linha.
    next: u32,
    /// O fechamento já foi registrado.
    closed: bool,
}

impl Default for XrunReport {
    fn default() -> Self {
        Self {
            next: 1,
            closed: false,
        }
    }
}

impl XrunReport {
    /// Total lido agora; `true` = vale uma linha.
    fn on_total(&mut self, total: u32) -> bool {
        if self.closed || total < self.next {
            return false;
        }
        self.next = total
            .checked_add(1)
            .and_then(u32::checked_next_power_of_two)
            .unwrap_or(u32::MAX);
        true
    }

    /// O stream fecha: o total dele, uma vez só (nada se não estalou).
    fn on_close(&mut self, total: u32) -> Option<u32> {
        if self.closed {
            return None;
        }
        self.closed = true;
        (total > 0).then_some(total)
    }
}

/// Leva ao log (na thread da UI) os contadores informativos do stream: estalos (com limite,
/// ver `XrunReport`), tempo real recusado e o local de um pânico no callback (guardado pelo
/// hook), consumido a cada stream: um local antigo não é atribuído ao stream novo.
pub(crate) struct StreamDiagnostics {
    spot: &'static PanicSpot,
    xruns: XrunReport,
    realtime: bool,
    panic: bool,
}

impl Default for StreamDiagnostics {
    fn default() -> Self {
        Self::with_spot(&crash::AUDIO_PANIC)
    }
}

impl StreamDiagnostics {
    fn with_spot(spot: &'static PanicSpot) -> Self {
        Self {
            spot,
            xruns: XrunReport::default(),
            realtime: false,
            panic: false,
        }
    }

    /// Stream novo: os contadores dele recomeçam e um local de pânico antigo é descartado.
    pub fn reset(&mut self) {
        self.xruns = XrunReport::default();
        self.realtime = false;
        self.panic = false;
        if let Some(old) = self.spot.take() {
            log::debug!("local de pânico de um stream anterior descartado: {old}");
        }
    }

    pub fn log(&mut self, shared: &StreamShared) {
        let xruns = shared.xruns();
        if self.xruns.on_total(xruns) {
            log::info!("estalos de buffer (xruns) neste stream até agora: {xruns}");
        }
        if !self.realtime && shared.realtime_denied() {
            log::warn!("prioridade de tempo real (MMCSS) recusada pelo sistema");
            self.realtime = true;
        }
        if !self.panic && shared.panicked() {
            let place = self.spot.take();
            log::error!(
                "pânico no callback de áudio em {}; o stream ficou mudo",
                place.as_deref().unwrap_or("local desconhecido")
            );
            self.panic = true;
        }
    }

    /// O stream abriu: dispositivo, formato e se a contagem falada foi instalada (o log mostra
    /// o que tocou depois de uma perda e por que o stream foi reaberto para a voz).
    pub fn opened(&self, info: &StreamInfo) {
        log::info!(
            "stream de áudio aberto em “{}”: {} Hz, {} canais, período {}, {}",
            info.device_name,
            info.sample_rate,
            info.channels,
            info.period_frames
                .map_or_else(|| "desconhecido".to_owned(), |p| format!("{p} quadros")),
            if info.voice_installed {
                "com contagem falada"
            } else {
                "sem voz"
            }
        );
    }

    /// A abertura falhou: o motivo, com o texto do erro (o aviso some; o log fica, V13-1).
    pub fn open_failed(&self, reason: &LostReason) {
        log::warn!("a abertura do áudio falhou: {}", reason.message());
    }

    /// O stream aberto foi perdido (erro do cpal ou troca do padrão).
    pub fn lost(&self, reason: &LostReason) {
        log::warn!("stream de áudio perdido: {}", reason.message());
    }

    /// O stream vai ser fechado: registra o total de estalos dele (uma vez).
    pub fn closed(&mut self, shared: &StreamShared) {
        if let Some(total) = self.xruns.on_close(shared.xruns()) {
            log::info!("stream fechado com {} (xruns)", xruns_label(total));
        }
    }

    /// O watchdog deu o stream como travado: registra também o local de um pânico no
    /// callback, se houve.
    pub fn stalled(&mut self) {
        match self.spot.take() {
            Some(place) => log::error!("o áudio parou de responder; pânico no callback em {place}"),
            None => log::warn!("o áudio parou de responder (sem progresso do callback)"),
        }
    }
}

/// “1 estalo de buffer”, “2 estalos de buffer” (U7-12).
fn xruns_label(total: u32) -> String {
    Noun::new("estalo de buffer", "estalos de buffer").count(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(frames: u64, callbacks: u64) -> Progress {
        Progress { frames, callbacks }
    }

    #[test]
    fn paused_stream_never_stalls() {
        let t0 = Instant::now();
        let mut w = StreamWatchdog::new(t0);
        assert!(!w.stalled(progress(0, 0), t0 + Duration::from_secs(60)));
    }

    #[test]
    fn no_callback_after_opening_stalls_after_3_s() {
        let t0 = Instant::now();
        let mut w = StreamWatchdog::new(t0);
        w.opened(true, t0);
        assert!(!w.stalled(
            progress(0, 0),
            t0 + StreamWatchdog::FIRST_CALLBACK - Duration::from_millis(1)
        ));
        assert!(w.stalled(progress(0, 0), t0 + StreamWatchdog::FIRST_CALLBACK));
    }

    /// O prazo é o instante em que `stalled` passa a dizer sim (a UI acorda nele, I9-1).
    #[test]
    fn next_check_is_when_the_stream_would_count_as_stalled() {
        let t0 = Instant::now();
        let mut w = StreamWatchdog::new(t0);
        assert_eq!(w.next_check(progress(0, 0)), None, "inativo");
        w.opened(true, t0);
        assert_eq!(
            w.next_check(progress(0, 0)),
            Some(t0 + StreamWatchdog::FIRST_CALLBACK),
            "sem callback desde a abertura"
        );
        let t1 = t0 + Duration::from_millis(10);
        assert!(!w.stalled(progress(480, 1), t1));
        assert_eq!(
            w.next_check(progress(480, 1)),
            Some(t1 + StreamWatchdog::STALL),
            "último avanço de quadros"
        );
        assert!(w.stalled(progress(480, 1), t1 + StreamWatchdog::STALL));
        w.set_active(false, progress(480, 1), t1);
        assert_eq!(w.next_check(progress(480, 1)), None, "pausado");
    }

    #[test]
    fn reactivating_a_stream_that_played_also_waits_for_a_new_callback() {
        let t0 = Instant::now();
        let mut w = StreamWatchdog::new(t0);
        w.opened(true, t0);
        assert!(!w.stalled(progress(480, 1), t0 + Duration::from_millis(10)));
        w.set_active(false, progress(4800, 10), t0 + Duration::from_secs(1));
        let t1 = t0 + Duration::from_secs(40);
        w.set_active(true, progress(4800, 10), t1);
        // Os callbacks antigos não contam: sem callback novo, travado em 3 s.
        assert!(!w.stalled(progress(4800, 10), t1 + Duration::from_secs(2)));
        assert!(w.stalled(progress(4800, 10), t1 + Duration::from_secs(4)));
    }

    #[test]
    fn frames_must_keep_advancing() {
        let t0 = Instant::now();
        let mut w = StreamWatchdog::new(t0);
        w.opened(true, t0);
        assert!(!w.stalled(progress(480, 1), t0 + Duration::from_millis(10)));
        assert!(!w.stalled(progress(480, 1), t0 + Duration::from_millis(1500)));
        assert!(w.stalled(progress(480, 1), t0 + Duration::from_millis(1600)));
    }

    #[test]
    fn diagnostics_consume_the_panic_spot_per_stream() {
        static SPOT: PanicSpot = PanicSpot::new();
        let mut d = StreamDiagnostics::with_spot(&SPOT);
        SPOT.record("antigo.rs", 1);
        d.reset();
        assert_eq!(
            SPOT.take(),
            None,
            "o local do stream anterior foi descartado"
        );
        SPOT.record("travou.rs", 2);
        d.stalled();
        assert_eq!(SPOT.take(), None, "registrado na perda por travamento");
    }

    /// A abertura diz se a contagem falada foi instalada (I13-3).
    #[test]
    fn the_open_line_says_whether_the_voice_is_installed() {
        crate::test_support::CapturedLog::install();
        let diagnostics = StreamDiagnostics::default();
        for (voice, said) in [(true, "com contagem falada"), (false, "sem voz")] {
            let name = format!("Fone I13-3 {voice}");
            diagnostics.opened(&StreamInfo {
                device_name: name.clone(),
                sample_rate: 48_000,
                channels: 2,
                period_frames: Some(480),
                voice_installed: voice,
            });
            let line = format!("“{name}”: 48000 Hz, 2 canais, período 480 quadros, {said}");
            assert!(crate::test_support::CapturedLog::contains(&line), "{line}");
        }
    }

    #[test]
    fn xruns_are_logged_at_powers_of_two_and_once_on_close() {
        let mut report = XrunReport::default();
        // Um estalo por quadro durante 1000 quadros.
        let lines: Vec<u32> = (0..=1000).filter(|&t| report.on_total(t)).collect();
        assert_eq!(lines, [1, 2, 4, 8, 16, 32, 64, 128, 256, 512]);
        // Leituras espaçadas pulam potências: uma linha só por salto.
        let mut sparse = XrunReport::default();
        let lines: Vec<u32> = [0, 3, 3, 5, 9, 9]
            .into_iter()
            .filter(|&t| sparse.on_total(t))
            .collect();
        assert_eq!(lines, [3, 5, 9]);
        assert_eq!(report.on_close(1000), Some(1000), "o total ao fechar");
        assert_eq!(report.on_close(1000), None, "uma vez só");
        assert!(!report.on_total(5000), "fechado: nada mais");
        assert_eq!(
            XrunReport::default().on_close(0),
            None,
            "sem estalos, sem linha"
        );
        assert!(
            !XrunReport {
                next: u32::MAX,
                closed: false
            }
            .on_total(u32::MAX - 1)
        );
    }

    #[test]
    fn latency_is_an_exponential_moving_average() {
        let mut avg = LatencyAverage::default();
        avg.sample(0);
        assert_eq!(avg.ms(), None, "0 = ainda sem leitura");
        avg.sample(20_000);
        assert_eq!(avg.ms(), Some(20.0));
        avg.sample(30_000);
        let ms = avg.ms().unwrap();
        assert!((ms - 21.0).abs() < 1e-4, "{ms}");
    }

    #[test]
    fn xrun_total_agrees_in_number() {
        assert_eq!(xruns_label(1), "1 estalo de buffer");
        assert_eq!(xruns_label(2), "2 estalos de buffer");
    }
}
