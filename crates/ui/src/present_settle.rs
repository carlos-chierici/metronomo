//! Repinturas de assentamento depois de a janela aparecer (V6-2).
//!
//! A frio, em alguns drivers OpenGL (Intel HD 4000 com glow), o quadro apresentado logo
//! depois do `ShowWindow` se perde e a janela fica branca; parado, o app não repinta sem
//! entrada (RNF-04) e só o mouse por cima a desenhava. Depois de cada evento que mostra a
//! janela — o 1º quadro, o foco ganho e a volta de minimizada — a moldura pede alguns
//! quadros numa escada de prazos crescentes e depois volta a esperar: no máximo
//! [`LADDER`]`.len()` quadros por evento, exceção documentada no §4.3 (“Prazos”).
//!
//! O foco e a minimização são lidos do estado da janela em cada quadro (`ViewportInfo`), não
//! do evento de foco: qualquer quadro depois de a janela ganhar o foco arma a escada, também
//! o da repintura que a 2ª instância pede ao trazê-la para a frente (V13-2).
//!
//! O instante é sempre injetado (`now`): os testes andam no tempo sem esperar.

use std::time::{Duration, Instant};

/// Prazos da escada, contados do evento.
pub const LADDER: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_millis(1000),
];

/// Um estado da janela lido a cada quadro (`None` = desconhecido, não muda nada): diz quando
/// ele passa de falso a verdadeiro. Começa falso (a janela acabou de aparecer).
#[derive(Debug, Default)]
struct Rising(bool);

impl Rising {
    fn rose(&mut self, value: Option<bool>) -> bool {
        let Some(value) = value else {
            return false;
        };
        let rose = value && !self.0;
        self.0 = value;
        rose
    }
}

/// Escada de repinturas depois de a janela aparecer.
#[derive(Debug)]
pub struct PresentSettle {
    ladder: &'static [Duration],
    /// Quando a escada começou (`None`: nada pendente).
    since: Option<Instant>,
    /// O 1º quadro já armou a escada.
    started: bool,
    /// A janela à vista (não minimizada) no último quadro em que se soube.
    shown: Rising,
    /// A janela com o foco no último quadro em que se soube.
    focused: Rising,
}

impl Default for PresentSettle {
    fn default() -> Self {
        Self::new(&LADDER)
    }
}

impl PresentSettle {
    /// Escada com os prazos dados (vazia nos testes da moldura: o tempo real deles não
    /// anda, e a escada só manteria os quadros acordados).
    pub fn new(ladder: &'static [Duration]) -> Self {
        Self {
            ladder,
            since: None,
            started: false,
            shown: Rising::default(),
            focused: Rising::default(),
        }
    }

    /// Recomeça a escada a partir de `now` (a janela acabou de aparecer).
    pub fn arm(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// Estado da janela lido neste quadro (`None` = desconhecido): a volta de minimizada e o
    /// foco ganho rearmam.
    pub fn track(&mut self, minimized: Option<bool>, focused: Option<bool>, now: Instant) {
        let restored = self.shown.rose(minimized.map(|m| !m));
        let focus_gained = self.focused.rose(focused);
        if restored || focus_gained {
            self.arm(now);
        }
    }

    /// Quanto falta para o próximo degrau ainda não vencido (os vencidos são este quadro);
    /// `None` depois do último. O 1º chamado arma a escada.
    pub fn next(&mut self, now: Instant) -> Option<Duration> {
        if !self.started {
            self.started = true;
            self.arm(now);
        }
        let since = self.since?;
        let elapsed = now.saturating_duration_since(since);
        let next = self.ladder.iter().find(|step| **step > elapsed);
        match next {
            Some(step) => Some(*step - elapsed),
            None => {
                self.since = None;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// O 1º quadro arma: 100, 250, 500 e 1000 ms depois dele, e então nada.
    #[test]
    fn ladder_yields_its_deadlines_then_none() {
        let t0 = Instant::now();
        let mut settle = PresentSettle::default();
        assert_eq!(settle.next(t0), Some(MS(100)));
        assert_eq!(
            settle.next(t0 + MS(40)),
            Some(MS(60)),
            "outro quadro no meio"
        );
        assert_eq!(settle.next(t0 + MS(100)), Some(MS(150)));
        assert_eq!(settle.next(t0 + MS(250)), Some(MS(250)));
        assert_eq!(settle.next(t0 + MS(500)), Some(MS(500)));
        assert_eq!(settle.next(t0 + MS(1000)), None, "fim da escada");
        assert_eq!(
            settle.next(t0 + MS(5000)),
            None,
            "parado volta a esperar (RNF-04)"
        );
    }

    /// Cada degrau custa um quadro: no máximo `LADDER.len()` por evento.
    #[test]
    fn at_most_one_frame_per_step() {
        let t0 = Instant::now();
        let mut settle = PresentSettle::default();
        let mut now = t0;
        let mut frames = 0;
        while let Some(wait) = settle.next(now) {
            frames += 1;
            now += wait;
        }
        assert_eq!(frames, LADDER.len());
    }

    /// Foco ganho e volta de minimizada, lidos do estado da janela, rearmam; o que continua
    /// igual (ou desconhecido) não.
    #[test]
    fn focus_and_restore_rearm_the_ladder() {
        let t0 = Instant::now();
        let mut settle = PresentSettle::default();
        settle.track(Some(false), Some(false), t0);
        settle.next(t0);
        assert_eq!(settle.next(t0 + MS(2000)), None);
        settle.track(Some(false), Some(true), t0 + MS(3000));
        assert_eq!(settle.next(t0 + MS(3000)), Some(MS(100)), "foco rearma");
        assert_eq!(settle.next(t0 + MS(4100)), None);
        settle.track(Some(false), Some(true), t0 + MS(4200));
        settle.track(None, None, t0 + MS(4300));
        assert_eq!(
            settle.next(t0 + MS(4300)),
            None,
            "com o foco que já tinha, nada"
        );
        settle.track(Some(true), Some(false), t0 + MS(5000));
        settle.track(None, None, t0 + MS(5100));
        assert_eq!(settle.next(t0 + MS(5200)), None, "minimizada não arma");
        settle.track(Some(false), Some(false), t0 + MS(6000));
        assert_eq!(
            settle.next(t0 + MS(6000)),
            Some(MS(100)),
            "restaurada rearma"
        );
        assert_eq!(settle.next(t0 + MS(7000)), None);
        settle.track(Some(false), Some(false), t0 + MS(8000));
        assert_eq!(settle.next(t0 + MS(8000)), None, "normal continua normal");
        settle.track(Some(false), Some(true), t0 + MS(9000));
        assert_eq!(
            settle.next(t0 + MS(9000)),
            Some(MS(100)),
            "o foco de novo, depois de perdê-lo, rearma"
        );
    }

    /// Sem escada (testes da moldura), nada é pedido.
    #[test]
    fn empty_ladder_never_asks() {
        let mut settle = PresentSettle::new(&[]);
        let t0 = Instant::now();
        assert_eq!(settle.next(t0), None);
        settle.track(Some(false), Some(true), t0);
        assert_eq!(settle.next(t0), None);
    }
}
