//! Políticas com tempo: timer do exercício (§4.6.5), pausa ociosa do stream (§4.4) e o
//! relógio do TAP.

use std::time::{Duration, Instant};

use domain::{Bpm, ExerciseTimer, TapTempo};

use crate::deadlines::Deadlines;

/// Timer do exercício: conta a partir do 1º tempo real (fora da contagem) tocado com o
/// timer ligado.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TimerPolicy {
    started: Option<Instant>,
}

/// Decisão do timer num `update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimerCheck {
    Idle,
    Running { ends: Instant },
    Expired,
}

impl TimerPolicy {
    /// Nova geração, Stop, ou timer recém-ligado: recomeça no próximo tempo real.
    pub fn reset(&mut self) {
        self.started = None;
    }

    /// Tick agendado da geração corrente (fora da contagem) com o timer ligado.
    pub fn on_real_tick(&mut self, at: Instant, timer: &ExerciseTimer) {
        if timer.enabled && self.started.is_none() {
            self.started = Some(at);
        }
    }

    pub fn check(&self, now: Instant, timer: &ExerciseTimer, playing: bool) -> TimerCheck {
        match self.started {
            Some(start) if playing && timer.enabled => {
                let ends = start + Duration::from_secs(timer.duration_secs());
                if now >= ends {
                    TimerCheck::Expired
                } else {
                    TimerCheck::Running { ends }
                }
            }
            _ => TimerCheck::Idle,
        }
    }

    /// Tempo restante (o total, enquanto não começou).
    pub fn remaining(
        &self,
        now: Instant,
        timer: &ExerciseTimer,
        playing: bool,
    ) -> Option<Duration> {
        if !timer.enabled {
            return None;
        }
        let total = Duration::from_secs(timer.duration_secs());
        Some(match self.started {
            Some(start) if playing => total.saturating_sub(now.saturating_duration_since(start)),
            _ => total,
        })
    }
}

/// Pausa o stream depois de 30 s sem uso (economia; a 1ª batida seguinte sai igual).
#[derive(Clone, Copy, Debug)]
pub(crate) struct IdlePolicy {
    since: Option<Instant>,
}

/// Decisão da política ociosa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdleCheck {
    /// O motor está em uso (tocando, com comandos ou som por terminar).
    Busy,
    /// O stream já está pausado.
    Paused,
    Waiting {
        until: Instant,
    },
    /// Pausar agora.
    Pause,
}

impl IdlePolicy {
    pub const PAUSE_AFTER: Duration = Duration::from_secs(30);

    pub fn new(now: Instant) -> Self {
        Self { since: Some(now) }
    }

    /// `busy` = o motor não está ocioso; `active` = stream ativo.
    pub fn check(&mut self, now: Instant, busy: bool, active: bool) -> IdleCheck {
        if busy {
            self.since = None;
            return IdleCheck::Busy;
        }
        if !active {
            return IdleCheck::Paused;
        }
        let until = *self.since.get_or_insert(now) + Self::PAUSE_AFTER;
        if now >= until {
            IdleCheck::Pause
        } else {
            IdleCheck::Waiting { until }
        }
    }
}

/// Tap tempo medido a partir de um instante de origem (o `TapTempo` do domínio conta em
/// segundos); a contagem zera 3,5 s depois do último toque, com prazo agendado.
#[derive(Clone, Debug)]
pub(crate) struct TapClock {
    tap: TapTempo,
    origin: Instant,
}

impl TapClock {
    pub fn new(origin: Instant) -> Self {
        Self {
            tap: TapTempo::default(),
            origin,
        }
    }

    fn seconds(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.origin).as_secs_f64()
    }

    /// Um toque; `Some` com o BPM medido a partir do 2º.
    pub fn tap(&mut self, now: Instant) -> Option<Bpm> {
        let at = self.seconds(now);
        self.tap.tap(at)
    }

    pub fn count(&self) -> usize {
        self.tap.count()
    }

    /// Zera a contagem vencida e agenda a próxima expiração (a tela mostra a contagem).
    pub fn expire(&mut self, now: Instant, deadlines: &mut Deadlines) {
        let at = self.seconds(now);
        self.tap.expire(at);
        if let Some(expires) = self.tap.expires_at() {
            let wait = Duration::from_secs_f64((expires - at).max(0.0) + 0.01);
            deadlines.add(Some(now + wait));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::training::TimerMinutes;

    fn timer(on: bool) -> ExerciseTimer {
        ExerciseTimer {
            enabled: on,
            minutes: TimerMinutes::new(5),
        }
    }

    #[test]
    fn timer_ignores_ticks_while_off_and_starts_when_turned_on() {
        let t0 = Instant::now();
        let mut p = TimerPolicy::default();
        p.on_real_tick(t0, &timer(false));
        assert_eq!(
            p.check(t0 + Duration::from_secs(600), &timer(true), true),
            TimerCheck::Idle
        );
        p.on_real_tick(t0 + Duration::from_secs(600), &timer(true));
        assert_eq!(
            p.check(t0 + Duration::from_secs(601), &timer(true), true),
            TimerCheck::Running {
                ends: t0 + Duration::from_secs(900)
            }
        );
        assert_eq!(
            p.check(t0 + Duration::from_secs(900), &timer(true), true),
            TimerCheck::Expired
        );
    }

    #[test]
    fn idle_pauses_after_30_s_without_use() {
        let t0 = Instant::now();
        let mut idle = IdlePolicy::new(t0);
        assert_eq!(
            idle.check(t0, false, true),
            IdleCheck::Waiting {
                until: t0 + IdlePolicy::PAUSE_AFTER
            }
        );
        assert_eq!(
            idle.check(t0 + Duration::from_secs(10), true, true),
            IdleCheck::Busy
        );
        let t1 = t0 + Duration::from_secs(11);
        assert_eq!(
            idle.check(t1, false, true),
            IdleCheck::Waiting {
                until: t1 + IdlePolicy::PAUSE_AFTER
            }
        );
        assert_eq!(
            idle.check(t1 + IdlePolicy::PAUSE_AFTER, false, true),
            IdleCheck::Pause
        );
        assert_eq!(
            idle.check(t1 + IdlePolicy::PAUSE_AFTER, false, false),
            IdleCheck::Paused,
            "pausado não é o mesmo que ocupado"
        );
    }

    #[test]
    fn tap_clock_expires_with_a_deadline() {
        let t0 = Instant::now();
        let mut tap = TapClock::new(t0);
        assert!(tap.tap(t0).is_none());
        assert!(tap.tap(t0 + Duration::from_millis(500)).is_some());
        let mut d = Deadlines::default();
        tap.expire(t0 + Duration::from_secs(1), &mut d);
        assert!(
            d.earliest()
                .is_some_and(|at| at <= t0 + Duration::from_secs(5))
        );
        tap.expire(t0 + Duration::from_secs(5), &mut Deadlines::default());
        assert_eq!(tap.count(), 0);
    }
}
