//! V13-1: uma thread do pool do Windows que virou STA (o cpal chama `CoInitializeEx(STA)` na
//! thread que entrega os avisos de estado dos dispositivos, e não desfaz) faz toda
//! `ActivateAudioInterfaceAsync` seguinte do processo falhar com `RPC_E_CHANGED_MODE`
//! (“failed to get audio client … (os error -2147417850)”). O app abre o padrão pelo
//! endpoint (`Activate` síncrono na thread de controle), e a abertura continua funcionando.
//!
//! Num binário próprio: envenenar o pool afetaria os outros testes do processo. Precisa de
//! uma saída de áudio (sem nenhuma, não há o que abrir) e de um Windows em que o envenenamento
//! derrube a via assíncrona; sem isso o teste avisa que pulou (no stderr: rode com
//! `cargo test -p metronomo-infrastructure --test default_output_with_sta_pool_threads --
//! --nocapture` para ver). O stream abre pausado (sem som).
#![cfg(windows)]
#![allow(unsafe_code)]

use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use application::ports::{AudioPort, PortStatus, Waker};
use cpal::traits::{DeviceTrait, HostTrait};
use domain::BufferMargin;
use metronomo_infrastructure::CpalAudioPort;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback};

struct NoWake;

impl Waker for NoWake {
    fn wake(&self) {}
}

/// Quantas threads do pool viram STA (uma já basta para a falha).
const POISONED: usize = 8;

unsafe extern "system" fn enter_sta(
    _instance: PTP_CALLBACK_INSTANCE,
    context: *mut core::ffi::c_void,
) {
    // SAFETY: `context` é a barreira estática passada a `TrySubmitThreadpoolCallback`.
    let barrier = unsafe { &*(context as *const Barrier) };
    // SAFETY: inicializa o COM da thread do pool sem desfazer, como o cpal faz.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    barrier.wait();
}

/// Põe `POISONED` threads do pool, ao mesmo tempo, no STA.
fn poison_the_thread_pool() {
    let barrier: &'static Barrier = Box::leak(Box::new(Barrier::new(POISONED + 1)));
    for _ in 0..POISONED {
        let context = std::ptr::from_ref(barrier).cast_mut().cast();
        // SAFETY: a barreira vive até o fim do processo; o callback só a usa.
        unsafe { TrySubmitThreadpoolCallback(Some(enter_sta), Some(context), None) }
            .expect("callback no pool");
    }
    barrier.wait();
}

/// A via assíncrona do padrão virtual do cpal falha (confere que o envenenamento pegou).
fn async_activation_fails() -> bool {
    std::thread::spawn(|| {
        // SAFETY: inicializa o COM desta thread nova (no MTA, como a thread de controle).
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        cpal::default_host()
            .default_output_device()
            .is_some_and(|d| d.default_output_config().is_err())
    })
    .join()
    .unwrap()
}

#[test]
fn the_default_output_opens_even_with_sta_threads_in_the_pool() {
    if cpal::default_host().default_output_device().is_none() {
        eprintln!("pulado: nenhuma saída de áudio nesta máquina");
        return;
    }
    poison_the_thread_pool();
    if !async_activation_fails() {
        // A pré-condição é do Windows, não do app: sem ela o teste não prova nada.
        eprintln!(
            "pulado: neste Windows, threads do pool no STA não derrubam a ativação assíncrona"
        );
        return;
    }
    let mut port = CpalAudioPort::new(Arc::new(NoWake));
    port.request_open(None, BufferMargin::Auto);
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = port.poll_status() {
            break status;
        }
        assert!(Instant::now() < deadline, "sem resposta da abertura");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        matches!(status, PortStatus::Opened(_)),
        "o padrão abre pelo endpoint: {status:?}"
    );
    port.request_close();
}
