# Revisão de código

Cada rodada é feita por revisores independentes (domain+engine, application, infrastructure+app, ui).
Todos os achados — graves, médios e baixos — são corrigidos e a rodada se repete até zerar.

## Rodada 1

### domain + engine (0 graves, 5 médios, 21 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E1 | M | Desligar treinador: engine usava `self.bpm` e ignorava `p.bpm` | corrigido |
| E2 | M | Importação: contagem de ignorados errada (setlists descartados não contados; correções contadas como ignorados) | corrigido |
| E3 | M | `id` obrigatório em Setlist/SetlistItem descarta setlist inteiro; ids duplicados não detectados | corrigido |
| E4 | M | Classe “por ciclo”/numerador aplicada no meio do segmento (`display_beats`, `cycle_beats`) | corrigido |
| E5 | M | `Scheduler` com responsabilidades demais; estado duplicado nas regras com campos `pub` | corrigido |
| E6 | B | `Finished`: fade começa no 1º quadro do buffer, não no fim do compasso | corrigido |
| E7 | B | `EngineSnapshot.bpm` nunca lido | corrigido |
| E8 | B | Guarda `MAX_SEGMENTS_PER_RUN` para sem emitir `Stopped` | corrigido |
| E9 | B | Roubo de voz pode sobrescrever voz em fade/recém-roubada (estalo) | corrigido |
| E10 | B | Despacho duplo por modo (`TempoStrategy` × `TrainerPlan::decide`); `decide_*` públicos | corrigido |
| E11 | B | Duplicações: xorshift, `reference_pulses`/`cycle_beats`, números mágicos | corrigido |
| E12 | B | API pública excessiva (módulos `pub`), `Copy` em structs grandes, código morto | corrigido |
| E13 | B | Comentários errados (`MAX_TICKS`, “ticks restantes”, `item_ids`) | corrigido |
| E14 | B | Acentos ausentes/inválidos usam padrão de 4/4 em vez de `default_for(signature)` | corrigido |
| E15 | B | `version` regravado com o valor lido; visibilidade inconsistente | corrigido |
| E16 | B | `Bpm` e `SubdivisionMask` fracionários não registram problema | corrigido |
| E17 | B | `RandomMute` não impõe passos de 5 | corrigido |
| E18 | B | Woodblock/Cowbell divergem da §4.7 | corrigido |
| E19 | B | `SoundBank` limita a taxa a ≥ 8000 em silêncio | corrigido |
| E20 | B | `PracticeLog` só ordena no `add` | corrigido |
| E21 | B | Teste de horário de verão depende do fuso da máquina; domain usa `Local` | corrigido |
| E22 | B | `no_alloc`: retomada não exercitada; faltam Degraus, Stop, Restart, gaps, reajuste de BPM | corrigido |
| E23 | B | Lacunas em `scheduler/tests.rs` | corrigido |
| E24 | B | Lacunas nos testes do domain (`next_unique`, descida, leitura tolerante) | corrigido |
| E25 | B | Campos `pub` do `Preset` permitem quebrar a invariante `sub`/`mask` | corrigido |
| E26 | B | PLANO §4.9/§4.1 não descrevem `Measure` | corrigido (PLANO v1.9) |

### application (0 graves, 10 médios, 25 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A1 | M | Semente do RNG constante; não injetável | corrigido |
| A2 | M | Play/Preview em `Failed` ficam presos na fila; UI mostra “tocando” | corrigido |
| A3 | M | Descarte do VisualClock na recriação ineficaz (ticks drenados após o descarte) | corrigido |
| A4 | M | `count_in_default` só aplicado com `state` ausente | corrigido |
| A5 | M | Backup re-serializa da memória; não descarrega pendentes nem copia do disco | corrigido |
| A6 | M | Após `Lost` não atualiza a lista de dispositivos | corrigido |
| A7 | M | Importação: parse na thread da UI; aviso mistura correções e ignorados | corrigido |
| A8 | M | `timer_start` corre com timer desligado; ligar depois para na hora | corrigido |
| A9 | M | `AppController` God object | corrigido |
| A10 | M | `MetronomeService` acumula responsabilidades | corrigido |
| A11 | B | Desligar treinador grava `round(bpm)` e o engine mantém o exato | corrigido |
| A12 | B | `TapTempo::expire` nunca chamado; `tap()` agenda gravação sem BPM novo | corrigido |
| A13 | B | Falha de gravação reagenda para sempre; `file`→`FileKind` por string | corrigido |
| A14 | B | “Restaurar padrões” anuncia backup antes do job terminar | corrigido |
| A15 | B | `save_preset` renomeia antes de validar o destino | corrigido |
| A16 | B | `stream` mantém `StreamInfo` antigo em `Failed`/`Opening` | corrigido |
| A17 | B | `retry_attempt` compartilhado e não zerado em `select_output` | corrigido |
| A18 | B | Reabertura para voz antes do fade do Stop | corrigido |
| A19 | B | Sem prazo de reenvio para comandos presos; Preview com `<=` | corrigido |
| A20 | B | `VisualState.playing/generation` sem uso e errados | corrigido |
| A21 | B | `TransportStatus` duplica `VisualState`; `reference` sempre verdadeiro | corrigido |
| A22 | B | Lei de Deméter: `tracker_mut()`, `repo_mut()` no controller | corrigido |
| A23 | B | `TransportObserver` fora de `ports.rs` | corrigido |
| A24 | B | Nomes de arquivo repetidos; `Repository::file_name()` sem uso | corrigido |
| A25 | B | Tags `u64` mágicas | corrigido |
| A26 | B | `AppDeps` com `(repo, LoadOutcome)` redundante; voz como `mpsc::Receiver` concreto | corrigido |
| A27 | B | API pública excessiva e código morto | corrigido |
| A28 | B | `take_all()` com retorno ignorado e doc errada | corrigido |
| A29 | B | Gravação do State marcada em ~10 lugares, às vezes sem mudança | corrigido |
| A30 | B | “Tentando de novo…” convive com “Áudio reconectado”; 1ª abertura anuncia reconexão | corrigido |
| A31 | B | Recuperação do `.bak` com principal ausente sem aviso | corrigido |
| A32 | B | `sanitize_file_name` sem nomes reservados do Windows | corrigido |
| A33 | B | Testes fracos (pausa ociosa, Finished, gerações, linha inútil) | corrigido |
| A34 | B | Lacunas de teste do §6 | corrigido |
| A35 | B | Divergências de contrato com §4.0/§4.2 (alinhar plano) | corrigido (PLANO v1.9) |

### infrastructure + app (2 graves, 9 médios, 20 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I1 | G | Erro de leitura não-`NotFound` marca corrompido, não preserva o principal e o shutdown sobrescreve (perda de histórico) | corrigido |
| I2 | G | Tempo-limite de 2 s não vale para o dispositivo padrão (`default_output_config` bloqueia sem prazo); thread de controle trava para sempre | corrigido |
| I3 | M | Morte da thread de controle não detectada | corrigido |
| I4 | M | Latência sem média móvel; `latency_ms` nunca escrito; `period` errado; info velha após falha | corrigido |
| I5 | M | `ResourceExhausted` tratado como Busy | corrigido |
| I6 | M | Sobras do stream antigo misturadas aos ticks novos (= A3) | corrigido |
| I7 | M | Falha ao renomear para `.corrompido` só loga; próxima gravação apaga | corrigido |
| I8 | M | Backup grava da memória (= A5) | corrigido |
| I9 | M | Importação sem limite de tamanho, parse na UI, BOM não removido (= A7) | corrigido |
| I10 | M | Porta de voz não injetada; `NoVoice` ausente; número mágico 16 | corrigido |
| I11 | M | `CpalAudioPort` sem ponto de injeção do controlador; lógica sem testes | corrigido |
| I12 | B | Respostas da thread de controle sem número de pedido | corrigido |
| I13 | B | Watchdog nunca arma se o 1º callback não chega | corrigido |
| I14 | B | Reserva `BufferSize::Default` repete com qualquer erro | corrigido |
| I15 | B | Diagnóstico: `RealtimeDenied` não contado, `xruns` morto, detalhe descartado, mapeamento duplicado, `u8` soltos, `StreamInvalidated` | corrigido |
| I16 | B | Hook de pânico na thread de áudio faz E/S; release sem símbolos; engine sem otimização em dev | corrigido |
| I17 | B | `env_logger` sem stderr em release: logs perdidos | corrigido |
| I18 | B | Thread de E/S morta descarta gravações sem `SaveFailure`; pânico no diálogo deixa `busy` | corrigido |
| I19 | B | `.tmp` deixado em falha; serialização falha grava 0 bytes | corrigido |
| I20 | B | Regra de rotação do `.bak` dividida entre repositório e thread | corrigido |
| I21 | B | Recuperação pelo `.bak` com principal ausente sem aviso (= A31) | corrigido |
| I22 | B | CSV: injeção de fórmula; testes sem `\n`/`\r` | corrigido |
| I23 | B | RIFF: `fmt` curto, `data` 0/0xFFFFFFFF, taxa 0, retorno de `LoadAsync` ignorado | corrigido |
| I24 | B | Corte final antes de normalizar; erros de `RoInitialize` ignorados; voz padrão/pt-BR não preferida | corrigido |
| I25 | B | `Command::new("explorer")` busca na pasta do exe | corrigido |
| I26 | B | Nomes de arquivo duplicados; `SaveFailure.file` por texto (= A24) | corrigido |
| I27 | B | API pública excessiva; `system.rs` e `audio_control.rs` com baixa coesão | corrigido |
| I28 | B | Cargo: dependências/features sem uso; `Media_Core` fora do §3; sem lint de `SAFETY` | corrigido |
| I29 | B | `voice.clone()` copia amostras a cada reabertura | corrigido |
| I30 | B | PLANO §4.2 diverge de `ports.rs` (= A35) | corrigido (PLANO v1.9) |
| I31 | B | Lacunas de teste (json_store, alocação do callback, `classify`, `decode_wav`) | corrigido |

### ui (2 graves, 18 médios, 21 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U1 | G | Botões ↑/↓ da linha do setlist nunca recebem clique (interact da linha registrado por cima) | corrigido |
| U2 | G | Pêndulo salta no tempo 1 com numerador ímpar (paridade do índice no compasso) | corrigido |
| U3 | M | Espaço com `repeat` vaza para o widget focado | corrigido |
| U4 | M | Atalhos ativos com modal aberto; “Atualizar item carregado” usa o item do despacho | corrigido |
| U5 | M | Buffer “Renomear setlist” sem dirty/owner/flush | corrigido |
| U6 | M | Buffers de nome/anotações não ressincronizam com mudança externa | corrigido |
| U7 | M | `Slider` arredonda ao passo sem interação e marca mudança | corrigido |
| U8 | M | Slider sem trava de foco para ←/→ | corrigido |
| U9 | M | Repintura a cada 250 ms parado (RNF-04) | corrigido |
| U10 | M | `ScrollArea` sem `id_salt`: telas compartilham a rolagem | corrigido |
| U11 | M | Cabeçalhos: grupo da direita transborda sobre o título em larguras menores | corrigido |
| U12 | M | `BeatGrid` corta blocos com 14–16 tempos; pontos de septina invadem o vizinho | corrigido |
| U13 | M | Tabelas sem largura mínima real (setlists, prática) | corrigido |
| U14 | M | Geometria diverge do §4.11 (barra 220 px, ponto de quebra) | corrigido |
| U15 | M | `field_hover`/`nav_active` fora do teste de contraste; pares abaixo de 3:1 / 4,5:1 | corrigido |
| U16 | M | `chip` ignora `ui.is_enabled()` (desenho e `WidgetInfo`) | corrigido |
| U17 | M | Faixa fixa de arquivo somente leitura (D14) virou aviso dispensável | corrigido |
| U18 | M | Estatísticas da Prática recalculadas a cada quadro | corrigido |
| U19 | M | Acessibilidade: `widget_info` e anel de foco faltando; textos errados | corrigido |
| U20 | M | Design: telas importam widgets de outras telas; widgets duplicados dentro das telas; pisca-borda no `app.rs` | corrigido |
| U21 | B | Comentário errado sobre liberação de tecla | corrigido |
| U22 | B | `glow(None, …)` morto; brilho duplicado | corrigido |
| U23 | B | API e código morto (`push`, `Screen::id`, `is_busy`, `preset_glyph`, `Icon::Search`, `log`, módulos `pub`) | corrigido |
| U24 | B | `contrast_pairs` público com `Box::leak` | corrigido |
| U25 | B | Alocações por quadro (fonte, texto, sílabas, busca, `view()` 3×) | corrigido |
| U26 | B | Título do compacto sem `truncate()` | corrigido |
| U27 | B | Mini blocos acendem na contagem | corrigido |
| U28 | B | Anterior/Próximo habilitados nas pontas | corrigido |
| U29 | B | Diálogo salvar: “Sem nome” literal, “Meus presets” duplicado, sem foco inicial | corrigido |
| U30 | B | Enter global reenvia `RenameSetlist` | corrigido |
| U31 | B | Nomes de setlist não truncados | corrigido |
| U32 | B | Nomes de andamento distribuídos por igual, não nas faixas reais | corrigido |
| U33 | B | Cor decidida por `title == "TAP"` | corrigido |
| U34 | B | “Voz” desabilitada sem dica durante a síntese | corrigido |
| U35 | B | Comentário de dispositivos errado; “taxa: 0 Hz” | corrigido |
| U36 | B | Lista de atalhos duplicada à mão | corrigido |
| U37 | B | Tamanhos de janela repetidos | corrigido |
| U38 | B | Aviso com `wrap()` em `horizontal` passa de 380 px | corrigido |
| U39 | B | Grade comum ilegível com MMC grande | corrigido |
| U40 | B | Funções longas | corrigido |
| U41 | B | Lacunas de teste headless | corrigido |

**Resultado da rodada 1:** 133 achados (4 graves, 42 médios, 87 baixos), todos corrigidos. `cargo clippy --workspace --all-targets -- -D warnings` limpo; `cargo test --workspace` com 261 testes verdes (domain 56, engine 56 + alocação, application 64, infrastructure 27, ui 57).

### Validação manual no app (após a rodada 1)

| # | Sev. | Achado | Status |
|---|---|---|---|
| V1 | G | Toda reabertura do stream falhava (`RPC_E_CHANGED_MODE`): a thread de controle era STA e a reativação do dispositivo padrão exige MTA | corrigido (thread de controle entra em MTA) |
| V2 | G | ↑/↓ das linhas do setlist ainda não funcionavam no app real: a área de avisos cobria a tela e a linha que sente arrasto se sobrepunha aos botões | corrigido (área de clique só nas células; soltar sobre a própria linha ignorado; teste com cliques curtos e longos) |
| V3 | M | Cartão de aviso crescia até a altura da janela (`right_to_left` fora de uma linha) e engolia cliques | corrigido (linha com a altura do conteúdo; teste da altura da área) |
| V4 | G | Modo compacto mostrava só o título: o mesmo `right_to_left` solto empurrava BPM, Play e blocos para fora da janela | corrigido (teste headless 420×260) |

## Rodada 2

### domain + engine (0 graves, 2 médios, 15 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E2-1 | M | `parse_import` aceita qualquer objeto como setlist (importar `state.json` cria setlist vazio) | corrigido |
| E2-2 | M | Classe "por compasso" do denominador/agrupamento não existe: `levels` trocam no meio do compasso | corrigido |
| E2-3 | B | Acentos ilegíveis ainda caem no padrão 4/4 (`BeatPattern` devolve Ok) e contam 2 problemas | corrigido |
| E2-4 | B | Na contagem, numerador congelado no plano: regra do numerador atrasada um segmento | corrigido |
| E2-5 | B | `trainer_bar` conta com treinador desligado; retomada ignora programa pendente | corrigido |
| E2-6 | B | Fração da rampa usa `cfg.beats` ao vivo: mudar numerador faz o BPM voltar | corrigido |
| E2-7 | B | `TempoStrategy::Fixed(bpm)` nunca lido; estado duplicado | corrigido |
| E2-8 | B | Fade de parada com dois mecanismos (Engine conhece regra do agendador) | corrigido |
| E2-9 | B | `ParameterPolicy::update` copia campos um a um (campo novo esquecido silenciosamente) | corrigido |
| E2-10 | B | Contagem de correções inflada nos ids (lenient + reparo; importação) | corrigido |
| E2-11 | B | Importação: `items.clone()` desnecessário e `import` O(N²) | corrigido |
| E2-12 | B | Comentários errados (`MAX_COUNT`, doc duplicado em `RandomMute`, resumo sem "corrigidos") | corrigido |
| E2-13 | B | Números mágicos duplicados do domain no `sanitized` e no Notify | corrigido |
| E2-14 | B | API morta: `Engine::has_voice`, `ControlEvent::generation` | corrigido |
| E2-15 | B | PLANO: "≤ 48 ticks", cabeçalho "Versão 1.8", tabela de arquivos cortada | corrigido |
| E2-16 | B | `no_alloc`: contador cumulativo; sem roubo de voz; Poli sem gap/aleatório | corrigido |
| E2-17 | B | Faltam testes no agendador (Δ=0, retomada com gap/poli, Update na contagem, numerador na contagem, denominador) | corrigido |

### infrastructure + app (0 graves, 3 médios, 15 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I2-1 | M | Pânico contido trata todo pedido como Open: derruba o stream num `Enumerate` e pode entrar em laço enumerar→pânico | corrigido |
| I2-2 | M | Prazo de 4 s conta da fila (enumeração antes do Open); thread abandonada mantém o stream antigo tocando (dois metrônomos) | corrigido |
| I2-3 | M | `FileIoThread` sem `catch_unwind`: um pânico mata a persistência da sessão | corrigido |
| I2-4 | B | `controller_stopped` gera `OpenFailed` sem abertura pendente; recriação sem limite pode travar a UI | corrigido |
| I2-5 | B | Tempo-limite de ativação detectado por "timeout" (mensagem é localizada); comentário de `ACTIVATION_TIMEOUT` errado | corrigido |
| I2-6 | B | Formato (taxa/canais/período) não zerado durante `Opening` e após `Lost` | corrigido |
| I2-7 | B | Regra dos 3 s do 1º callback não vale depois de reativar um stream que já tocou | corrigido |
| I2-8 | B | `CpalAudioPort` com 5 responsabilidades; `StreamShared` com atômicos `pub` | corrigido |
| I2-9 | B | Backup para na 1ª cópia que falha, sem novas tentativas | corrigido |
| I2-10 | B | Mensagens da importação: tamanho arredondado e todo erro como "UTF-8" | corrigido |
| I2-11 | B | `BakPolicy` com `HashMap<_, bool>` sempre true | corrigido |
| I2-12 | B | Falha no `spawn` do diálogo: resposta falsa "já há janela aberta" + "cancelado" fantasma | corrigido |
| I2-13 | B | Pânico na síntese não acorda a UI | corrigido |
| I2-14 | B | Log: rotação só no início; comentário errado; `info!` do `audio_thread_priority` na thread de áudio | corrigido |
| I2-15 | B | Aviso de `AppPaths` antes do logger; 2ª instância rotaciona o log da 1ª | corrigido |
| I2-16 | B | Pânico na UI fecha a janela sem aviso e sem gravar | corrigido |
| I2-17 | B | Pânico na thread de áudio não deixa arquivo/linha registrado | corrigido |
| I2-18 | B | Faltam testes (retry com lock transitório, ida e volta dos 4 arquivos, pânico do controlador, guarda do diálogo, rotação do log, watchdog/média) | corrigido |

### application (0 graves, 4 médios, 20 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A2-1 | M | `stop_in_flight` fica true para sempre quando o Stop chega a motor parado: stream nunca pausa e a voz não instala | corrigido |
| A2-2 | M | `GaveUp`/`Failed` não para nem pausa o stream perdido: cliques podem continuar com a UI “parada” | corrigido |
| A2-3 | M | Falha de gravação só em `attempts` (zerado por `mark`): shutdown não regrava; backup pode copiar versão velha | corrigido |
| A2-4 | M | `MetronomeService` com 21 campos; espelho do motor espalhado (extrair `EngineMirror`) | corrigido |
| A2-5 | B | Na perda, `pump` antes do `check`: descarta os ticks antigos e acende os novos; sem descarte em Retrying/Failed | corrigido |
| A2-6 | B | Reabertura para a voz corta Notify/Preview em andamento | corrigido |
| A2-7 | B | Avisos de falha de gravação se acumulam (sem assunto) | corrigido |
| A2-8 | B | Semente repetida na retomada (mesma geração); `splitmix` local duplica o RNG do domínio | corrigido |
| A2-9 | B | Reenvio de 20 ms agendado também em Opening/Retrying | corrigido |
| A2-10 | B | `retry()` sem checar a fase; aviso “falhou” fica durante a reabertura | corrigido |
| A2-11 | B | `backoff` zerado em qualquer abertura: laço Opening→Ready→Retrying sem fim | corrigido |
| A2-12 | B | `Stopped` da geração corrente sem Stop em voo deixa “tocando” | corrigido |
| A2-13 | B | Sem prazo enquanto o Stop está em voo | corrigido |
| A2-14 | B | Voz pronta esperando o Stop aparece como “indisponível” | corrigido |
| A2-15 | B | Startup: Unreadable sem .bak não conta como perdido; exemplo ignora `count_in_default`; aviso errado para corrompido não preservado | corrigido |
| A2-16 | B | `IdleCheck::Busy` também significa pausado; predicado duplicado | corrigido |
| A2-17 | B | Trabalho desnecessário por update (clones, Vec, importação vazia marca gravação) | corrigido |
| A2-18 | B | Módulos `pub` expõem tipos internos | corrigido |
| A2-19 | B | Duplicação (matches por repositório, `Snapshot` montado 3×, collect+mark, trim do nome) | corrigido |
| A2-20 | B | Ordem de parâmetros inconsistente em `begin_generation` | corrigido |
| A2-21 | B | Comentário do `TimerPolicy` errado | corrigido |
| A2-22 | B | Teste com asserção que não testa (`request_devices`) | corrigido |
| A2-23 | B | Lacunas de teste (pausa após Stop em Opening, GaveUp, shutdown, retomada no controlador, abortado, meia-noite, Notify) | corrigido |
| A2-24 | B | Cabeçalho do PLANO com versão antiga | corrigido (v1.10) |

### ui (0 graves, 7 médios, 13 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U2-1 | M | Texto selecionado com contraste 2–3:1 (`selection.stroke = on_normal`); par fora do teste | corrigido (texto selecionado na cor do texto; pares com a seleção composta sobre campo, campo em foco e card no teste) |
| U2-2 | M | `TextField` sem foco/realce (token “campo em foco” não usado; sem anel de foco) | corrigido (`Look::field`: realce em hover/foco, borda e anel de foco; teste headless) |
| U2-3 | M | Marca de inserção do arrastar não corresponde ao resultado ao arrastar para baixo | corrigido (marca embaixo arrastando para baixo, em cima para cima; teste [A,B,C,D] → [B,C,A,D]) |
| U2-4 | M | Com busca ativa, ↑/↓ trocam com vizinho oculto | corrigido (vizinho visível com índice real; teste com busca de itens não adjacentes) |
| U2-5 | M | Faixa fixa e avisos no compacto escondem BPM/Play (mesmo sintoma do V4) | corrigido (selo na linha do título; só o aviso mais recente numa faixa no fluxo; teste 420×260 com cliques) |
| U2-6 | M | Pílulas de largura variável fazem o cabeçalho alternar entre 1 e 2 linhas; ids automáticos mudam (perde arrasto/foco) | corrigido (largura reservada nas pílulas e dicas, histerese de 24 px, escopos de id fixo; testes no Metrônomo e no Treinador) |
| U2-7 | M | Polirritmia com treinador: ponteiro e “Ciclo N BPM” usam o BPM do rascunho; regra do BPM mostrado duplicada | corrigido (`AppView::shown_bpm`/`shown_bpm_or` + `ScreenContext::shown_bpm`; anéis e ciclo pelo BPM que soa) |
| U2-8 | B | Dica dos campos (texto fraco) 4,49:1 no tema claro; fora do teste | corrigido (`weak_text_color = text3`; par no teste) |
| U2-9 | B | Tema aplicado dentro de `ui()`: 1º quadro e trocas com estilo misto; tema do Windows | corrigido (tema em `Shell::new` e no `raw_input_hook`, dois estilos, preferência fixa; teste do 1º quadro) |
| U2-10 | B | Rascunhos (`Preset`, `AppSettings`) clonados a cada quadro | corrigido (rascunhos na moldura, reclonados por `preset_version`/`settings_version`) |
| U2-11 | B | Curva/estimativa do treinador recalculadas a cada quadro (até ~24 mil `decide`) | corrigido (`PlanCache` por treinador, BPM e numerador) |
| U2-12 | B | Textos das linhas do setlist e hash da busca refeitos a cada quadro | corrigido (`ItemTable`: textos por linha em cache, busca refeita só com mudança, sem hash por quadro) |
| U2-13 | B | Chips com nome de exercício não truncam | corrigido (`Chip::max_width` com “…”, nome completo na dica e no AccessKit) |
| U2-14 | B | Enter no “Nome” do Salvar preset não confirma | corrigido (Enter salva como novo; teste) |
| U2-15 | B | Campo “Novo setlist” sem id fixo (perde foco) | corrigido (`field_id("novo-setlist")`; teste) |
| U2-16 | B | “Modo compacto” anunciado como aba | corrigido (papel no `NavItem`; “Modo compacto” é `Button`; teste) |
| U2-17 | B | Avisos não são região viva do AccessKit | corrigido (escopo do aviso com papel `Status`/`Alert` e `Live::Polite`/`Assertive`; teste) |
| U2-18 | B | `CompactScreen` fora do trait `Screen` | corrigido (`pinned` no `ScreenContext`; `CompactScreen: Screen`) |
| U2-19 | B | `SelectDevice`/`SetMargin` sem uso (dois caminhos para a mesma mudança) | corrigido (`SelectDevice`/`SetMargin` removidos; teste passou a usar `EditSettings`) |
| U2-20 | B | Lacunas de teste (cores derivadas, arrastar para baixo, compacto com faixa/avisos, cabeçalhos dinâmicos, busca) | corrigido (testes de cores derivadas, arrastar para baixo, compacto com faixa/avisos, cabeçalhos dinâmicos, busca, rascunho, tema) |

### Pedidos do usuário (após a rodada 2)

| # | Pedido | Status |
|---|---|---|
| P1 | Tela Metrônomo sem o rodapé de atalhos; nenhuma das 6 telas rola a 1280×860 | corrigido (espaçamentos e alturas compactados, listas longas rolam dentro do card; teste headless das 6 telas e do Metrônomo com swing e os 3 indicadores) |
| P2 | Card “Compasso” redesenhado | corrigido (leitura N/D, stepper redondo de contorno, denominador segmentado, “Compassos comuns” em grade uniforme, agrupamento no rodapé; teste) |
| P3 | Tela Treinador: propósito, Play/Stop, status útil e estado de cada card | corrigido (subtítulo, Play no modo Compasso e Espaço = Compasso, “Pronto · aperte Play ou Espaço”/“Nenhuma rotina ligada”, selo e borda de “ligado”; testes) |
| P4 | Gap click sem quebra de linha | corrigido (steppers numa linha, tipos num segmentado “Tudo · Subdivisões · Só o 1”; teste de 900 a 1920 px) |
| P5 | Polirritmia: controles ao lado dos anéis | corrigido (BPM que soa, andamento, duração do ciclo, Play grande, −5/−1/+1/+5; testes) |
| P6 | Tela de setlists reorganizada | corrigido (cards de setlist com renomear/excluir por ícone, tabela de 44 px com rotinas sob o nome e cabeçalho discreto, detalhe em seções com “Carregar no metrônomo” em destaque, ações agrupadas, estados vazios; testes antigos mantidos) |
| P7 | Restaurar o setlist de exemplo | corrigido (`SetlistLibrary::add_sample`, `AppAction::RestoreSampleSetlist` com aviso sem duplicar, confirmação de exclusão “não pode ser desfeito”; testes no domain, na application e na ui) |
| P8 | Prática: cards da mesma linha com a mesma altura | corrigido (`EqualHeights` em `card_grid` e `columns_equal`; teste headless) |

### Pedidos do usuário (2ª leva)

| # | Pedido | Status |
|---|---|---|
| Q1 | Botões de BPM: −5/−1 na mesma altura de +1/+5; −5/+5 maiores | corrigido (linha com a altura da leitura grande, botões de 52 e 44 px centralizados com o número; teste headless de centros e larguras) |
| Q2 | “Figura” (denominador) sem efeito visível e agrupamento só em casos fixos | corrigido (`Figure` e regra geral em `Grouping::for_meter` — rápidas em 3 e 2, lentas em 4 e 3, soma sempre o numerador; “Cada clique = ♪ (colcheia)” abaixo do seletor, dica da figura no card e legenda “♪ = 80” no BPM; testes no domain e na ui) |
| Q3 | “Sem setlist carregado” confuso: a tela não carrega setlists | corrigido (“Exercício livre” com “Escolher do setlist”, sem setas; com item: “setlist · item i de n”, setas desabilitadas nas pontas e “×”; `AppAction::LeaveSetlist` mantém o preset e grava o estado; testes na application e na ui) |
| Q4 | Treinador: explicar o uso | corrigido (card-guia “Como usar” com 3 passos e a nota de onde as rotinas valem e são salvas; widget `Guide`; teste de posição e compacidade) |
| Q5 | Status “Nenhuma rotina ligada” pouco claro | corrigido (`Routine`/`Preset::active_routines` no domain e `RoutineSummary` na ui: “Nenhuma rotina ligada · ligue uma abaixo”, “N rotina(s) ligada(s) · aperte Play ou Espaço” com os nomes na dica, status ao vivo tocando; o detalhe do setlist e a tabela usam o mesmo resumo — antes o “—” do domain nunca deixava aparecer “Nenhuma rotina ligada”; testes) |
| Q6 | Polirritmia: proporções comuns em linhas desiguais | corrigido (`ChipGrid`: 4 colunas de mesma largura e linhas cheias, a mesma grade dos compassos comuns; testes do widget e de 900 a 1920 px) |
| Q7 | Campos de texto altos demais na tela de setlists | corrigido (`TextField` de uma linha com 34 px e texto centralizado, também em linhas mais altas; anotações com margem compacta; testes do widget e da tela) |
| Q8 | Coluna de setlists estreita (“Rotina diá…”) | corrigido (260 px a 1280, 25% da largura até 320 px; renomear/excluir numa linha embaixo do nome do selecionado; 3 colunas a 1280 e empilhado a 900; teste do nome inteiro) |
| Q9 | Prática: conteúdo do “Hoje” mais baixo por causa do lápis | corrigido (`StatCard` com rótulo, valor e detalhe numa linha cada; lápis fora do layout, centralizado na linha do rótulo; teste das posições Y e do lápis) |
| Q10 | Margem de baixo diferente nos cards de número e nos gráficos | corrigido (detalhe cortado em uma linha; gráficos crescem até a altura da linha e a dica do “Minutos por dia” fica na linha do título; testes das margens com tolerância de 1 px) |
| Q11 | Conferir no app real | corrigido (garantido pelos testes headless acima e pelos testes de 1280×860 sem rolar e de 900 a 1920 px; conferência visual fica com o usuário) |

## Rodada 3

### domain + engine (0 graves, 1 médio, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E3-1 | M | Níveis só esperam o compasso quando o denominador muda, mas o agrupamento também depende do numerador (6/8 → 7/8 no meio do compasso mistura 3 + 3 e 2 + 2 + 3) | corrigido (`levels` valem já só com a mesma fórmula do compasso; a troca de fórmula entra em `same_bar_fields`; o numerador do compasso fica em `ParameterPolicy::bar_beats`; os tempos acrescentados continuam o padrão atual via `BeatPattern::continued_level`; testes na política e no agendador; §4.5) |
| E3-2 | B | Contagem da poli: tamanho do passo vinha do plano congelado e o plano seguinte de `count_in_beats()` ao vivo (atraso de um segmento; `index` ≥ `beats_in_bar`) | corrigido (tamanho do compasso de contagem fixado no início dele, usado no `step` e no `CountInPlanner` via `SegmentContext::count_in_beats`; teste; §4.6.2) |
| E3-3 | B | `count_in_bars.min(2)` com número mágico | corrigido (`MAX_COUNT_IN`) |
| E3-4 | B | `trainer_summary` refaz os predicados de `routine_on` e calcula o sinal do incremento à parte (Δ = 0 virava “-4”/“+4” conforme o BPM não arredondado) | corrigido (resumo montado de `active_routines()` com `routine_summary` por rotina; números e sinal de `trainer_plan()` via `TrainerPlan::signed_step`; testes com as quatro rotinas, descida e Δ = 0) |
| E3-5 | B | `Figure::of(den)` público com regra diferente de `TimeSignature::new` (6 → colcheia × semínima) | corrigido (`pub(crate)`, deriva o denominador de `TimeSignature::new(1, den)`; teste para 0–255) |
| E3-6 | B | Objeto com `name` e sem `items` aceito como setlist (um preset solto vira setlist vazio) | corrigido (só objetos sem chaves fora de `id`/`name`/`items`; teste) |
| E3-7 | B | PLANO: `TempoStrategy = Fixed(bpm)`; `EngineSnapshot` sem `trainer` e sem a regra da retomada com outro programa | corrigido |
| E3-8 | B | Comentários desatualizados (`stopped_at`, §4.6 → §4.6.7, numerador em `parameters.rs`); `stopped_at` com corpo padrão vazio; sem teste do fade no Stop e no Start que reinicia | corrigido (`stopped_at` obrigatório no `ScheduleOutput`; `restart_emits_stopped_then_started` verifica `stopped == [0]` no Start e no Stop) |
| E3-9 | B | `no_alloc` não cobria `apply_at_bar`, `rules.reconfigure`, `TempoStrategy::new` nem `restart_trainer` | corrigido (`Update` com fórmula, gap e alvo trocados na contagem e depois dela; retomada com programa diferente) |

### application (0 graves, 1 médio, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A3-1 | M | Uma 2ª perda não repetível menos de 10 s depois de uma reabertura caía em `Failed`; `Invalidated` (saída mudou) gastava a reabertura grátis (tirar o fone USB e o Windows trocar o padrão logo depois parava com “Tentar novamente”) | corrigido (`ReopenBudget`: 3 reaberturas imediatas em 30 s, janela deslizante; `Invalidated` num stream que tocava há ≥ 1 s e cujo stream novo abre é devolvido ao orçamento, sem laço abre → invalida; testes “perda → aberto → `Invalidated` em 2 s continua tocando” no supervisor e no controlador, orçamento que se esgota, que libera em 30 s e invalidações logo após abrir; §4.4) |
| A3-2 | B | Ao passar de `MAX`, o descarte podia remover o aviso recém-criado | corrigido (candidato procurado só entre os anteriores; teste) |
| A3-3 | B | `select_output` em `Failed` reabria sem `StreamEvent::Reopening` | corrigido (`user_reopen` único para trocar a saída e “Tentar novamente”: zera tudo e, a partir de `Failed`, emite `Reopening`; testes no supervisor e no controlador) |
| A3-4 | B | `saved_state` partia da memória: estado não restaurado ou com item carregado filtrado nunca era regravado sem outra mudança | corrigido (`Startup::state_restored`; sem restauração ou com o item sumido, o `state.json` é marcado na criação; testes) |
| A3-5 | B | Reexporte morto `engine::{Layer, TickKind}` em `view`; PLANO com `split`, `next()` e o reexporte | corrigido (reexporte removido; PLANO com `PracticeService::begin_generation`, `LibraryService::neighbor`, `replace_preset` e sem o reexporte — §4.0, §4.1, §4.2, §4.3, §4.10) |
| A3-6 | B | Dois caminhos públicos para `AppView`, `FileKind` e os dados das portas; `NoticeTopic`/`Notice::topic` públicos sem uso fora | corrigido (raiz = comando; `ports` = contratos e dados deles; `view` = `AppView`, `FileKind`, `AudioPhase`, `VisualState`, `Flash`; `NoticeTopic` e `Notice::topic` `pub(crate)`, `Notice::standalone` para os testes da ui (feature `testing`); imports de `app` e `ui` ajustados; §4.0) |
| A3-7 | B | `IdlePolicy::touch` era lógica morta (o motor ocupado zera o início da espera) | corrigido (removido, com os `now` que só serviam a ele em `halt`, `wake_audio`, `play`, `load`, `stop`, `notify`, `on_loss`, `pump`) |
| A3-8 | B | `trim_end_matches(['.', ' '])` com `.` morto (já virava `-`) e sufixo `-setlist` ignorando o `fallback` | corrigido (regra explícita documentada; corte em 80 sem espaço no fim; `{nome}-{fallback}` nos reservados; teste) |
| A3-9 | B | Faltavam testes: `Start` substituindo `Stop` com a fila cheia; lotes mistos em `poll_results`; itens 2 e 3 | corrigido (controlador com capacidade 1 fecha a sessão uma vez; `[Err, Ok]` → recuperado e `[Ok, Err]` → não gravado com nova tentativa; testes de A3-2 e A3-3) |

### infrastructure + app (0 graves, 2 médios, 9 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I3-1 | M | Os prazos de 4 s/10 s do port só eram conferidos quando a UI chamava `pump_replies`, e nada acordava a UI | corrigido (`Began { work, at }` com o instante da thread, que acorda a UI; `AudioPort::next_deadline` = trabalho + 4 s ou abertura + 10 s, somado aos `Deadlines` no `MetronomeService::update`; testes no port — `Began` sem resposta gera o prazo e depois `OpenFailed` — e no serviço; §4.2, §4.3, §4.4) |
| I3-2 | M | No encerramento, 4 `flush_blocking` de até 10 s cada na mesma fila, atrás de trabalhos lentos do usuário | corrigido (fila de duas faixas na `FileIoThread`: gravações dos repositórios na frente dos trabalhos do usuário, mantendo “pendentes antes do backup”; `flush_blocking(deadline) -> bool` espera só as gravações, com um prazo total de 10 s no `PersistenceCoordinator::shutdown`, e `log::error!` no estouro; testes com trabalho lento na frente e do prazo total; §4.2, §4.3, §4.9) |
| I3-3 | B | Thread de voz que não iniciava deixava `poll()` em `None` para sempre | corrigido (`Delivery::Failed` entrega `Some(Err(..))` uma vez; spawner injetável; teste) |
| I3-4 | B | `PanicSpot` guardava só o 1º pânico; o hook reconhecia a thread de áudio pelo nome do cpal e engolia pânicos fora do `catch_unwind` | corrigido (`PanicSpot::take` consumido pelo port a cada stream; marca por thread `CallbackMark` ligada no `CallbackRunner::render`; local registrado também na perda `Stalled`; testes do hook numa thread com a marca e numa thread “cpal_wasapi_out” sem ela; RNF-12) |
| I3-5 | B | Com o `rename` para `.1` falhando, cada linha tentava de novo e o arquivo crescia sem limite | corrigido (depois da falha só tenta de novo após mais `max_bytes`; teste com o `.1` preso) |
| I3-6 | B | `set_active(true)` armava o watchdog do 1º callback na hora, mas o `SetActive` podia esperar uma enumeração na fila (`Stalled` falso) | corrigido (a thread confirma o play com `Activated` e o watchdog conta dali; pausa desarma já; testes com `Enumerate` pendente e com confirmação depois de uma pausa; §4.4) |
| I3-7 | B | `Drop` do `MetronomeApp` (`ui/src/app.rs`) | corrigido (agente da ui) |
| I3-8 | B | Teste intermitente dos diálogos (conferia o waker antes de a thread chamá-lo) | corrigido (espera o `wake` com prazo) |
| I3-9 | B | Faltavam testes: MTA na thread de controle; `ControlLoop` com canais largados; `Opened` antigo depois de `request_close`; hook na thread de áudio | corrigido (backend dublê que confere `CoGetApartmentType == APTTYPE_MTA` no `open`; loop sem a UI sai sem executar o `Open` pendente e solta o stream; `Opened` antigo descartado com saúde `Closed` e filas soltas; teste do hook de I3-4) |
| I3-10 | B | `CpalAudioPort` com campos demais e testes de prazo escrevendo campos privados | corrigido (`RequestTracker` — número, abertura pendente, trabalho, `overdue(now)`, `next_deadline` — e `StreamSlot` — filas, sobras, instalar/retirar/drenar/silenciar; `MonotonicClock` injetado; testes de prazo pelo comportamento, avançando o relógio; §4.0, §4.1) |
| I3-11 | B | PLANO: `DeviceNotAvailable` na linha “qualquer outro”; grafo sem `serde`, `chrono`, `log` na infrastructure e sem `eframe`, `egui`, `log` no app | corrigido (linha própria `DeviceNotAvailable` → `Lost(DeviceGone)`; grafo de crates atualizado; §4.0, §4.4) |

### ui (0 graves, 2 médios, 12 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U3-1 | M | Fechar o renomear do setlist pelo lápis perdia a edição (campo deixa de ser desenhado, `lost_focus` não roda, buffer sujo e `RenameSetlist` “fantasma” depois) | corrigido (o lápis que fecha envia o nome pendente no mesmo quadro — `SetlistListPanel::toggle_rename`; teste: abrir, digitar, clicar no lápis → um único `RenameSetlist` no quadro do clique, buffer limpo e nada depois) |
| U3-2 | M | `remaining_height` usava `clip_rect().bottom() − cursor().top()`: dentro da rolagem da tela a lista de itens crescia conforme a página rolava (layouts de 2 colunas/empilhado) e o detalhe do item ficava inalcançável | corrigido (`PageViewport`: a moldura registra o fundo da área visível com a rolagem no topo no início do conteúdo rolável; `remaining_height` conta sem o deslocamento; testes a 900 e 1024 px — rolar a página não muda a distância lista → detalhe e “Carregar no metrônomo” fica alcançável — e da Prática, cujo histórico é o último card e não estica ao rolar até o fim) |
| U3-3 | B | Histerese do cabeçalho aplicada já na 1ª medida (começava em `Stacked`) | corrigido (`Memory::arrangement: Option`, a 1ª decisão com medida não tem folga; teste do 1º arranjo com folga < 24 px; conferido nas telas: só os cards Gap click e Timer do Treinador mudariam a 1280 px, mantidos empilhados como aprovados com `CARD_TITLE_MIN = 210`; alturas das 6 telas iguais às de antes) |
| U3-4 | B | Atalhos ativos com ComboBox/popup aberto (↓ na lista do Timbre baixava o BPM) | corrigido (`Gate::of(texto focado, modal, egui::Popup::is_any_open)`; RF-28 e §4.11 atualizados; testes do portão e da lista do Timbre aberta/fechada) |
| U3-5 | B | `TextField` limitava a largura da moldura mas não a do `TextEdit` | corrigido (largura limitada uma vez em `show`, a mesma na moldura e no texto) |
| U3-6 | B | Doc do `ItemRow` dizia que a área de clique ficava por baixo dos botões | corrigido (descreve o arranjo lado a lado, sem sobreposição) |
| U3-7 | B | ↑/↓ da tabela com o mesmo rótulo acessível em todas as linhas | corrigido (`ItemRow::move_label`: “Mover “Escalas” para cima/baixo”; testes procuram o rótulo por linha) |
| U3-8 | B | `ChipGrid` exigia `&[String]` e as telas montavam 8 `String` por quadro | corrigido (`ChipGrid<S: AsRef<str>>`; rótulos dos compassos comuns e das proporções em `LazyLock` estáticos) |
| U3-9 | B | Botões de BPM, a dica do treinador e o predicado “tocando neste modo” duplicados em Metrônomo, Polirritmia, Treinador e compacto | corrigido (widget `BpmNudges` com `BpmStep` — passos, tamanhos, bloqueio e `LOCKED_HINT` — em `widgets/bpm.rs`, junto com `BpmReadout`; `ScreenContext::playing_in(modo)`; visual mantido, −5/+5 maiores no Metrônomo; testes do widget) |
| U3-10 | B | `RoutineSummary::of` duas vezes por quadro no Treinador; `PlanCache` com `Option` morto | corrigido (`HeaderStatus::of` calcula o resumo uma vez para o texto e a dica; `PlanCache` guarda sempre um `PlanView` com chave, plano, curva e duração) |
| U3-11 | B | `position(r).unwrap_or((0, 0))` mostrava “item 1 de 0” | corrigido (sem posição, o cabeçalho mostra o exercício livre; teste) |
| U3-12 | B | `SetlistsScreen` com 11 campos | corrigido (`SetlistListPanel` — cards, renomear, criar — e `ItemDetailPanel` — nome e anotações — em `screens/setlists/`; a tela guarda a seleção, a busca, a tabela e os diálogos e só orquestra) |
| U3-13 | B | Lacunas de teste dos itens 1–4 | corrigido (testes de U3-1 a U3-4 acima, cada um conferido falhando com a correção desfeita) |
| U3-14 | B | `Drop` do `MetronomeApp` rodava o encerramento durante o desenrolar de um pânico (um 2º pânico abortaria o processo) | corrigido (`ClosingShell`: com `std::thread::panicking()`, o encerramento roda em `catch_unwind` e a falha vai para o `log::error!`; testes com um controlador cujo encerramento entra em pânico — o processo não aborta — e de encerramento único) |

## Rodada 4

Revisão das correções da rodada 3 e do código novo. Total: 0 graves, 1 médio, 18 baixos.

### domain + engine (0 graves, 0 médios, 4 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E4-1 | B | “Mesmo programa do treinador” escrito três vezes (`same_bar_fields`, `EngineSnapshot::same_trainer`, `apply_pending`) | corrigido (`command::same_trainer_program`; os três usos delegam a ela) |
| E4-2 | B | `EngineConfig::reference_pulses`, `cycle_beats`, `count_in_beats` e `EngineSnapshot::same_trainer` `pub` sem uso fora do engine | corrigido (`pub(crate)`) |
| E4-3 | B | Sem teste da retomada que já termina o programa (Parar: `Started` + `Finished`, nada planejado; Recomeçar: compasso 0 e BPM inicial) | corrigido (testes `resume_at_the_end_of_a_program_with_stop_finishes_at_once` e `…_with_restart_starts_it_over`) |
| E4-4 | B | Fade de parada/roubo numa voz ainda em `delay` (2º bipe do `Notify`) não corre durante a espera: depois toca 3 ms do ataque (estalo) | corrigido (voz com `delay > 0` que recebe fade sai na hora; testes do `Notify`, de `fade_all_from` e do roubo) |

### application (0 graves, 1 médio, 4 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A4-1 | M | Arquivos vindos do `.bak`, ilegíveis trocados pelo padrão ou corrigidos na leitura só eram regravados com outra mudança (aviso repetido a cada abertura; `setlists.json` ilegível sem `.bak` muda entre a 1ª e a 2ª abertura) | corrigido (`LoadOutcome::differs_from_disk` + lista única `Startup::rewrite`, que também cobre exemplo, estado novo e item sumido; ilegível sem `.bak` conta como ausente → exemplo nas duas aberturas) |
| A4-2 | B | `shutdown` decidia os “não gravados” sem colher os resultados ainda no canal | corrigido (apura como o `poll_results` antes de decidir; falhas no log) |
| A4-3 | B | Sem teste do prazo total único do `flush_blocking` e da parada no 1º `false` (`MemoryRepository` ignorava o prazo) | corrigido (dublê guarda o prazo e tem resposta configurável; teste do `agora + 10 s` e da parada) |
| A4-4 | B | `RESERVED` sem `COM0`, `LPT0` e `COM¹²³`/`LPT¹²³` | corrigido (lista com 30 nomes, casos no teste) |
| A4-5 | B | Doc de `StreamEvent::Reopening` desatualizada (também sai ao trocar saída/margem a partir de `Failed`) | corrigido |

### infrastructure + app (0 graves, 0 médios, 3 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I4-1 | B | `Opened` armava o watchdog com o `active` atual, mas a thread abriu com o `active` do pedido (`Stalled` falso se o play ficou na fila) | corrigido (`Opened { playing }`; arma só com `playing && active`, senão no `Activated`) |
| I4-2 | B | Thread de arquivos que sai deixava trabalhos enfileirados sem resposta; sem testes dos caminhos `alive = false` | corrigido (`Alive::drop` responde as duas faixas com erro e acorda a UI; lançador injetável e testes) |
| I4-3 | B | Teste do hook de pânico instalava um hook global sem restaurar e deixava pasta em `%TEMP%` | corrigido (corpo extraído para `CrashRecorder`, testado sem hook global; `TempDir` comum) |

### ui (0 graves, 0 médios, 7 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U4-1 | B | `SUSPENDED_NOTE` e doc de `shortcuts.rs` sem “lista suspensa aberta” | corrigido (texto e doc do módulo citam a lista suspensa aberta) |
| U4-2 | B | Compacto com o treinador tocando: −/+ bloqueados sem explicação (dica normal no hover) | corrigido (`Button::disabled_hint`; bloqueado, o hover de cada passo mostra `LOCKED_HINT` nas três telas; teste) |
| U4-3 | B | Alocações por quadro na tela de setlists (`move_label`, rótulo do `SetlistEntry`, `item_count`, `VisibleRow::list`) | corrigido (↑/↓ em `RowTexts`, rótulo do card no closure, `ItemCountLabels` por contagem, linhas visíveis guardadas no `ItemTable`; testes) |
| U4-4 | B | Detalhe do item reformata a cada quadro os textos que `RowTexts` já guarda (regra duplicada) | corrigido (o card lê `ItemTable::texts_of`; `RowTexts` guarda o resumo completo; teste) |
| U4-5 | B | Comentário errado em `item_table.rs` sobre ↑/↓ passarem pela linha | corrigido (o filtro é para o clique longo solto na própria linha) |
| U4-6 | B | Escolha Play/Stop duplicada em quatro telas | corrigido (`ScreenContext::play_or_stop` nas quatro telas; teste) |
| U4-7 | B | PLANO: cabeçalho 1.12, §9 sem a rodada U3, árvore do §4.1 sem `widgets/bpm.rs`, `screens/setlists/`, `PageViewport`, `ClosingShell` | corrigido (árvore do §4.1; versão e §9 pelo coordenador) |

## Pedido R1 — pulso pontuado e termos

Compassos compostos (numerador múltiplo de 3, ≥ 6, com /8 ou /16) contados na figura pontuada. Regra única no domain (`Pulse`, `BeatUnit`, `Meter`, `Preset::choose_signature`, `Preset::set_pulse`); engine, application, infrastructure e ui só consomem. PLANO v1.15 (RF-01, RF-03, RF-04, RF-06, RF-28, §4.5, §4.6.2, §4.6.7, D25).

| # | Item | Status |
|---|---|---|
| R1-1 | Conceito de pulso no compasso do preset, só em composto, leitura tolerante (ausente = figura) e entrada no pontuado ao escolher um composto vindo de um simples (mesmo número de BPM) | feito (`Pulse` em `Measure`, `TimeSignature::is_compound`, `Meter::new`/`chosen`, `Preset::choose_signature`; tela, chips e teclas 1–9; testes de leitura, correção e escolha) |
| R1-2 | Pontuado: tempos = num ÷ 3, BPM do tempo pontuado, subdivisões 1/3/6 com nomes do músico, 3 ao entrar e 1 por tempo ao sair; acentos e agrupamento sobre os tempos efetivos | feito (`Meter::beats`/`grouping`, `BeatUnit::subdivisions`/`subdivision_text`/`default_subdivision`, `BeatPattern::for_grouping`, `Preset::sub` em vigor; testes) |
| R1-3 | Trocar o pulso converte o BPM (÷ 3 / × 3) e o alvo do treinador, limitado a 20–400; incremento do treinador fica (BPM do pulso) | feito (`Preset::set_pulse`, `Bpm::scaled`; testes de ida e volta, fracionário e limites) |
| R1-4 | Engine com tempos, níveis e notas por tempo efetivos do domain; troca de pulso no compasso seguinte; contagem em tempos efetivos; no_alloc | feito (`EngineConfig::pulse`, `same_signature` com o pulso, `ParameterPolicy` adia tempos/subdivisão/BPM juntos; testes 6/8 ♩. = 60 e troca no meio do compasso; cenário pontuado no no_alloc) |
| R1-5 | UI: “Numerador”, “Unidade” com dica, linha “Pulso” só em composto, “Cada tempo = ♩.”, “2 tempos de 3 colcheias”, 2 blocos com 3 pontos, seletor restrito, legenda “♩. = 60”, setlists/compacto/treinador com “6/8 (♩.)” | feito (card Compasso com `PulseRow` e `caption_hinted`; no composto a dica do rodapé vai para o rótulo “Pulso” para caber a 1280×860, D25; testes headless de conteúdo, clique, conversão, largura 900–1920 e altura) |
| R1-6 | Exportação/importação com o pulso | feito (campo serializado no `Measure`; testes de estado, setlists e importação de arquivo antigo; o CSV da Prática não tem compasso e não muda) |
| R1-7 | Documentação | feito (PLANO v1.15, README, esta seção) |


## Pedido R2 — linha “Padrão” da subdivisão

| # | Pedido | Status |
|---|---|---|
| R2-1 | Na septina (7 posições) as pílulas da linha “Padrão” quebravam em duas linhas | feito (`pill_width`: largura natural de 38 px, encolhe até 26 px para todas as posições caberem numa linha, medida fora do `horizontal_wrapped` e com 1 px de folga de arredondamento; teste `pattern_positions_stay_on_one_row` a 900 e 1024 px, conferido falhando antes) |

## Rodada 5

Revisão das correções da rodada 4, do pulso pontuado (R1) e da linha “Padrão” (R2). Total: 1 grave, 6 médios, 39 baixos (achados apontados por mais de um revisor foram unidos). Achados da validação manual: V5-1 e V5-2.

### Validação manual

| # | Sev. | Achado | Status |
|---|---|---|---|
| V5-1 | B | No modo figura os rótulos das subdivisões supõem tempo de semínima (6/8 com ♪: “1 por tempo” aparece “Semínima”) | corrigido (escada `NoteValue`; na figura 1/2/4 por tempo = a figura dividida: 6/8 ♪ diz “Colcheia”, “Semicolcheias”, “Fusas”; testes por unidade) |
| V5-2 | B | Abrir o app de novo mostra só “O Metrônomo já está aberto.” em vez de trazer a janela existente para a frente | corrigido (`SingleInstance::acquire` → `Instance::{Primary(InstanceLock), Secondary(RunningInstance)}`; a 1ª publica o PID em `Local\Metronomo.Instance`; a 2ª procura a janela do PID sem dono, visível e com o título do `main.rs` a cada 100 ms por até 4 s, `SW_RESTORE` só se minimizada senão `SW_SHOW`, e `SetForegroundWindow` pela própria 2ª; com a 1ª fechando espera o mutex e segue como primária (`Handoff::Primary`); sem PID ou sem janela no prazo, a mensagem de antes; trait `WindowSystem` com `Win32Windows` e dublê; testes reais com `acquire_named` e com dublês, conferidos falhando sem a regra; janela real não conferida no app) |

### Transversal (domain, engine, application, ui)

| # | Sev. | Achado | Status |
|---|---|---|---|
| X5-1 | G | Trocar o pulso com o treinador tocando: `replace_preset` repõe o BPM antigo mas aceita pulso e alvo convertidos (andamento 3×, rampa invertida, preset incoerente gravado); a linha “Pulso” não é bloqueada | corrigido (com o treinador tocando, `replace_preset` recusa a edição que converte o BPM — linha Pulso ou numerador na mesma figura —, devolve `Locked` e o controlador avisa uma vez; a ui desabilita a linha por `trainer_locked`; testes no serviço, no controlador e no agendador; PLANO §4.6.3); ui: `PulseRow` dentro de `add_enabled_ui(!trainer_locked)` com `Segmented::disabled_hint(BpmNudges::LOCKED_HINT)` (tooltip e descrição); numerador, unidade e chips ficam livres e a recusa da application com aviso cobre a escolha rara que converteria (documentado no PLANO §4.6.3); teste headless com o treinador tocando: segmento desabilitado com a dica, clique sem mudar pulso nem BPM, parado volta a valer |
| X5-2 | M | Histórico mistura unidades de BPM (troca de pulso dentro da sessão; `max_bpm`/`evolution` e CSV comparam ♪ com ♩.) | corrigido (`TickEvent::meter`; o rastreador divide a sessão na troca de pulso com o speed trainer convertido; `HistoryEntry::pulse` tolerante; `max_bpm`/`evolution` em figuras por minuto; coluna “Pulso” no CSV; testes) |
| X5-3 | M | Tocando, a tela mostra a unidade/tempos do rascunho com o BPM e o realce do motor até a virada do compasso | corrigido na application (`VisualState::meter` do tick que soa; `sounding_bpm` sem o BPM do motor com troca de pulso pendente; teste); a ui usa o meter do `VisualState`: `ScreenContext::shown_meter` (unidade da legenda e da leitura do BPM, a do tick quando o BPM mostrado é o que soa) e `sounding_meter` (tempos do `BeatCircle`); o `BeatGrid` só realça quando os tempos do tick são os blocos do rascunho; teste com `ViewTweak` (6/8 ♪ soando com rascunho ♩.: “♩. = 60”, círculo de 6, sem realce; 4/4 soando: “♩ = 120”; mesma fórmula: realce) |

### domain + engine (0 graves, 0 médios, 16 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E5-1 | B | Subdivisão/máscara inválidas no pontuado não são normalizadas nem contadas na leitura | corrigido (o `Preset` normaliza subdivisão e máscara na leitura, contando a correção; `sub()`/`mask()` leem direto) |
| E5-2 | B | `Measure::set_signature` público contorna a regra pulso → subdivisão; comentário errado no no_alloc | corrigido (`Measure::set_signature` e `Measure::new` `pub(crate)`; `measure` privado com getter, `Preset::cycle_accent`/`set_accent`; testes de fora por `named`/`choose_signature`/`set_pulse`; comentário do no_alloc) |
| E5-3 | B | Troca de pulso durante a contagem só vale no 1º compasso real | corrigido (`ParameterPolicy::apply_at_count_in_bar`: a forma do pulso vale no compasso de contagem seguinte; treinador, gap e acentos no 1º real; testes) |
| E5-4 | B | BPM fracionário só na memória (gravado arredondado); contagem usa `cfg.bpm` cru e o compasso 0 o início arredondado do plano | corrigido (BPM gravado com até 2 casas, ♪100 → ♩.33,33 → ♪99,99 sobrevive a reabrir; contagem com treinador no início do plano; testes) |
| E5-5 | B | Glifos “3”/“6” do /16 pontuado parecem tercina/sextina | corrigido (/16 pontuado: ♬♬♬ e “Fusas”; teste) |
| E5-6 | B | Nomes de figuras duplicados entre `Figure`, `BeatUnit` e `Subdivision` (base de V5-1) | corrigido (`NoteValue` como fonte única; `Figure::note`; textos em tabela `LazyLock` derivada da regra; `Subdivision::{glyph, short, label}` removidos, formato serde igual) |
| E5-7 | B | `TimeSignature::grouping`, `Grouping::for_meter`, `BeatPattern::default_for` ignoram o pulso | corrigido (removidos; testes e `Default` por `Meter::grouping`) |
| E5-8 | B | `pub` desnecessário (`Pulse::figures_per_beat`, `BeatUnit::*`, `Meter::*`, `Grouping::new`, `Measure::new`, `Bpm::scaled`, reexport de `Figure`) | corrigido (`pub(crate)` nos itens citados e em `TimeSignature::figure`; módulo das figuras privado; reexport de `Figure` removido; nenhum era usado fora do domain) |
| E5-9 | B | Ramos mortos em `Meter::beat_summary` | corrigido (sempre plural; doc e PLANO §4.6.7) |
| E5-10 | B | “Shuffle blues” do exemplo em 12/8 na figura com swing | corrigido (12/8 pontuado ♩. = 96 com 3 colcheias; teste) |
| E5-11 | B | Numerador entre compassos da mesma figura (7/8 ↔ 9/8) salta 3× a velocidade; o stepper perde o pulso escolhido | corrigido (`choose_signature` converte na mesma figura pela regra única `Meter::tempo_factor_to`; outra figura mantém o número; testes, inclusive 12/8 → 9/8) |
| E5-12 | B | Conversão de pulso também muda o BPM da Polirritmia (não documentado) | corrigido (documentado no PLANO §4.6.6 e §4.6.7; BPM compartilhado) |
| E5-13 | B | `Measure` duplica `Meter` (campos soltos) | corrigido (`Measure` guarda `Meter`; JSON com `signature`/`pulse` de sempre; `EngineConfig::meter` no lugar de tempos/denominador/pulso) |
| E5-14 | B | Docs/comentários ainda dizem “numerador” onde são tempos efetivos; §6 sem testes do R1 | corrigido (parameters.rs, command.rs, scheduler.rs e PLANO §4.5, §4.6.3 e §6) |
| E5-15 | B | Lacunas de teste (contagem, treinador, retomada pontuada, `choose_signature` por unidade, alvo limitado, rampa com 2 tempos, gap/silêncio por tempo pontuado) | corrigido (testes do engine e do domain listados no PLANO §6) |

### application (0 graves, 0 médios além dos transversais, 3 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A5-1 | B | `SetBeats`/`set_beats` recebem o numerador (renomear para `SetNumerator`) | corrigido (`AppAction::SetNumerator`/`set_numerator`; ui e testes; PLANO RF-28) |
| A5-2 | B | Doc de `Reopening`/`retry` e PLANO §4.4 sem o Preview | corrigido (docs de `Reopening`/`retry` e PLANO §4.4 com Play e Preview) |
| A5-3 | B | Lacunas de teste do pulso na application | corrigido (testes: pulso tocando sem treinador, bloqueio com treinador, `SetNumerator(6)` de 3/8 com treinador recusado e em 6/8 sem efeito, rastreador com troca de pulso, BPM mostrado na pendência) |

### infrastructure + app (0 graves, 2 médios, 11 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I5-1 | M | Callback de erro do cpal aloca, formata e acorda a UI (lock do egui) em todo erro, inclusive xrun, na thread de áudio | corrigido (classificação pelo tipo antes de montar a mensagem, só montada na perda; `on_error` devolve se é perda e `error_callback` só acorda nela; teste no `no_alloc`: 50 xruns + tempo real recusado sem alocar e sem wake, perda acorda; conferido falhando sem a correção) |
| I5-2 | M | `CreateMutexW` com `ERROR_ACCESS_DENIED` (1ª instância elevada) vira “indisponível” e abre uma 2ª instância | corrigido (`mutex_role`, pura: `E_ACCESSDENIED` = outra instância aberta, sem handle; teste conferido falhando sem a regra) |
| I5-3 | B | Tempo-limite de ativação repetido com o buffer padrão estoura o prazo de 4 s | corrigido (`buffer_refused(&cpal::Error)` não repete quando a classificação dá serviço indisponível; teste com o texto real do `ERROR_TIMEOUT`) |
| I5-4 | B | `.bak` renovado por cópia direta, sem `.tmp`, `sync_all` e novas tentativas | corrigido (`rotate_bak`: cópia para `.bak.tmp`, `sync_all`, `rename` com `retrying`, `.bak.tmp` apagado na falha; testes com o `.bak` preso por 150 ms e preso de vez) |
| I5-5 | B | WAV float: descartar não finitos desalinha os canais | corrigido (não finito vira 0,0 no lugar; teste estéreo com NaN e ∞) |
| I5-6 | B | Linha morta do watchdog em `controller_stopped` | corrigido (linha removida; comentário diz que sem stream o watchdog não é consultado e a próxima abertura o arma) |
| I5-7 | B | Visibilidade maior que o uso em `stream_callback.rs` | corrigido (capacidades, `ErrorClass` e `classify` privados; só `open_error` e `error_callback` saem do módulo) |
| I5-8 | B | Dois `SystemClock` na mesma crate | corrigido (o monotônico privado virou `InstantClock`) |
| I5-9 | B | `windows_dir` em `fonts.rs` e `show_message` em `crash.rs` (coesão) | corrigido (`windows_dir` em `paths.rs`, `show_message` em `dialogs.rs`; reexports mantidos) |
| I5-10 | B | `json_store.rs` com quatro responsabilidades | corrigido (`file_io.rs`, `atomic_write.rs`, `file_jobs.rs`, `json_repository.rs`, com os testes de cada um; API pública e reexports iguais) |
| I5-11 | B | Dublês de `Waker` duplicados nos testes | corrigido (`NoWake` e `CountingWaker` em `test_support.rs`, junto com os ajudantes de arquivo preso) |
| I5-12 | B | Log inundado por xruns | corrigido (`XrunReport`: o total vai para o log ao alcançar cada potência de 2 e uma vez ao fechar o stream; teste da política) |
| I5-13 | B | Lacunas de teste (instância única, `Opened` pausado, `.bak` mais novo) e PLANO desatualizado | corrigido (testes de `Opened { playing: true }` com o port pausado e de `.bak` mais novo atrás de um principal ilegível, os dois conferidos falhando sem a regra; PLANO §3, §4.1, §4.3, §4.4, §4.9, F3, RNF-10, §6 e checklist atualizados) |

### ui (0 graves além do transversal, 2 médios, 9 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U5-1 | M | Testes de altura medem com fontes do egui, não Segoe: 6/8 com ♪ deve rolar a 1280×860 no app real (voz indisponível, DPI 125/150%) | corrigido (testkit com as fontes do app pela mesma carga `SystemFonts` — dependência só de teste — e `AppHarness::set_pixels_per_point`; folga: dica da voz no rótulo “Timbre”, dica do rodapé numa linha, no composto o segmento do pulso no lugar de “Cada clique/tempo”, `PULSE_CAPTION_W` 32 e `Segmented` com 4 px de folga de texto; Metrônomo 4/4 795, 6/8 ♪ 791, pontuados 757 de 824 px; Configurações com linhas de atalho de 24 px; testes de folga ≥ 16 px a 100/125/150% com e sem voz e de largura do pulso ≥ 6 px de 900 a 1920 px; PLANO D25/§4.11) |
| U5-2 | M | Card do item no setlist corta “6/8 (♩.)” | corrigido (`value_boxes`: largura de cada caixa pelo conteúdo, sobra dividida, valor que encolhe antes de cortar; teste com o “Shuffle blues” 12/8 ♩. selecionado a 1024–1600 px sem corte de BPM/compasso/subdivisão) |
| U5-3 | B | Texto do atalho 1–9 diz “Tempos por compasso” | corrigido (“Numerador do compasso” no `HELP` e no README; teste na tela Configurações) |
| U5-4 | B | Alocações por quadro no card Compasso | corrigido (`MeterTexts`/`MeterTextCache` por `Meter`: título, resumo, agrupamento e `PulseRow` com `&'static str`; `BpmCaption` por (unidade, BPM arredondado); unidades do treinador e resumo do programa em cache; testes) |
| U5-5 | B | Regras/rótulos do domain repetidos na ui (`DENOMINATOR_SEGMENTS`, faixa de BPM, `lead_in_beats`, `PULSE_HINT`) | corrigido (`DENOMINATOR_SEGMENTS` em `LazyLock` com os nomes das figuras do domain; faixa do treinador por `Bpm::MIN/MAX`; `EngineConfig::lead_in_beats` + `AppView::lead_in_beats` no lugar da conta na tela, com testes no engine e na application; `PULSE_HINT` sem o “(3 figuras)”) |
| U5-6 | B | Dicas: descrição igual ao nome (leitura dupla), dica do “Pulso” sem foco nem sinal visual | corrigido (`widgets::hover::hover_hint`: descrição só quando difere do nome, também desabilitado; botões, chips, switch, play, avisos e card de número; `PULSE_HINT` como descrição dos segmentos do pulso; rótulo com dica com sublinhado pontilhado, foco no Tab e tooltip no foco — `caption_hinted`, `card_title_hinted`; testes) |
| U5-7 | B | Textos acessíveis só com glifos (leitura do BPM, linha da tabela) | corrigido (`BpmReadout::unit`: “60 BPM de semínima pontuada, Larghetto”; `RowTexts::spoken` com `unit().name()` e `subdivision_text().label`, sem glifos; testes) |
| U5-8 | B | Treinador: “(em 6/8 (♩.))” e campos de BPM sem a unidade | corrigido (“≈ 01:20 em 6/8 (♩.)”, resumo no `PlanView`; `BpmFieldUnits`: “BPM (♩.) do preset”, “BPM (♩.)”, “BPM (♩.) por degrau” no pontuado; valores arredondados — teste com ♩. = 33,33 mostrando 33) |
| U5-9 | B | Docs/comentários desatualizados (`METER_ROW_GAP`, §4.11, §4.1, `PulseRow`) | corrigido (doc de `METER_ROW_GAP`, comentários da `PulseRow` e do card; PLANO §4.1 com `controls.rs` caption_sized/caption_hinted, `hover.rs`, `MeterTexts`, `BpmCaption`, `BpmFieldUnits`, `value_boxes`; §4.11 com as fontes dos testes e as dicas; §4.6.2/§4.6.3/§4.6.7; v1.17) |
| U5-10 | B | Lacunas de teste headless | corrigido (testes headless: resumo e unidades do treinador, atalho na tela Configurações, largura do composto 900–1920 px com 9/16 nos dois pulsos e 12/8 ♩. sem corte; também Prática com as unidades e o pulso no histórico e chips de subdivisão em /2, /4, /8, /16 e pontuados; cada teste novo conferido falhando com a correção desfeita) |

## Rodada 6

Revisão das correções da rodada 5. Total: 0 graves, 3 médios, 36 baixos (mais V6-1 e V6-2 da validação manual).

### Validação manual

| # | Sev. | Achado | Status |
|---|---|---|---|
| V6-1 | B | Chip de subdivisão sem glifo (“Fusas”, “Mínima”, “Semifusas”) mostra o nome duas vezes (no lugar do glifo e embaixo) | corrigido (domain: `SubdivisionText::glyph: Option` + `symbol()`; ui: `SubdivisionChip { text, selected, width }` desenha glifo + nome ou, sem glifo, só o nome numa linha centrada, negrito 14 px que encolhe até 10 (`fit_size`), altura 48 mantida; teste em 4/2, 4/8, 4/16, 12/16 pontuado e swing) |
| V6-2 | B | Em 4 aberturas seguidas a janela ficou branca até o mouse passar por cima (os quadros rodavam; não se repetiu nas aberturas seguintes) — investigar se falta um repaint depois de a janela ficar visível | corrigido (`PresentSettle` com o instante injetado: escada de 100, 250, 500 e 1000 ms armada no 1º `logic`, no `WindowFocused(true)` do `raw_input_hook` e na volta de minimizada; no máximo 4 quadros por evento; testes da escada, do foco/restauração e na moldura, tocando sem mudança; §4.3) |

### domain + engine (0 graves, 2 médios, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E6-1 | M | Pulso trocado e desfeito durante a contagem: `bar_meter` não acompanha `apply_at_count_in_bar` e a pendência some; o motor toca o pulso errado até a próxima edição | corrigido (pendência obrigatória com pulso diferente do que soa; `bar_meter` acompanha `apply_at_count_in_bar`; testes na política e no agendador: 1º compasso real com 6 tempos a 16 000 quadros na figura) |
| E6-2 | M | Sessão de Polirritmia num preset pontuado entra como “figuras por minuto” × 3 | corrigido (o rastreador grava a poli no pulso da figura; `HistoryEntry::max_speed` conta pulsos da referência em `SessionMode::Poly`, também nos arquivos antigos; poli comparada só com poli; doc de `TickEvent::meter`; testes) |
| E6-3 | B | Texto falado do pontuado “1 por tempo” ainda tem glifo (`unit_text.rs`) | corrigido (“Semínima pontuada (1 por tempo)”, “Colcheia pontuada (1 por tempo)”; teste de que nenhum nome completo tem glifo) |
| E6-4 | B | “♬♬♬” significa 6 notas numa unidade e 3 na outra (glifo de duas semicolcheias usado como nota simples) | corrigido (`NoteValue::single_glyph`, `None` na semicolcheia: 1 semicolcheia por tempo e 3 no /16 pontuado ficam “Semicolch.”, ♬♬♬ só = 3 pares; doc de `glyph`; testes) |
| E6-5 | B | No `TickEvent`, `meter` ao vivo e `beats_in_bar` congelado divergem dentro do segmento | corrigido (`SegmentPlan` congela o `Meter`; `begin_beat` deriva `beats_in_bar` no Compasso, só a poli difere; teste com o numerador mudando entre o tempo e a subdivisão) |
| E6-6 | B | Figuras por minuto misturam figuras diferentes (4/4 ♩=120 vs 6/8 ♩.=120 → “120 → 360”); o histórico não guarda o denominador | corrigido (`HistoryEntry::den` tolerante, ausente = 4; troca de figura divide a sessão; `SpeedUnit` e comparação só na unidade da sessão mais recente — outra figura não se compara, porque manter o número ao trocar de figura não é equivalência; coluna “Unidade” no CSV; RF-20/RF-21, §4.6.7; testes) |
| E6-7 | B | Stepper do numerador perde o pulso escolhido ao atravessar um compasso simples (12/8 ♪ → 9/8 ♩.) | corrigido (`Measure::compound_pulse` gravado e tolerante, padrão pontuado; `Meter::chosen` volta ao pulso lembrado; 12/8 ♪ → 9/8 ♪ sem salto; teste antigo ajustado; §4.6.7) |
| E6-8 | B | `no_alloc` sem troca de forma na contagem nem conversão na mesma figura | corrigido (6/8 ♩. com 2 compassos de contagem e a volta à figura chegando, valendo e desfeita na contagem; 7/8 → 9/8) |
| E6-9 | B | Testes do agendador sem `e.meter` nos compassos reais e na troca de denominador | corrigido (`e.meter` em `pulse_change_applies_on_the_next_bar`; teste da troca 4/4 → 4/8; teste de E6-1) |
| E6-10 | B | PLANO sem os campos `meter`/`beats_in_bar` do `TickEvent` | corrigido (§4.2 com os dois campos e a nota da poli; §4.5) |

### application (0 graves, 1 médio, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A6-1 | M | Dividir a sessão na troca de pulso aplica os 30 s a cada pedaço (prática contínua some do histórico) e zera o contador “Sessão” | corrigido (o rastreador retém os pedaços da execução até ela fechar; `PracticeLog::add_run` aplica os 30 s à soma; `open_since` = início do 1º pedaço; RF-20, §4.10; testes no rastreador, no serviço e no controlador) |
| A6-2 | B | Desligar o treinador com troca de pulso pendente grava o BPM do motor na unidade errada | corrigido (o espelho guarda `SoundingTempo { bpm, meter }`; ao desligar converte por `Meter::convert_bpm`; teste) |
| A6-3 | B | Histórico arredonda o BPM antes de normalizar pelo pulso (♩. = 33,33 vale 99) | corrigido (BPMs em `Bpm` com 2 casas no rastreador, na `HistoryEntry` e no `SessionMode::SpeedTrainer`; inteiros antigos leem igual; ♩. = 33,33 vale 100; CSV com “33,33”; testes) |
| A6-4 | B | PLANO §4.10 sem a troca de pulso entre os fechamentos de sessão | corrigido (§4.10 com a divisão pela troca de pulso ou de figura e a regra dos pedaços) |
| A6-5 | B | Lacunas de teste (pulso levado ao `HistoryEntry`, `sounding_bpm` com troca que não converte, A6-1, A6-2) | corrigido (de ponta a ponta no controlador, `sounding_bpm` 4/4 → 6/8, A6-1 e A6-2; cada teste novo conferido falhando com a correção desfeita) |
| A6-6 | B | Auxiliar de teste `dotted_ready` monta 6/8 na figura | corrigido (`six_eight_figure`, doc corrigida) |

### infrastructure + app (0 graves, 0 médios, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I6-1 | B | `ShowWindow` síncrono em janela de outro processo pode travar a 2ª instância (usar `ShowWindowAsync`) | corrigido (`restore`/`show` com `ShowWindowAsync`; `// SAFETY:` atualizado) |
| I6-2 | B | Fechar e reabrir logo: a 2ª ativa a janela que está fechando (o `on_exit` roda antes de destruí-la) e nada abre | corrigido (`ui::ClosingSignal` injetada pelo `main` e chamada pelo `ClosingShell::exit` antes da gravação → `ClosingNotice` troca o PID pela marca de fechando (I6-8), só se ainda é o dela; com ela a 2ª só espera o mutex; testes com dublê, com mutex/memória reais e na ui; PLANO §4.1/§4.9) |
| I6-3 | B | A 2ª instância pode trazer para a frente a mensagem de erro final da 1ª | corrigido (`main` solta a trava antes de `Ending::report`; `Search::matches` recusa a classe `#32770`) |
| I6-4 | B | Falha ao publicar o PID não deixa rastro no log | corrigido (`PidMemory::publish` devolve o erro; a trava o guarda em `publish_problem` e o `main` registra depois do `FileLogger::install`) |
| I6-5 | B | `HandOff` e `Handoff` no mesmo módulo | corrigido (o privado virou `SearchOutcome`) |
| I6-6 | B | `Win32Windows::find` sem teste com janela real | corrigido (teste com janelas reais de classe registrada: visível achada; com dono, oculta, título mais longo, caixa `#32770` e outro PID recusados; destruídas no `Drop`) |
| I6-7 | B | Depois do aviso de "fechando", a 2ª só esperava os 4 s da janela; uma gravação de encerramento mais longa (até 10 s) acabava em “O Metrônomo já está aberto” | corrigido (`HandoffWait { window: 4 s, closing: SHUTDOWN_SAVE_LIMIT + 2 s }` passado pelo `main`; o prazo do encerramento conta desde o aviso; `application` só expõe `SHUTDOWN_SAVE_LIMIT`, de onde sai o `FLUSH_LIMIT`; testes com dublê, incluindo mutex solto aos 8 s; PLANO §4.9) |
| I6-8 | B | "Nada publicado" (a publicação do PID falhou) e "1ª avisou que está fechando" eram o mesmo 0 na memória: com a 1ª viva sem PID, a 2ª esperava 12 s em vez de 4 s | corrigido (a memória guarda 0 = vazio, o PID ou a marca `u32::MAX` de fechando, lida como `Owner::{Unknown, Running, Closing}`; só `Closing` usa o prazo do encerramento; o aviso mantém o compare_exchange; testes com dublê e com memória real; PLANO §4.9) |

### ui (0 graves, 0 médios, 15 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U6-1 | B | Pontos da subdivisão acendem fora da regra do realce (contagem, troca pendente) | corrigido (`BeatGrid::shows_sounding`, regra única do realce do tempo e dos pontos; teste na contagem e com a troca pendente) |
| U6-2 | B | Compacto não segue o X5-3 (blocos do preset, “Tempo 3 de 2”) | corrigido (blocos por `sounding_meter()` ou o preset; `MiniBlocks` só acende um índice < tempos; testes no compacto e no widget) |
| U6-3 | B | Treinador: campos bloqueados sem dizer por quê (`Stepper` sem `disabled_hint`) | corrigido (`Stepper::disabled_hint` repassado aos botões só com o stepper bloqueado, não no limite da faixa; “BPM inicial” com `LOCKED_HINT`; testes) |
| U6-4 | B | Treinador: status e gráfico sem a unidade no pontuado | corrigido (`BpmFieldUnits::word` regra única do “BPM (♩.)”: status pela unidade do tick, gráfico pela do rascunho, poli sem glifo; `STATUS_WIDEST` ampliado; teste) |
| U6-5 | B | Formatação a cada quadro continua em várias telas (U5-4 incompleto) | corrigido (textos em `Keyed` por chave em todas as telas e na moldura: sessão, compasso, contexto, TAP, contagem, swing, andamento (`MarkingCaption`), status do treinador, ciclo da poli, cards da Prática, áudio, arquivos protegidos (`ReadOnlyTexts`), título do compacto; `StepperLabels` prontos; `section_title` recebe caixa alta; aviso rotulado só sob demanda do AccessKit; testes de ponteiro igual) |
| U6-6 | B | Cache por chave repetido em 5 lugares | corrigido (`widgets::Keyed` com `get`, `get_by` e `get_or`, usado por todos os caches de valor único, inclusive o `StatsCache` da Prática; testes) |
| U6-7 | B | Widgets definidos dentro de telas; `metronome.rs` grande demais; doc de `tiles.rs` | corrigido (`StatCard` em `widgets/stat_card.rs`, `title_lines` em `widgets/header.rs`, `beside_title` em `widgets/card.rs`; `screens/metronome/{mod, header, meter_card, subdivision_card, sound_card}.rs`; doc de `tiles.rs` completa) |
| U6-8 | B | Coluna SUBDIV. do setlist corta nomes sem glifo | corrigido (largura medida uma vez: o maior `symbol()` da tabela do domain e a maior proporção da poli, na fonte das células; mínimo do nome 110 px para as três colunas caberem a 1280; teste com 4/16 e 12/16 a 900 e 1280 px) |
| U6-9 | B | Texto acessível da linha do setlist termina em “, ” | corrigido (`, rotinas` só com rotina ligada; testes) |
| U6-10 | B | “Semínimas (1 por tempo)” no plural | corrigido (no domain: singular com 1 por tempo, “Semínima (1 por tempo)”, “Colcheia (1 por tempo)”; testes da ui ajustados) |
| U6-11 | B | “seus 1 itens” na confirmação de excluir setlist | corrigido (“o setlist vazio “X””, “com 1 item”, “com N itens” por `item_count`; teste) |
| U6-12 | B | Botões que alternam com nome fixo (lápis da meta, renomear) | corrigido (nome pelo estado: “Editar meta diária”/“Fechar edição da meta”, “Renomear setlist”/“Concluir renomear”; testes) |
| U6-13 | B | Chips “1”/“2” da contagem sem contexto no leitor de tela | corrigido (`Chip::accessible`: “1 compasso de contagem”, “2 compassos de contagem”, também na dica; teste) |
| U6-14 | B | `ScreenHarness` descarta o rascunho (cliques de edição invisíveis nos testes) | corrigido (`Drafts` saiu da moldura para `drafts.rs` e é usado pelo `ScreenHarness`: uma edição vira `EditPreset`/`EditSettings` nas ações do quadro; nenhum teste existente mudou; testes novos do numerador e da contagem) |
| U6-15 | B | Docs a acompanhar (PLANO 250, 502, 538, 553, 557; `widgets/mod.rs`) | corrigido (PLANO §4.1, §4.3, §4.6.3, §4.6.6, §4.6.7, §4.11, §6, RF-20/21, v1.19; `widgets/mod.rs`; README) |

## Rodada 7

Revisão das correções da rodada 6. Total: 0 graves, 0 médios, 29 baixos. Validação manual: janela pintada na abertura, chips sem glifo com o nome uma vez, Prática com a unidade nos rótulos — sem achados novos.

### domain + engine (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E7-1 | B | Histórico antigo com pulso pontuado e sem `den` lido como /4 (×3 em semínimas; `max_speed` e `unit_label` com regras diferentes) | corrigido (`StoredEntry`: `den` ausente = 4, ou 8 com o pontuado, sem problema; pontuado com `den` lento vira figura com `note_issue`; `HistoryEntry::unit` como regra única de `max_speed` e `unit_label`; teste ajustado (den 8) e teste do arquivo antigo; PLANO RF-20 e §4.9) |
| E7-2 | B | `compound_pulse` incoerente corrigido na leitura sem `note_issue` | corrigido (num composto, um `compound_pulse` lido diferente do pulso conta `note_issue`; teste com `issues == 1` e o coerente com 0) |
| E7-3 | B | Visibilidade: `Measure::compound_pulse`, `Meter::tempo_factor_to` (e checagem repetida) | corrigido (`Measure::compound_pulse` `pub(crate)`; `tempo_factor_to` privado, só o fator, chamado por `convert_bpm` depois de `converts_tempo_to`; teste do fator com outra figura passou a `convert_bpm`) |
| E7-4 | B | `UnitTexts::subdivision` e `BeatUnit::fit` com regras divergentes para subdivisão inválida | corrigido (`UnitTexts` guarda a unidade e `subdivision` usa `unit.fit(sub)`; `BeatUnit::subdivision_text` só delega; teste direto na tabela) |
| E7-5 | B | Docs: PLANO §4.5 “Plano do segmento” sem a fórmula; comentário do `no_alloc` com duração errada | corrigido (§4.5 com a fórmula `meter` e a forma da poli no plano e no tick; comentário: 1º compasso de contagem 2 ♩. = 200 (0,6 s), 2º com 6 ♪ = 400 (0,9 s, até i ≈ 163)) |

### application (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A7-1 | B | Pedaço de duração zero entra no histórico e passa a ditar a unidade do exercício | corrigido (`PracticeTracker::close` descarta pedaços com menos de 1 s, `MIN_PIECE`; teste do Stop antes do tick da troca) |
| A7-2 | B | Os 30 s da execução somam segundos já truncados de cada pedaço | corrigido (`ClosedRun::entries`: `⌊fim − início₀⌋ − ⌊início − início₀⌋`, soma = duração truncada da execução; teste 15,8 s + 14,7 s registrado) |
| A7-3 | B | Modo da sessão congelado no Play (ligar/desligar treinador ou gap tocando grava o modo errado) | corrigido (`AppController::dispatch` compara `PlannedMode::of` antes e depois na mesma geração e chama `PracticeService::mode_changed`: o pedaço fecha no instante e outro abre com o modo novo na mesma execução; o modo de cada pedaço sai do plano (`PlannedMode::in_meter`); testes no rastreador e no controlador: treinador desligado → 2º pedaço `Free`; PLANO §4.10) |
| A7-4 | B | Execução dividida conta como várias sessões nas estatísticas | corrigido (`HistoryEntry::run` tolerante, omitido sem marca, dado por `PracticeLog::add_run` aos pedaços de uma execução; `PracticeLog::sessions` numera as sessões e é a regra de `totals` (no período do 1º pedaço) e da coluna “Sessão” acrescentada ao fim do CSV; a ui não muda; RF-20/RF-21, §4.10; testes no domain, no serviço, no controlador e no CSV) |
| A7-5 | B | Doc de `SHUTDOWN_SAVE_LIMIT` absorveu a de `PersistenceCoordinator`; `lib.rs` sem a constante | corrigido (doc própria da constante; “Coordena o que, quando e como gravar.” sobre o `PersistenceCoordinator`; `lib.rs` cita `SHUTDOWN_SAVE_LIMIT`) |
| A7-6 | B | Lacunas de teste da execução dividida | corrigido (geração nova, `Stopped` e `Finished` fechando a execução dividida num só `ClosedRun`; ida e volta ♩. → ♪ → ♩. e ♪ = 100 → ♩. → ♪ = 100 em 3 pedaços sem deriva; testes de A7-1…A7-4; cada teste novo conferido falhando com a correção desfeita) |

### infrastructure + app (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I7-1 | B | `.bak` lido sem novas tentativas e `.bak` que não abre tratado como ausente (pode sobrescrever a única cópia boa) | corrigido (`load_backup` lê o `.bak` com `read_with_retries`; `NotFound` segue como antes, outro erro → `mark_unreadable`, a mesma regra do principal: aviso no log, `missing = false`, protegido como `Unreadable`; testes: principal ilegível e principal ausente com o `.bak` preso — protegido, `.bak` igual depois de duas gravações — e `.bak` preso 150 ms recuperado; PLANO §4.9) |
| I7-2 | B | Prazo da janela na 2ª instância contado desde o início da espera, não desde a saída do `Closing` | corrigido (`Deadline`: um prazo por vez, recomeçado na 1ª rodada, no aviso, na saída do `Closing` ou com outro PID; teste com `FakePrimary::took_over`: aviso na rodada 10, `Running(9)` na 60, janela achada 5 procuras depois; docs de `hand_off` e `HandoffWait::window`, PLANO §4.9) |
| I7-3 | B | Log das mensagens finais escrito depois de soltar a trava | corrigido (`Ending::log(&self)` antes do `drop(lock)` e `Ending::show(self, crash_log) -> ExitCode` depois; docs e PLANO §4.1/§4.9) |
| I7-4 | B | Sem teste da falha de publicação do PID | corrigido (teste com nome inválido `…\a\b`: `PidMemory::publish` falha, `InstanceLock` com esse `Names::memory` guarda o texto em `publish_problem`, sem memória, e o `closing_notice().announce()` não grava nada) |
| I7-5 | B | `MutexRole`, `mutex_role`, `bring_to_front_with` com visibilidade maior que o uso | corrigido (`MutexRole`, `mutex_role` e `bring_to_front_with` privados no `win32`; `acquire_named` continua `pub(super)`) |
| I7-6 | B | PLANO §6 sem os testes das rodadas 6/7; linha do CSV incompleta | corrigido (PLANO §6: linha “Rodada 6/7” com os testes da instância única e os de I7-1, I7-2, I7-4; CSV com “Unidade” e BPM com 2 casas) |

### ui (0 graves, 0 médios, 12 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U7-1 | B | Plurais fixos/errados (“1 compasso(s)”, “1 degrau(s)”, “1 sessões”, “1 tocados”) | corrigido (`widgets::Noun` como regra única: contagem inicial, resumo e status do treinador (`STATUS_WIDEST` com “compassos”), sessões, dias, rotinas, itens, arquivos protegidos, gap, tempos dos blocos/círculo, anéis e grade da poli; “Mono” com 1 canal; testes com 1 e 2) |
| U7-2 | B | Cache da latência com chave fina demais (refaz a cada quadro tocando) | corrigido (`LatencyKey`: décimos de ms, período, taxa e canais; vírgula decimal; teste 12,31/12,34 → mesmo ponteiro, 12,4 → texto novo) |
| U7-3 | B | Polirritmia desenha a proporção do rascunho enquanto a antiga ainda soa | corrigido (`ScreenContext::sounding_poly`/`shown_poly`; anéis, ponteiro, grade, ciclo e blocos do compacto pela forma que soa via `PolyShapeTexts`; testes com `ViewTweak`: 3:2 soando com 4:3 no rascunho, nenhum pulso fora da faixa aceso, parado o rascunho) |
| U7-4 | B | “Contagem…” no card dos tempos acende com a poli tocando | corrigido (`playing_in(PlaybackMode::Meter) && visual.count_in`; teste com a poli na contagem) |
| U7-5 | B | Stepper dos minutos do timer desabilitado sem explicação | corrigido (sem `.enabled`; teste: “Aumentar minutos do timer” habilitado e editando com o timer desligado) |
| U7-6 | B | Contagem regressiva do timer arredonda para baixo | corrigido (`div_ceil(1000)` dos ms; teste 299,2 s → “05:00”, 0,4 s → “00:01”) |
| U7-7 | B | Nomes acessíveis sem contexto nos steppers do treinador | corrigido (`StepperLabels::captioned`: “A cada” → “compassos por degrau”, “Incremento” → “incremento de BPM por degrau”; timer “minutos do timer”; teste dos nomes e dos rótulos visíveis) |
| U7-8 | B | Pílulas do padrão lidas pela sílaba (“Posição &”) | corrigido (`PillTexts` em cache por subdivisão: “Posição 2 de 4” e a sílaba como descrição, sem descrição quando a sílaba é o número; teste no /16 e na septina) |
| U7-9 | B | Formatação por quadro restante (escala de andamentos, `ratio_label`, números) contra a regra declarada | corrigido (`TempoScale` em cache pela largura e escala de pixels; proporção e nomes da poli em `PolyShapeTexts`; regra reescrita em `cache.rs`, `metronome/mod.rs` e PLANO §4.1/§4.11: nenhum texto composto por quadro; exceções o número simples do painter e o nome do closure do `widget_info`) |
| U7-10 | B | `poly.rs` repete `Bpm::beat_seconds` | corrigido (`bpm.beat_seconds() * f64::from(beats)`) |
| U7-11 | B | Doc trocada em `setlists.rs` (`panels`/`item_columns`) | corrigido (doc de `panels` sobre a função) |
| U7-12 | B | Plurais fixos fora da ui (“setlist(s)”, “item(ns)”, “ignorado(s)”, “valor(es) corrigido(s)”, “arquivo(s) copiado(s)”, “estalo(s)”, “a cada 1 compassos”) | corrigido (`Noun` levado para o domain (`domain::Noun`, reexportado em `widgets`; a ui usa o do domain, sem cópia) e usado no resumo da importação, no aviso de valores corrigidos da leitura, no resumo do treinador, na cópia de segurança, no log de xruns e no exportador falso; testes com 1 e 2) |

## Rodada 8

Revisão das correções da rodada 7. Total: 0 graves, 0 médios, 27 baixos. Validação manual (Prática, Treinador, Polirritmia, abertura): sem achados novos.

### domain + engine (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E8-1 | B | Resumo da importação: “1 setlist e 0 itens importado.” (particípio de dois substantivos fica no plural) | corrigido (`ImportReport::summary` cita só as contagens diferentes de zero e o particípio concorda com o citado: um substantivo → o número dele, os dois coordenados → plural (`Noun::plural`), nada → “Nenhum setlist importado.”; testes (1,0), (2,0), (0,1), (1,1), (2,2), (0,0) e com ignorados; PLANO §4.9) |
| E8-2 | B | `PracticeLog::evolution` ainda faz um ponto por pedaço, não por sessão | corrigido (`comparable` passa por `sessions()`; `evolution` agrupa por sessão com o maior `max_speed` dos pedaços na unidade; doc e PLANO §4.10; teste: execução de 3 pedaços → 1 ponto) |
| E8-3 | B | Na contagem da poli, `poly` (ao vivo) e `beats_in_bar` (congelado) do mesmo tick divergem; docs não cobrem a contagem | corrigido (o agendador congela a `PolyShape` no início de cada compasso de contagem (`count_in_poly`, no lugar de `count_in_beats`); `SegmentContext::count_in_poly` e `SegmentPlan::begin_poly_count_in`; tempos pela regra única `EngineConfig::poly_count_in_beats` (pulsos da referência, ou 4 com `PolySpan::Beat`); docs de `TickEvent::poly`/`beats_in_bar`, `SegmentPlan::poly`/`beats_in_bar` e PLANO §4.2/§4.5/§4.6.2; teste com Bar e Beat; no_alloc verde) |
| E8-4 | B | Regra “pontuado só em figura rápida” escrita em `From<StoredEntry>` e em `BeatUnit::from_parts` | corrigido (a leitura usa `BeatUnit::from_parts(Figure::of(den), pulse).pulse()` (`BeatUnit::pulse` `pub(crate)`) e conta a correção quando o pulso muda) |
| E8-5 | B | Sem teste de `add_run` num log relido (marcas continuam do maior valor) | corrigido (teste: log relido com as marcas 1 e 2 e uma sessão inteira → `add_run` de 2 pedaços recebe 3; `sessions()` 1,1,2,2,3,4,4 e 4 sessões no total) |
| E8-6 | B | PLANO §4.1 sem `PolyShape`, `SpeedUnit`, `Totals` | corrigido (`PolyShape` em poly.rs; `SpeedUnit` e `Totals` em practice.rs) |

### application (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A8-1 | B | Descarte de pedaço < 1 s tira o tempo da soma (30,4 s contínuos podem sumir) | corrigido (`PracticeTracker::absorb_short`: o anterior vai até o fim do descartado, ou o seguinte recua até o início dele; pedaços contíguos; testes 29,6 s + 0,8 s → 1 entrada de 30 s e o descartado no início; o de A7-1 continua; PLANO §4.10) |
| A8-2 | B | “Registrar sessões” trocado tocando com efeito incoerente (grava tempo desligado; contador corre sem gravar) | corrigido (`set_enabled(false)` → `PracticeTracker::discard` (pedaços retidos, aberto e plano; contador zera); ligar vale na próxima geração; `collect` sem o filtro (só há execuções fechadas com a opção ligada); PLANO §4.10; testes no serviço e no controlador: desligar, religar, Stop → nada; próximo Play grava) |
| A8-3 | B | `SoundingTempo::in_meter` com `Bpm::new` (ruído f32) em vez de `with_file_precision` | corrigido (`Bpm::with_file_precision` antes de `convert_bpm`; teste do treinador desligado com rampa de mais de 2 casas (alvo 201: 122,16964 → 122,17) e teste direto de `in_meter` com 33,33 f32) |
| A8-4 | B | `ClosedSession`, `ClosedRun`, `PracticeTracker`, `SaveScheduler` com visibilidade maior que o uso | corrigido (os quatro privados; `ClosedRun::pieces`, `take_closed` e `open_since` privados) |
| A8-5 | B | PLANO §4.10 e doc de `begin_generation`: “troca de modo” ambíguo; falta “outra proporção da poli” | corrigido (“modo de reprodução (Compasso ↔ Polirritmia)” no PLANO §4.10 e em `begin_generation`; “outra proporção da poli” na troca do modo tocando do §4.10, em `mode_changed`, no `PracticeTracker` e no `ClosedRun`) |
| A8-6 | B | Exportações (CSV/setlist) sem teste no controlador; `FakeExporter` conta pedaços como sessões | corrigido (`FakeExporter` pelo maior número de `log.sessions()`; testes: `ExportCsv` → `SaveCsv{historico-2026-11-21.csv}`, `WriteBytes{Csv}` no caminho escolhido com “2 sessões” (execução dividida + inteira) e “Histórico exportado em CSV.”; setlist apagado antes da resposta → “Setlist não encontrado.” sem gravação; falha → “Falha ao gravar o arquivo: disco cheio”) |

### infrastructure + app (0 graves, 0 médios, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I8-1 | B | Controlador que não chegou à janela: pânico sem aviso de “fechando”; `NoWindow` sem `shutdown` | corrigido (`WindowParts` no `main`: `take` entrega à janela e `abandon` faz o aviso de “fechando” e o `shutdown` se a janela não recebeu o controlador; um ponto só, depois de `open_window`, cobre o pânico antes da janela, o `NoWindow` sem criação e o fim do laço; trait `Shutdown` para o dublê; testes: aviso antes da gravação, uma vez só, nada depois de entregue; RNF-12, §4.1, §4.9) |
| I8-2 | B | `contains("timeout")` em `stream_callback.rs` contradiz o comentário e o PLANO (classifica outros HRESULT como host indisponível) | corrigido (sem `contains("timeout")`: só o código decide, conferido no `From<windows::core::Error>` do cpal 0.18.2; teste com `ERROR_SEM_TIMEOUT` (“semaphore timeout… -2147024775”) → `Lost(Other)`; a frase inglesa saiu, fica o texto real de `from_raw_os_error`) |
| I8-3 | B | Limite 16 da voz repetido como literal (`MAX_BEATS`) | corrigido (`clamp(1, PT_WORDS.len())` e `const` que exige `PT_WORDS.len() >= TimeSignature::MAX_BEATS` e `EN_WORDS.len() == PT_WORDS.len()`) |
| I8-4 | B | `with_slot` dá acesso livre a uma vista que pode ser só de leitura | corrigido (`SlotView` com o unmap no `Drop`; `load_slot` por vista `FILE_MAP_READ`, só `load(Acquire)`, e `update_slot` por vista `FILE_MAP_WRITE`, cada um com a sua SAFETY) |
| I8-5 | B | Com a 1ª elevada (`mutex: None`), a 2ª nunca percebe que ela fechou | corrigido (`MutexFactory`/`Win32Mutexes`, também no `acquire_named`; sem handle, cada espera tenta o `CreateMutexW` de novo: `Owner` por `mutex_role` guarda o handle e devolve `Released`, senão fecha e dorme; teste com a criação negada 3 vezes e depois real: segue como primária e publica o PID; PLANO §4.9) |
| I8-6 | B | Visibilidade maior que o uso (`MonotonicClock`, `with_parts`, `StreamBackend`, `spawn_with`, `with_spot`, `on_error`) | corrigido (os seis privados; só usados no próprio módulo e nos testes filhos) |
| I8-7 | B | Sem teste do principal preso com `.bak` bom (`from_backup` + `Unreadable`) | corrigido (teste: principal válido preso e `.bak` bom → valor do `.bak`, `from_backup && !missing`, `Unreadable`; depois de `save_twice` nada enviado e os dois arquivos iguais; conferido falhando sem o `load_backup` e sem o `mark_unreadable` no ramo (trocar a ordem não muda o resultado)) |
| I8-8 | B | PLANO §3 sem `Win32_Graphics_Gdi` (só testes) | corrigido (PLANO §3: “e, só nos testes, `Win32_Graphics_Gdi`”, para as janelas reais da busca) |

### ui (0 graves, 0 médios, 7 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U8-1 | B | As quatro ComboBox sem nome acessível | corrigido (timbre, dispositivo e destino apontam para o rótulo ao lado (`labelled_by`; `caption`, `caption_sized` e `caption_hinted` devolvem a `Response`); timbre de cada camada com nome próprio “Timbre da Camada A/B” (`hover::name`); `testkit::combo_names`; testes nas três telas e no diálogo) |
| U8-2 | B | Polirritmia: Volume e registro das duas camadas com o mesmo nome acessível | corrigido (`LayerNames` montados uma vez por camada: título, stepper, “Timbre/Volume da Camada A”, “Registro agudo da Camada B” via `Chip::accessible`; `volume_row(caption, name)`; teste dos nomes nas duas camadas) |
| U8-3 | B | “Voz (indisponível)” sem motivo quando a saída de áudio não está aberta | corrigido (`VoiceStatus` (disponível, falha da síntese, sem saída, preparando), regra única da dica do rótulo e do sufixo da lista; sem saída: “A contagem falada fica disponível quando a saída de áudio abrir.”; `ViewTweak::audio_phase`; teste com voz sintetizada em `Opening`, `Retrying` e `Failed` e a dica sumindo com a saída aberta) |
| U8-4 | B | TAP bloqueado sem dizer por quê | corrigido (`TileButton::disabled_hint` via `hover_hint`; TAP com `BpmNudges::LOCKED_HINT`; teste: bloqueado com a descrição, parado sem) |
| U8-5 | B | Dica da tabela sugere que ↑↓ do teclado reordenam (são ±1 BPM) | corrigido (“Arraste (ou botões ↑ ↓) para reordenar · duplo clique carrega no metrônomo” (`ITEMS_HINT`, ≈ 403 de 421 px; a sugestão com “use os botões ↑ ↓ da linha” quebrava em 2 linhas); teste: uma linha a 1024, 1280 e 1920 px) |
| U8-6 | B | Polirritmia: “BPM do ciclo” e “tempos por compasso” no compacto são termos errados | corrigido (`BlockTerms`: na poli “Pulso k de N” e “N pulsos da camada B por ciclo”, também com o ciclo de 1 tempo (os blocos seguem os pulsos da camada de “BPM segue”); título “BPM (CAMADA B)” / “BPM (CICLO DE 1 TEMPO)” por `BpmSpan`, a mesma regra da linha do ciclo; `charts::layer_name`; PLANO §4.6.6; testes do compacto (Bar e Beat) e do título) |
| U8-7 | B | Testes de “não rola a 1280×860” sem treinador tocando, poli com ciclo de 1 tempo e MMC grande | corrigido (testes com uma linha de folga a 100/125/150%: Metrônomo com o treinador tocando e os três indicadores; Polirritmia com o treinador, com o ciclo de 1 tempo e com 15:16; o círculo com o treinador ficava com 3 px: a dica do bloqueio passou para a linha da escala de andamentos sob o slider bloqueado (agora 26 px); a poli fica com ≥ 31 px; PLANO §4.11/D25) |

## Rodada 9

Revisão das correções da rodada 8. Total: 0 graves, 0 médios, 26 baixos. Validação manual (Polirritmia, Presets e setlists, abertura): sem achados novos.

### domain + engine (0 graves, 0 médios, 2 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E9-1 | B | PLANO §6 sem os testes da rodada 8 de domain/engine; “Sem alocação” dizia só `Engine::process` | corrigido (linhas “Rodada 8” no Engine e no Domain; `Engine::apply` e `Engine::process`) |
| E9-2 | B | Doc de `PolyShape` não cobria o congelamento na contagem da poli | corrigido (doc cita o início de cada compasso de contagem) |

### application (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A9-1 | B | A execução pode terminar depois do Stop (pedaço fechado no `tick.at` futuro) | corrigido (`close` limita `started`/`ended` de cada pedaço ao instante do fechamento antes do `absorb_short` (`ClosedSession::until`); teste: Stop em 29,9 s com a virada em 30,0 s → nada gravado; o do A7-1 confere `ended == Stop`; PLANO §4.10) |
| A9-2 | B | Absorver pedaço curto deixa dois pedaços vizinhos iguais (duas linhas “Livre” da mesma sessão) | corrigido (`PracticeTracker::merge_alike` depois do descarte: mesma `meter.unit()` e mesmo modo → um pedaço, com o `ended`, a fórmula e o `bpm_end` do segundo e o maior `bpm_max`; teste Livre 20 s + Gap 0,6 s + Livre 20 s → 1 entrada de 40 s; o teste do pedaço curto no início passou a terminar em outra unidade; PLANO §4.10) |
| A9-3 | B | Sem teste da exportação bem-sucedida de setlist | corrigido (teste no controlador: “Rotina: dia 1” → `SaveJson{Rotina- dia 1.json}`, `WriteBytes{Export}` no caminho escolhido com os bytes de `export_json(id)` e “Setlist exportado.”) |
| A9-4 | B | Sem teste da troca de proporção da poli tocando | corrigido (testes no rastreador: 3:2 → 4:3 com o preset em 6/8 pontuado divide (Poly{3,2}, Poly{4,3}, mesma marca, 1 sessão) e só a fórmula do preset (9/8) não divide; no controlador, a mesma troca por `EditPreset` tocando) |
| A9-5 | B | Docs: `follow_session_mode` e RF-20 sem “outro gap”/“outra proporção da poli”; `stop_requested` sem `PlaybackAborted` | corrigido (“outro gap, outra proporção da poli” em `follow_session_mode` e no RF-20; docs de `PracticeTracker::stop_requested` e `PracticeService::stop_requested` com o fim do timer e a parada sem pedido (`PlaybackAborted`)) |
| A9-6 | B | Doc de `LoadOutcome::corrupted` e aviso do `Startup` falam só do principal, mas desde I9-2 o ilegível pode ser o `.bak` | corrigido (doc de `corrupted` cobre o `.bak` ilegível com o principal ausente; campo `LoadOutcome::corrupted_backup` (a infra o marca nesse caso); o `Startup` avisa “A cópia .bak de settings.json estava ilegível (guardada como .corrompido); foram usados os valores padrão.”; testes no `Startup` e na infra; PLANO §4.9) |

### infrastructure + app (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I9-1 | B | Watchdog só consultado quando algo acorda a UI (pré-escuta parada: até 30 s sem aviso) | corrigido (`StreamWatchdog::next_check`: armado sem callback novo + 3 s, senão último avanço + 1,5 s, `None` inativo; `stalled` pela mesma regra (prazo chegou = travado, sem laço no instante exato); `CpalAudioPort::next_deadline` = o mais cedo (`earliest`) dos prazos dos pedidos e do watchdog com o stream aberto e `Ok`; testes no watchdog e no port com `FakeClock` (confirmação + 3 s, pausado/perdido → `None`); PLANO §4.3/§4.4) |
| I9-2 | B | Principal ausente com `.bak` ilegível vira primeira execução e o `.bak` é destruído sem cópia | corrigido (`load_backup` devolve `BackupRead`; `.bak` ilegível guardado por `preserve` (`….bak.corrompido-…`), sem cópia → `Unreadable`; principal ausente + `.bak` ilegível → `corrupted`, sem `missing`; no `Startup`, `setlists.json` assim segue a regra do A4-1 (ilegível guardado sem `.bak` válido = exemplo, dados no `.corrompido`); teste com `save_twice`; PLANO §4.9) |
| I9-3 | B | Pânico em `build_controller` (fora do `catch_unwind`) fecha sem mensagem; pânico entre `take()` e o `ClosingShell` sem aviso nem gravação | corrigido (`run_window` cria o controlador dentro de um `catch_unwind` → `Ending::Crashed` (log → `drop(lock)` → mensagem); `MetronomeApp::new` põe o controlador no `ClosingShell` antes de tudo (`Shell::unprimed`, depois fontes e `Shell::prime`); doc de `Ending::Crashed`, comentário do `abandon` e log ajustados; teste do pânico no `build`) |
| I9-4 | B | Sem testes da política de renderizador e da ligação do `abandon` | corrigido (traits `WindowRunner` (`NativeWindow` real) e `WindowApp` (controlador → app); `run_window`/`open_window` genéricos; testes com `ScriptedWindow` e `WindowParts<FakeController>`: `NoGlutinConfigs` + `Ok` no wgpu → uma entrega; pânico antes do criador → `Crashed` e `["avisou", "gravou"]`; GL depois de criado → `NoWindow` sem 2ª tentativa; não-GL e GL+wgpu → `NoWindow` com o encerramento; pânico no `build`; `is_gl_setup_error`; `glutin` só em dev-dependencies) |
| I9-5 | B | PLANO §6 sem testes da rodada 8 (infra/app); §4.1 sem `Handoff`, `HandoffWait`, `MutexFactory`, `PidMemory`, `SlotView`, `Shutdown` | corrigido (§6 Infrastructure: linhas “Rodada 8” e “Rodada 9” com os testes; §4.1: `single_instance.rs` com `Handoff`, `HandoffWait`, `MutexFactory`/`Win32Mutexes`, `PidMemory`, `SlotView`; `main.rs` com `Shutdown`, `WindowApp` e `WindowRunner`/`NativeWindow`; ui com a ordem do `ClosingShell`) |

### ui (0 graves, 0 médios, 13 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U9-1 | B | Campos de texto sem nome acessível | corrigido (`TextField::labelled_by`/`name` via `hover::name`: “Nome”, “Novo setlist” e “ANOTAÇÕES” pelo rótulo (`section_title` devolve a `Response`); “Buscar exercício ou música”, “Novo nome do setlist”, “Nome do item” próprios; `testkit::unnamed_controls` e teste de nenhum controle sem nome em cada tela, no “Salvar preset” e com o renomear e o item abertos) |
| U9-2 | B | Volumes do Metrônomo sem “volume” no nome falado | corrigido (“Volume geral”, “Volume do acento”, “Volume do tempo”, “Volume da subdivisão”, rótulos visíveis curtos; teste) |
| U9-3 | B | Chips de rótulo curto sem contexto (Modo, Ao terminar, BPM segue, Ciclo dura); “BPM segue” desabilitado sem dica | corrigido (`Chip::accessible`: “Modo: degraus”, “Ao terminar: parar” (montados uma vez dos rótulos do domain), “BPM segue a camada B”, “Ciclo de 1 tempo”; `Chip::disabled_hint` com a dica do ciclo de 1 tempo; testes dos nomes e da descrição) |
| U9-4 | B | Botões que alternam (sempre no topo, contagem inicial) dizem o estado, não a ação, e não expõem o estado | corrigido (`Button::toggled` e `TileButton::toggled` → `WidgetInfo::selected(Role::Button, …)`: “Sempre no topo” e “Contagem inicial” de nome fixo, o subtítulo do ladrilho como descrição; regra do PLANO §4.11 separa abrir/fechar edição (U6-12) de ligar/desligar opção; testes) |
| U9-5 | B | Esc confirma a renomeação em vez de cancelar | corrigido (regra única `FieldExit` (Esc → `Cancel`, perda de foco sem Esc → `Confirm`) e `EditBuffer::revert`: renomear setlist, nome do item e anotações descartam no Esc sem enviar; a meta diária é stepper (sem envio no `lost_focus`); testes headless do Esc e do Enter) |
| U9-6 | B | `Slider` próprio sem faixa, passo e ações no AccessKit | corrigido (mín./máx./passo e ações `SetValue`/`Increment`/`Decrement` (as de andar só com espaço, nenhuma desabilitado), atendidas em `requested` como as setas; faixa e passo no SpinButton do `Stepper`; teste do nó com `Increment` e `SetValue` injetados) |
| U9-7 | B | Com o treinador tocando, o slider bloqueado mostra o BPM inicial | corrigido (bloqueado, o slider usa `ctx.shown_bpm()`; teste com `ViewTweak`) |
| U9-8 | B | Fração do compasso do gráfico do treinador recalculada na ui (diverge do motor) | corrigido (regra única `TrainerPos::at(mode, bar, beat, bar_beats)` + `TrainerPos::bars` no domain, usada pelo agendador; o tick leva os tempos em que a rampa avaliou (`TickEvent::trainer_beats`) e `VisualState::trainer_pos(mode)` dá a posição; a ui só chama `trainer_pos(...).bars()`; testes no domain, no agendador (4 → 5 no meio do compasso: 3/4) e no `VisualClock`; no_alloc verde; PLANO §4.5) |
| U9-9 | B | “(pontuado)” do histórico sem a regra única `HistoryEntry::unit()` | corrigido (`e.unit().is_some_and(BeatUnit::is_dotted)`; teste: 6/8 pontuado marca, 4/4 com pulso pontuado e poli não) |
| U9-10 | B | “compasso N” do gráfico montado a cada quadro | corrigido (`PlanView::last_bar` (`TrainerChart::last_bar_label`) na chave do plano e `TrainerChart` recebe o `&str`; teste do cache) |
| U9-11 | B | Dependência circular `widgets/beat.rs` ↔ `widgets/charts.rs` | corrigido (`glow` e `flash_at` no módulo neutro `widgets::animation` (com o teste); `charts` e `chrome` não dependem mais de `beat`) |
| U9-12 | B | Teste “nenhuma tela rola” só a 100% | corrigido (o teste roda as seis telas a 100/125/150%, com e sem voz, e a tela Treinador com o treinador tocando; nenhuma rola, sem mudança de layout; PLANO §4.11) |
| U9-13 | B | README (níveis de acento, “Recomeçar”) e PLANO RF-13 (“rotina(s)”) desatualizados | corrigido (README: Acento, Normal, Fraco, Mudo e “Manter, Parar, Recomeçar”; RF-13: “1 rotina ligada”/“3 rotinas ligadas”; PLANO §4.1, §4.11, §6 e v1.25 com U9-1/3/4/6) |

## Rodada 10

Revisão das correções da rodada 9. Total: 0 graves, 1 médio, 26 baixos. Validação manual (Presets e setlists, Esc no renomear descarta o texto, abertura): sem achados novos.

### domain + engine (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E10-1 | B | Duração estimada do treinador errada na poli (usa os tempos da fórmula, não os do ciclo); falta a regra “tempos por compasso do treinador” por modo | corrigido (regra única `Preset::trainer_bar_beats` (Compasso: tempos do compasso; poli: `PolySettings::cycle_beats`) e `Preset::trainer_estimated_seconds`; teste no domain: 4/4, 6/8 pontuado, poli 3:2 ref. B/A e ciclo de 1 tempo; a ui passa a usá-los); parte ui corrigida (o resumo do treinador usa `Preset::trainer_estimated_seconds` e diz a proporção na poli (“≈ 00:40 em 3:2”); a chave do `PlanView` tem o modo e a forma da poli (`PlanBasis`); teste: poli 3:2 ref. B com a metade da duração do 4/4, “em 3:2”, e a chave mudando com o modo e a proporção) |
| E10-2 | B | Nenhum teste do agendador com o treinador na polirritmia | corrigido (testes do agendador na poli 3:2: rampa 80 → 90 +3 com o ciclo inteiro num BPM (80, 82,5…), duração de 2 tempos e `TrainerPos::at(Poly, …)` dando o BPM do tick; Degraus com Parar terminando na virada do ciclo; cenário de poli com treinador no no_alloc) |
| E10-3 | B | Contrato de `TickEvent::trainer_beats`/`TrainerPos::at` não cobre a contagem nem a poli; `VisualState::trainer_pos` deveria ser `None` na contagem | corrigido (contrato “fora da contagem; na poli a fração é 0” em `TrainerPos::at`, `TickEvent::trainer_beats` e `Scheduler::decide_tempo`; `VisualState::trainer_pos` → `Option<TrainerPos>`, `None` na contagem; teste no `VisualClock`; ui sem o filtro da contagem) |
| E10-4 | B | PLANO §4.6.3 com a fórmula da rampa sem o limite do último tempo | corrigido (§4.6.3 com `min(tempo, tempos − 1)/tempos` pela `TrainerPos::at`) |
| E10-5 | B | PLANO §4.2 sem `trainer_beats`; §4.1 sem `TrainerPos`, `TempoDecision` | corrigido (§4.2 com `trainer_beats`; §4.1 `training.rs` com `TrainerPos` e `TempoDecision`) |

### application (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A10-1 | B | Aviso do `Startup` ainda atribui ao principal problemas do `.bak` (A9-6 incompleta) | corrigido (`LoadOutcome` por arquivo: `preserved` do principal ilegível, `backup: Option<BackupIssue { Illegible { preserved }, Unreadable }>` no lugar de `corrupted_backup`, `missing` só do principal, `primary_unreadable` derivado; aviso montado disso (`read_problem`); testes no `Startup` dos três cenários, do principal preso e do `.bak` ilegível sem o principal; a infra preenche os campos novos; PLANO §4.9) |
| A10-2 | B | Item carregado muda tocando (salvar como novo, sair do setlist) sem fechar a sessão: a prática vai para o item errado | corrigido (`AppController::follow_session` compara o item carregado (`PlayingSession`) antes e depois da ação: mudou tocando na mesma geração → `PracticeService::begin_generation` com o plano novo; testes: salvar como novo → “Livre” e o item; sair do setlist → o item e “Livre”; PLANO §4.10) |
| A10-3 | B | Doc de `absorb_short` contradiz o comportamento e o teste do A9-2 | corrigido (doc de `absorb_short`: os BPMs do descartado não entram no anterior, e o pedaço seguinte aberto por `mode_changed` começa do último BPM dele; comentário do teste do A9-2; PLANO §4.10) |
| A10-4 | B | Lista de mudanças de modo incompleta nas docs do rastreador | corrigido (a mesma lista nas docs do `PracticeTracker` e de `mode_changed`: ligar ou desligar o treinador ou o gap, outro alvo, outro gap, outra proporção da poli) |
| A10-5 | B | PLANO §6 sem o teste do `Startup` do A9-6 | corrigido (§6 Application: `an_illegible_backup_is_reported_as_the_backup` na Rodada 9 e a linha Rodada 10 com os testes de A10-1/A10-2/E10-3; Domain e Engine com a Rodada 10) |

### infrastructure + app (0 graves, 0 médios, 9 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I10-1 | B | `WindowParts::abandon` sem contenção de pânico (sai sem mensagem) | corrigido (`run_window` chama `parts.abandon()` dentro de `catch_unwind` → `Ending::Crashed` no pânico, com a mensagem; doc de `Ending::Crashed`; teste com `FakeController::panicking` + `Refuse(AppCreation)` → `Crashed` e só “avisou”; PLANO §4.9 e §6) |
| I10-2 | B | Pânico contido no `SetActive(true)` deixa o watchdog desarmado (toca mudo sem aviso) | corrigido (`CtlRequest::on_panic` → `PanicReply`: pânico contido no `SetActive(true)` com stream aberto responde `Activated` (o watchdog arma e dá `Stalled` em 3 s sem callback); sem stream, pausar e fechar seguem sem resposta; teste `panic_while_playing_an_open_stream_still_confirms_it`; PLANO §4.4) |
| I10-3 | B | Dependência circular `file_io` ↔ `file_jobs` | corrigido (execução dos trabalhos do usuário (`JobKind`, `run_app_job`, `read_limited`, `write_backup`) no módulo neutro `user_jobs.rs`, com os testes; `file_jobs` → `file_io` → `user_jobs` → `atomic_write`, sem ciclo; PLANO §4.1) |
| I10-4 | B | Regra de aceitar um arquivo lido repetida para o principal e o `.bak` | corrigido (`Parsed::adopt(self, &mut LoadOutcome<T>) -> bool`: valor, correções e versão mais nova protegida, usado pelo principal (que só confia no `true`) e pelo `.bak`; com o `LoadOutcome` do A10-1, `load` marca `missing`/`corrupted`/`preserved` só do principal e `load_backup` marca `from_backup`/`backup` (`BackupIssue::Unreadable`, `Illegible { preserved }`), sem o `BackupRead`; testes da infra nos campos novos; PLANO §4.1) |
| I10-5 | B | `crash.log` cresce sem limite | corrigido (regra única `RotatingFile` (`rotating_file.rs`, teto `ROTATE_BYTES` de 1 MB, `rotated_path`), tirada do `FileLogger` e usada pelo `CrashRecorder` (sob `Mutex`): `crash.log` gira para `crash.log.1`; teste com teto de 300 bytes; PLANO RNF-12, §4.1, §6) |
| I10-6 | B | Comentário impreciso da pasta de dados reserva (`paths.rs`) | corrigido (`fallback_dir`: `Metronomo` dentro de `current_dir()`, absoluto; relativo só se a pasta atual não puder ser lida; doc ajustada; teste; PLANO RNF-12, §4.1) |
| I10-7 | B | Sem teste de “principal e `.bak` ilegíveis” | corrigido (teste `an_illegible_primary_and_bak_are_both_preserved`: `corrupted` e `preserved`, `backup == Some(Illegible { preserved: true })`, sem `from_backup`, `read_only == None`, valor padrão, um `settings.json.corrompido-*` e um `settings.json.bak.corrompido-*`, intactos depois de `save_twice`; PLANO §6) |
| I10-8 | B | `ScriptedWindow` sem pânico depois de criado o app | corrigido (`Step::CreateThenPanic` no `ScriptedWindow`; teste: `Crashed`, só `[Glow]` tentado e eventos `["entregue"]`; PLANO §6) |
| I10-9 | B | PLANO §4.1 sem `PrimaryProbe` e `Deadline` | corrigido (PLANO §4.1: `single_instance.rs` com `PrimaryProbe` (real `RunningInstance`, dublê `FakePrimary`) e `Deadline`) |

### ui (0 graves, 1 médio, 7 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U10-1 | M | Diálogo de confirmação sem foco inicial: pelo teclado o Tab não entra e só dá para cancelar (o 1º Tab com o mouse cai em “Confirmar”) | corrigido (regra única `DialogFocus` dos diálogos: `arm` ao abrir, `claim` pede o foco ao controle inicial até pegar — “Cancelar” na confirmação, o nome no “Salvar preset” —, e ao fechar (“Salvar preset” sempre, confirmação ao cancelar) o foco volta a quem o tinha, no quadro seguinte; teste headless: foco no “Excluir setlist”, Enter → foco em “Cancelar”, Esc cancela e devolve o foco, Tab → “Confirmar”, só o Enter exclui; PLANO §4.11) |
| U10-2 | B | Botão Play promete “(Espaço)” quando o Espaço faz outra coisa (outro modo tocando) | corrigido (regra única `ScreenContext::play_state` → `PlayState` (Start, Stop, Switch(modo)) no `play_button` das quatro telas: com outro modo tocando, “Tocar no modo Compasso/Polirritmia”, sem “(Espaço)”, com a dica “o Espaço só para”; testes: poli tocando na tela Metrônomo (nome, dica, `Play(Meter)`) e o `play_state` por modo; PLANO §4.6.6, §4.11) |
| U10-3 | B | Chips sem contexto: margem do buffer, tema, indicador, período | corrigido (nomes montados uma vez em `LazyLock`: “Margem do buffer: 256 quadros”, “Margem do buffer: automática”, “Tema: sistema”, “Indicador: pêndulo”, “Período: tudo”; texto visível curto mantido (a legenda acima já diz a margem; a unidade fica no nome falado, sem arriscar quebrar a linha dos cinco chips); `widgets::chip` sem uso, removido; testes dos nomes nas Configurações e na Prática; PLANO §4.11) |
| U10-4 | B | Telas repetem `trainer_locked` e a regra da unidade do BPM que soa | corrigido (`StatusKey::of` e `trainer_position` usam `view.trainer_locked`; regra única `ScreenContext::shown_unit` (a unidade de `shown_meter` só no Compasso), usada pelo compacto e pelo status do treinador, que passa a mostrar o BPM e a unidade de `shown_bpm`/`shown_unit`; testes: treinador ligado fora do controle → status livre e sem ponto no gráfico, `shown_unit` por modo; PLANO §4.1) |
| U10-5 | B | Nome do exercício cortado no histórico sem dica | corrigido (`paint_text`/`paint_cells` dizem se cortaram; regra única `table::full_text_hint` (o texto completo da linha no hover só com corte), no `Table::row` do histórico e no `ItemRow` do setlist; teste: linha cortada do histórico com a dica, sem corte sem dica; PLANO §4.11) |
| U10-6 | B | `is_control` do testkit ignora `Role::ListItem` (linhas e cards do setlist fora dos testes genéricos) | corrigido (`is_control` com `Role::ListItem`: as linhas e os cards do setlist entram em `overlapping_controls` e `unnamed_controls`; os testes de 900–1920 px e de nomes seguem verdes, sem achado real) |
| U10-7 | B | Teste de nomes sem compacto, editor da meta e confirmação; Tab do `FieldExit` sem teste | corrigido (`every_control_has_an_accessible_name` também no compacto, com o editor da meta aberto e na confirmação de “Restaurar padrões”; Tab nos laços dos testes do renomear, do nome do item e das anotações (envia, como o Enter); PLANO §6) |
| U10-8 | B | Campos de BPM do Treinador (e o gráfico) com a unidade da fórmula também na polirritmia, onde o BPM conta os pulsos da referência | corrigido (`BpmFieldUnits::of(Option<BeatUnit>)` em cache pela unidade de `ScreenContext::shown_unit` (por modo, como `Preset::trainer_bar_beats`): na poli “BPM do preset”, “BPM”, “BPM por degrau” e o gráfico com “BPM”, como o status; teste com o preset em poli e a fórmula 6/8 pontuada (campos, gráfico sem “(♩.)” e resumo “em 3:2”); PLANO §4.6.3, §9) |

## Rodada 11

Revisão das correções da rodada 10. Total: 0 graves, 1 médio, 23 baixos. Validação manual (confirmação com foco em “Cancelar” e Esc cancelando, abertura, Presets e setlists): sem achados novos.

### domain + engine (0 graves, 0 médios, 3 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E11-1 | B | Duração estimada da Rampa não segue `TrainerPos::at` (fração 0,5 fixa; na poli e no Compasso diverge do que o motor toca) | corrigido (`TrainerPlan::estimated_seconds(mode, bar_beats)` por `TrainerPos::at`: no Compasso Σ por tempo `k` de `60 / BPM`, na poli `n · 60 / BPM` com fração 0; `Preset::trainer_estimated_seconds` passa `self.mode` e `trainer_bar_beats()`; testes: poli 3:2 ref. B, Rampa 60 → 120 +10 ≈ 9,84 s, e a estimativa igual ao fim que o agendador toca no 4/4 e na poli) |
| E11-2 | B | `TrainerPlan::estimated_seconds` público deixa contornar a regra da E10-1 | corrigido (`TrainerPlan::estimated_seconds` → `pub(crate)`) |
| E11-3 | B | Doc da crate engine diz que só `Engine::process` roda no callback; `Engine::apply` sem doc | corrigido (doc da crate: `Engine::apply` e `Engine::process` rodam no callback, sem alocar, travar nem fazer I/O; doc em `Engine::apply`) |

### application (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A11-1 | B | Renomear o item carregado tocando grava a execução com o nome antigo | corrigido (`PlayingSession` com o `SessionPlan`; o mesmo item com outro nome → `PracticeService::rename_exercise(item_id, nome)`, que troca o nome no plano, no pedaço aberto e nos retidos, sem fechar a execução; teste: renomear tocando grava o nome novo numa execução só) |
| A11-2 | B | `setlists.json` preso na abertura apaga o item carregado do `state.json` | corrigido (`Startup` não zera nem regrava `state.loaded` com o `setlists.json` sem leitura e protegido; `LibraryService` guarda a referência não resolvida (`unresolved`) e a grava pelo `saved_loaded` até carregar ou sair de um item; testes no `Startup` (preso e ausente com `.bak` preso) e no controlador) |
| A11-3 | B | A10-2 testada só em 2 caminhos; falta teste do `Startup` com `.bak` ilegível guardado criando o exemplo | corrigido (testes: salvar sobre outro item, apagar o carregado e apagar o setlist do carregado tocando → duas execuções; salvar sobre o próprio carregado → uma; `Startup` com o ausente e `.bak` ilegível guardado criando o exemplo) |
| A11-4 | B | Backup de arquivo protegido por ilegível/preso copia só o principal do disco (o `.bak` bom fica de fora) | corrigido (`Repository::backup_path` no port (`MemoryRepository`, dublê da ui e implementação mínima na infra); `backup_plan` de um protegido por `Unreadable` leva também `….json.bak`, o de versão mais nova só o principal; teste no `backup_plan`; parte infra: nome do `.bak` com dono único `atomic_write::backup_of` (renovação, `load_backup` por `self.backup_path()` e `backup_path`), testes reais do `backup_path` do `JsonFileRepository` e do `write_backup` de um protegido por `Unreadable` (copia `….json.bak`, pula quando ele não existe)) |
| A11-5 | B | Docs: `begin_generation`, lista de `follow_session`, `read_problem`, comentário da 1ª execução | corrigido (docs de `PracticeService::begin_generation` e `PracticeTracker::begin_generation` com a lista de `follow_session` (inclui apagar o setlist do carregado), `read_problem` coerente com os textos, comentário da 1ª execução com “ausente com `.bak` ilegível guardado”; PLANO §4.9, §4.10) |

### infrastructure + app (0 graves, 0 médios, 7 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I11-1 | B | Doc de `load` diz que `read_only` é do principal | corrigido (doc de `load`: `missing`, `corrupted` e `preserved` do principal; `from_backup` e `backup` da cópia; `read_only` de qualquer dos dois, o preso do principal por `primary_unreadable`) |
| I11-2 | B | Pânico no `abandon` apaga o motivo de a janela não ter aberto | corrigido (`Ending::Crashed { earlier }` guarda o fim original; `Ending::log_lines` registra o original e depois o pânico; o teste confere o `NoWindow` em `earlier` e as duas linhas do log) |
| I11-3 | B | Mensagens repetidas como literais (áudio, thread, voz com pontuação diferente) | corrigido (`audio_control::internal_failure` (const `INTERNAL_FAILURE`) na abertura em pânico e no pânico do motor; `CONTROL_THREAD_STOPPED` no `cpal_audio`; `voice_unavailable(detail)` com a pontuação única “Contagem falada indisponível (…).”, no sintetizador e na thread; teste da função e testes do `VoiceWorker` pelo texto exato) |
| I11-4 | B | `winrt_voice.rs` com três responsabilidades e `allow(unsafe_code)` no módulo inteiro | corrigido (`wav.rs`: `Pcm`, `decode_wav`, `normalize_and_trim` e testes; `voice_worker.rs`: `VoiceWorker`, `Delivery`, `WakeOnExit`, `voice_unavailable` e testes; `winrt_voice.rs` só com `WinRtVoiceSynthesizer`/`synthesize` e o `allow`; reexports iguais; PLANO §3 e §4.1) |
| I11-5 | B | Ramo de cópia do `preserve` sem teste | corrigido (teste `#[cfg(windows)]` com o principal ilegível aberto com `FILE_SHARE_READ`: `corrupted && preserved`, gravável, um `.corrompido-…` com os bytes ruins, principal presente e a cópia intacta depois de duas gravações; falha sem o ramo de cópia) |
| I11-6 | B | Caminho `WAIT_ABANDONED` da instância única sem teste | corrigido (`abandoned_primary`: a thread esquece a trava e termina; a 2ª → `Handoff::Primary` com uma procura só (sem o `WAIT_ABANDONED` seriam duas) e o PID publicado lido por um `secondary()`) |
| I11-7 | B | PLANO §4.1 sem `PanicReply`/`CtlRequest::on_panic` | corrigido (§4.1: `audio_control.rs` com `PanicReply` via `CtlRequest::on_panic`; §4.4 com o `on_panic` e o motivo único `internal_failure`) |

### ui (0 graves, 1 médio, 8 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U11-1 | M | Treinador descreve o programa no modo do preset, mas o Play e o Espaço dela tocam o Compasso | corrigido (regra única `ScreenContext::described_mode`: tocando, o que soa; parado, o do Play e do Espaço da tela (`play_mode`, do `ScreenId::play_mode`; `Preset.mode` nas telas sem modo próprio); `shown_unit`, `PlanBasis`/`PlanView` e os textos do treinador por ela; duração por `Preset::trainer_estimated_seconds_in(mode)` (domain, com `trainer_bar_beats_in`); testes: parado → textos do Compasso, tocando a poli → da poli; parado com o preset em poli, o Play toca `Play(Meter)` e o resumo tem a duração do Compasso) |
| U11-2 | B | Leitura grande do Metrônomo com a unidade da fórmula com a poli tocando | corrigido (leitura grande por `ctx.shown_unit()`: com a poli tocando, “BPM” e sem a figura no nome falado; parada, a do Compasso; teste) |
| U11-3 | B | “Compasso(s)” no Treinador onde a poli conta ciclos | corrigido (`BarWord` pelo modo descrito, com `Noun::CYCLE` no domain: resumo, status (“Ciclo 3 · … em 2 ciclos”), “A cada” (“ciclos por degrau”), steppers e faixa do gap (`GapNouns`) e eixo (`TrainerChart::axis_labels`); o modo na chave do `PlanView` e do status; testes) |
| U11-4 | B | Nome do setlist cortado no card sem a dica do texto completo | corrigido (`SetlistEntry::show` usa o retorno de `paint_text` e `full_text_hint` com o nome; PLANO §4.11; teste a 1280 px com nome longo e curto) |
| U11-5 | B | Confirmação não devolve o foco depois de “Confirmar” | corrigido (`focus.restore()` também ao confirmar; o botão que não existe mais perde o foco, como no egui; comentário e PLANO §4.11; teste: Restaurar padrões → Enter → Tab → Enter → foco no botão) |
| U11-6 | B | PLANO contraditório sobre o Espaço na tela Treinador | corrigido (§4.6.6: Play e Espaço das telas 1 e 2 no Compasso (RF-28), linha do modo descrito; RF-13 e RF-28 alinhados) |
| U11-7 | B | Modo do Play de cada tela repetido fora de `ScreenId::play_mode` | corrigido (`ScreenContext::screen_mode` vem do router (`Shell::mode_hint`, o mesmo dos atalhos); `play_state()`/`play_or_stop()` sem parâmetro, no `play_mode()`; `testkit::ScreenKind` para o `ScreenHarness`; teste: Play e Espaço das telas 1, 2 e 3 no mesmo modo com o preset nos dois modos) |
| U11-8 | B | Sem teste da volta do foco no “Salvar preset” nem da dica da linha de item cortada | corrigido (testes: “Salvar preset” por Esc, “Cancelar” e Enter no nome devolve o foco ao botão; linha de item com nome longo a 1280 px mostra a dica, curta não) |

## Rodada 12

Revisão das correções da rodada 11. Total: 0 graves, 0 médios, 18 baixos (o resumo “a cada N compassos” na poli veio de dois revisores e foi unido em E12-1). Validação manual (abertura, Presets e setlists, Treinador parado descrevendo o Compasso que o Play toca): sem achados novos.

### domain + engine (0 graves, 0 médios, 4 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| E12-1 | B | `Preset::routine_summary` diz “a cada N compassos” num preset em poli (tabela e card do setlist); regra modo → substantivo repetida na ui (`BarWord`) | corrigido (regra única `PlaybackMode::bar_noun` no domain (Compasso → `Noun::BAR`, poli → `Noun::CYCLE`), usada por `routine_summary` pelo `self.mode`; teste `trainer_summary_counts_cycles_in_poly`; o `BarWord` da ui passa a usá-la na parte ui; parte ui: `BarWord` movido para `context`, guarda o `PlaybackMode` e tira o substantivo de `bar_noun` (só `title`/`plural_title` na ui), `ScreenContext::bar_word` pelo modo descrito; `GapNouns::of(noun)` e os steppers do gap montados do substantivo, sem as tabelas por modo; teste `bar_word_follows_the_noun_of_the_described_mode`) |
| E12-2 | B | `Preset::trainer_bar_beats()`/`trainer_estimated_seconds()` sem modo reabrem o caminho do U11-1 | corrigido (removidos; só `trainer_bar_beats_in(mode)`/`trainer_estimated_seconds_in(mode)`; testes do domain, do agendador e da ui por `trainer_*_in`) |
| E12-3 | B | Docs de `estimated_seconds` e `TrainerPlan` desatualizadas depois da U11 | corrigido (`estimated_seconds` cita `trainer_estimated_seconds_in` com o modo que a tela descreve; `TrainerPlan` também fonte da duração estimada) |
| E12-4 | B | PLANO §6 sem o teste de `trainer_*_in(mode)` | corrigido (§6 Domain: Rodada 11 (U11-1) com o 7/8 no Compasso e Rodada 12 com o teste do E12-1) |

### application (0 graves, 0 médios, 3 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A12-1 | B | Backup de protegido por versão mais nova vinda do `.bak` deixa o `.bak` de fora | corrigido (o coordenador guarda o `from_backup` da leitura por arquivo; `backs_up_the_bak`: `Unreadable` ou `from_backup`; teste com `NewerVersion` + `from_backup` → `state.json.bak`; docs do port, do `backup_plan` e PLANO §4.9) |
| A12-2 | B | `rename_exercise` sem teste de pedaços retidos, contagem, execução fechada, outro item e salvar sobre o carregado com outro nome | corrigido (testes no `PracticeTracker`: execução dividida por unidade e modo renomeada inteira, execução fechada com o nome antigo, renomear na contagem, outro `item_id`; no controlador, salvar sobre o carregado com outro nome tocando → uma execução com o nome novo; PLANO §6) |
| A12-3 | B | Nome `.bak` do destino do backup montado de novo na application (`format!("{name}.bak")`) | corrigido (nome de `file.backup_path().file_name()`; teste com repositório de cópia `setlists.copia` e o `MemoryRepository` com `….json.bak`, como a infra) |

### infrastructure + app (0 graves, 0 médios, 6 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I12-1 | B | Gravações atrasadas da 1ª instância podem rodar depois de a trava ser solta (prazo do encerramento estourado) | corrigido (estourado o prazo, `flush_writes` fecha a faixa dos repositórios (`JobQueue::close_repo_lane`): o que estava nela é respondido com erro e não grava, os pedidos seguintes são recusados (`Refused::Expired`), a gravação em execução termina; `flush_writes` dá `false` com a faixa fechada; trabalho do usuário pendente no encerramento vai ao log; testes: gravação lenta na frente e outra atrás → a de trás com erro e não grava; PLANO §4.3, §4.9) |
| I12-2 | B | Cópias do backup não atômicas; regra de cópia duplicada (`rotate_bak` × `write_backup`) | corrigido (`atomic_write::copy_atomic` (`.tmp` com novas tentativas, `sync_all`, `rename`, `.tmp` apagado na falha) usado pelo `rotate_bak`, pelo `write_backup` e pela cópia do `.corrompido-…`; testes: cópia interrompida (origem travada) deixa o destino inteiro, em `copy_atomic` e no backup; PLANO §4.1, §4.9) |
| I12-3 | B | Sem teste de que o `.bak` não é renovado a partir de um principal não confiável; comentário enganoso | corrigido (`an_illegible_primary_held_for_reading_is_preserved_by_copy` com um `.bak` bom: a 1ª gravação não o muda, a 2ª o renova a partir da 1ª; falha com `may_rotate` sempre `true`; comentário do `corrupted_file_is_preserved_and_bak_is_used` corrigido) |
| I12-4 | B | Ramo “nem rename nem cópia” do `preserve` sem teste | corrigido (a cópia não falha com `FILE_SHARE_READ`; `Preserve` injetável no repositório (real `RenameOrCopy`) e testes pelo dublê: principal ilegível não guardado → `preserved == false`, `Unreadable`, nada enviado e o arquivo intacto; `.bak` ilegível não guardado → `Illegible { preserved: false }`, `Unreadable`, principal não criado) |
| I12-5 | B | `allow(unsafe_code)` mais largo que o uso (`audio_control.rs`, `paths.rs`, `single_instance.rs`); PLANO §3 diz Win32/WinRT onde é só COM | corrigido (`MultiThreadedApartment` em `com_apartment.rs`, com o `allow` e o `CoGetApartmentType` do teste (`is_current`, sem o MTA implícito); `audio_control.rs` sem `unsafe`; `#[allow]` só em `windows_dir` e no `mod win32`; PLANO §3 e §4.1) |
| I12-6 | B | README desatualizado sobre arquivos ilegíveis | corrigido (README: guardados como `.corrompido-…`, renomeados ou copiados se em uso; sem isso, protegidos; o `.bak` ilegível também é guardado) |

### ui (0 graves, 0 médios, 5 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U12-1 | B | Pílula “Compasso” do Metrônomo conta ciclos com a poli tocando | corrigido (título pela regra, `ctx.bar_word().title()` em cache (`PillTexts`): “Ciclo” com a poli tocando, “Compasso” no Compasso e parada; `reserve("0000")` mantido; teste `bar_pill_counts_cycles_while_the_poly_plays`; PLANO §4.6.6) |
| U12-2 | B | Treinador: ajudas do gap, do aleatório, do timer e nota do guia em termos do Compasso na poli | corrigido (`ModeTexts` em cache por `BarWord`: “Ciclos mudos treinam o tempo interno.”, “Chance de cada pulso de cada camada ficar mudo.”, “1º ciclo após a contagem”, e na poli `Segmented::hint` dos tipos (“Subdivisões” deixa tudo audível, “Só o 1” só o 1º pulso das duas camadas, como `rules.rs`); `GUIDE_NOTE` cita a Polirritmia; teste `trainer_help_follows_the_described_mode` com a poli tocando) |
| U12-3 | B | Trocar de setlist pinta um quadro com os textos do setlist anterior | corrigido (`SetlistsScreen::follow_selection` (tabela e card do item em dia com a seleção) no começo do quadro e logo depois da escolha na lista, que vem sempre antes da tabela e do card; o card lê o item corrente do quadro (`current`); teste `choosing_a_setlist_shows_its_items_in_the_same_frame`: no quadro da soltura, linhas do setlist novo e nada do anterior) |
| U12-4 | B | Foco some quando o botão focado se desabilita no limite (steppers, ↑/↓, ◀/▶) | corrigido (regra única `widgets::FocusPair`: o botão do par que se desabilita com o foco (lido pelo `next_auto_id` antes do `ignore_focus`) o passa ao oposto no mesmo quadro; usada no `Stepper`, no `ItemRow` (ids pelo item com `UiBuilder::scope_id`: a linha que muda de lugar mantinha ids da posição) e no cabeçalho; testes: numerador 15 → Enter em “Aumentar numerador” → 16 e foco em “Diminuir numerador”, ↑ até a 1ª linha → foco no ↓, ▶ até o último → foco no ◀; `AppHarness::press`/`focus` no testkit; PLANO §4.11) |
| U12-5 | B | PLANO §4.1 sem `BarWord` | corrigido (§4.1: `BarWord` e `bar_word` no `context.rs`, `FocusPair`, `ItemRow` com `scope_id`, `GapNouns::of`, `ModeTexts` e `follow_selection`; §4.6.6, §4.11 e §6 com as regras e os testes novos) |

## Rodada 13

Revisão das correções da rodada 12. Total (sem a validação): 0 graves, 1 médio, 10 baixos (o motivo da abertura no log veio de dois revisores e foi unido em I13-3).

### Validação manual

| # | Sev. | Achado | Status |
|---|---|---|---|
| V13-1 | M | Numa sessão (com as Configurações do Windows abertas, provável troca de dispositivo), o áudio falhou com “failed to get audio client … (os error -2147417850)” (`RPC_E_CHANGED_MODE`) e “Tentar novamente” falhou de novo; numa abertura nova o áudio funcionou. A thread de controle entra no MTA (`com_apartment.rs`) — investigar por que a reabertura ainda dá `RPC_E_CHANGED_MODE` e por que a falha não aparece no `metronomo.log` | corrigido (causa no cpal: o padrão virtual usa `ActivateAudioInterfaceAsync`, que roda no pool do Windows, e o monitor dele faz `CoInitializeEx(STA)` na thread do Windows que entrega `OnDeviceStateChanged`/`OnDeviceRemoved`; uma thread do pool no STA derruba toda ativação assíncrona até fechar o app — reproduzido com a mesma mensagem. O padrão abre pelo endpoint (`OutputTarget::resolve`, `Activate` síncrono no MTA) e é seguido pela thread de controle (`DefaultRoute`, a cada 500 ms); abertura, falha e perda no log (`StreamDiagnostics`); testes no MTA (também a thread nova do `ControllerSlot`), da rota, do log e, em binário próprio, com o pool no STA; PLANO §4.4) |
| V13-2 | B | Aberto por `Start-Process` a janela ficou atrás do Explorer; a 2ª abertura a trouxe para a frente (`ShowWindowAsync` + `SetForegroundWindow`) e ela ficou branca por mais de 3 s até o mouse passar (a escada do `PresentSettle` não resolveu esse caminho) | corrigido (sob o DWM, vir para a frente não gera `WM_PAINT` e o winit não emite `Occluded` no Windows: a 2ª instância invalida a janela da 1ª depois do `SetForegroundWindow` (`WindowSystem::repaint`, `RedrawWindow` sem esperar) e a escada é armada pelo foco e pela restauração lidos do estado da janela em cada quadro (`PresentSettle::track`), não pelo evento; não reproduzido aqui — num app eframe glow mínimo o foco chegou e a escada rodou —, então a correção cobre o caminho sem depender do evento; testes da ordem show → foreground → repaint, do `WM_PAINT` numa janela real e da escada pelo estado; PLANO §4.3, §4.9) |

### domain + engine + application (0 graves, 0 médios, 2 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A13-1 | B | Cada partida ativa o dispositivo duas vezes (abre sem voz e reabre ~1 s depois para instalar a contagem falada); Play/Testar som no 1º segundo esperam ou não soam, e a reabertura não pedida pode cair em `Failed` | corrigido (com a voz em síntese — `MetronomeSetup::voice_pending`, do `VoiceInstaller::is_pending` — a 1ª abertura espera: abre já com a voz quando ela chega, na hora se a síntese falha (`VoiceOutcome::Unavailable`) ou se Play/Preview/Notify precisam do áudio (`StreamSupervisor::wake`; a voz entra ao parar), sem ela em 2 s (`VOICE_WAIT`, nos `Deadlines`); testes da partida com uma abertura só, do Play antes da voz, da falha e do prazo; PLANO §4.3, §4.4 passo 6, §4.7 item 6) |
| A13-2 | B | Comentário de `scheduler/tests.rs:1169` cita `Preset::trainer_estimated_seconds` (removida) | corrigido (cita `Preset::trainer_estimated_seconds_in(mode)`, no modo do preset) |

### infrastructure + app (0 graves, 0 médios, 7 baixos)

| # | Sev. | Achado | Status |
|---|---|---|---|
| I13-1 | B | A conferência periódica (`watch`) é trabalho que pode travar sem prazo; o play atrás dela fica sem confirmação (toca mudo sem aviso); `Enumerate` sem `Began` também sem prazo; docs ainda citam a via assíncrona | corrigido (o que espera a thread tem prazo no `RequestTracker`: play pedido ao stream aberto sem `Activated` — também o pedido durante a abertura que respondeu `Opened { playing: false }` — e enumeração sem `Began`, 10 s cada; o do play some com o `Activated`, a pausa, o fechamento, a falha da abertura, a perda e o abandono; vencido, `controller_stopped`. O `watch` não manda `Began`: acordaria a UI a cada 500 ms, e o que trava atrás dele já tem prazo; testes com o `FakeController`; PLANO §4.3, §4.4 e doc do `cpal_audio`) |
| I13-2 | B | Segunda sinalização de perda sobrescreve a primeira (`DeviceGone` vira `Invalidated`, orçamento devolvido) e o log registra troca do padrão que não houve; `detail` com dois escritores | corrigido (a 1ª perda vence: `compare_exchange` com o texto preso enquanto grava, e só quem venceu escreve o `detail`; a rota informa por `LossReport` — o `StreamErrors` —, que diz se a perda foi aceita e se o stream já está perdido, e só registra a troca se aceita; testes `the_first_loss_wins` e `DeviceGone` seguido da rota, sem a linha) |
| I13-3 | B | Log não diz por que o stream abriu (voz instalada) nem de qual endpoint para qual na troca do padrão | corrigido (`StreamDiagnostics::opened` diz “com contagem falada”/“sem voz”; a troca registra o endpoint anterior e o novo, ou “nenhum dispositivo padrão”; testes com o `CapturedLog`) |
| I13-4 | B | Thread de controle acorda a cada 500 ms sem stream que siga o padrão; consulta depois de a rota já ter informado | corrigido (`StreamBackend::watched`: sem stream, sem rota, com a troca já informada ou o stream perdido, a thread bloqueia no `recv()`; `DefaultRoute::check` só consulta o padrão com `pending`; testes do loop e da rota) |
| I13-5 | B | Lacunas nos testes da V13-1 (`watch` no MTA, testes de hardware que passam em silêncio, pré-condição que reprova por comportamento do Windows, ligação rota → `error_callback`) | corrigido (o teste do MTA espera ao menos uma conferência por thread; os testes de hardware e a pré-condição do Windows avisam no stderr quando pulam, com o comando no doc do binário; teste da ligação rota → estado de erro do stream: outro padrão dá `Invalidated` e acorda a UI, nenhum dá `DeviceGone`) |
| I13-6 | B | `copy_atomic` falha com a origem somente leitura (regressão do I12-2) | corrigido (cópia por fluxo, `copy_contents`: `File::open`, `File::create`, `io::copy` e `sync_all` no próprio arquivo, sem levar o somente leitura ao `.tmp`; teste com a origem somente leitura; PLANO §4.9) |
| I13-7 | B | `OpenStream` `pub(crate)` sem necessidade; `audio_control.rs` com três responsabilidades (extrair `cpal_backend.rs`) | corrigido (adaptador em `cpal_backend.rs`, com a fronteira `StreamBackend` em `audio_control`; `CpalAudioPort::new` injeta o `CpalBackend`; `OpenStream` opaco, de campos privados — `pub(crate)` só por ser o `Stream` da fronteira, como o Rust exige; PLANO §4.1) |

### ui (0 graves, 1 médio, 1 baixo)

| # | Sev. | Achado | Status |
|---|---|---|---|
| U13-1 | M | Status do Treinador mostra “Compasso 1 · <BPM do rascunho>” antes de qualquer tick; a regra “já soou” está em três formas | corrigido (regra única na ui, `ScreenContext::has_sounded`/`sounding_bar` sobre `VisualState::has_sounded`, usada pelo status do Treinador, pela pílula do cabeçalho e por `sounding_meter`/`sounding_poly`; tocando antes do 1º tick, o status é “Contagem…” com a contagem do preset — `AppView::lead_in_beats`, a regra do motor — e “Iniciando…” sem ela, a pílula fica “—”; testes headless do status, da pílula e do contexto) |
| U13-2 | B | Clicar num item pinta um quadro do card “Item selecionado” com o item anterior | corrigido (`apply_row_events` diz se um item foi escolhido e o `items_panel`, fora da tabela, ressincroniza — `resolve_selection` + `follow_selection` — antes do card; teste: no quadro da soltura, “Nome do item” já é o item novo) |

## Rodada 14

Revisão das correções da rodada 13. Total: 0 graves, 0 médios, 9 baixos. A partir desta rodada o usuário dispensou a correção dos baixos: eles ficam registrados como “registrado (não corrigido)”. Com zero graves e zero médios, o ciclo de revisões termina aqui.

### Validação manual

| # | Sev. | Achado | Status |
|---|---|---|---|
| V14-1 | B | A correção V13-2 não resolveu: aberto por `Start-Process` e trazido para a frente por uma 2ª abertura, a janela continua branca por mais de 5 s (confirmado por captura `CopyFromScreen`: pixels 255,255,255 dentro da janela) até o mouse passar | corrigido (sem defeito no app, nenhum código mudou: o branco é da captura feita com o monitor desligado pelo tempo de tela (15 min sem entrada; o log mostra o áudio do monitor “desconectado” na mesma hora). Sem composição do DWM, o `CopyFromScreen` devolve a área da janela GL em branco, o relógio da barra de tarefas parado e outras janelas da GPU vazias. Assim deu 16/16 brancos já antes da 2ª abertura, com a janela na frente e com o foco, e também depois de quadros pedidos por `WM_MOUSEMOVE` postado e de um redimensionamento (a instrumentação mostrou os quadros rodando). Mexer o mouse liga o monitor, e por isso o branco “sumia”. Com o monitor ligado: 0 brancos em 5/5 pelo loop do `Start-Process` (um deles aberto sem foco) e em 5/5 com a 1ª aberta atrás de outra janela, sem foco, e trazida pela 2ª. Procedimento de validação no PLANO §4.3) |

### Achados (todos baixos, registrados)

| # | Sev. | Achado | Status |
|---|---|---|---|
| A14-1 | B | “Testar som” nos primeiros 2 s (espera da voz) pode expirar na fila se a ativação do dispositivo passar de 300 ms | registrado (não corrigido) |
| A14-2 | B | Voz que chega com a abertura sem voz em andamento só entra ao parar (2ª ativação quando a síntese passa de 2 s) | registrado (não corrigido) |
| A14-3 | B | Ticks da geração anterior ainda agendados acendem os tempos por um instante depois de Stop + Play | registrado (não corrigido) |
| I14-1 | B | `default_output_id` trata falha passageira de `GetDefaultAudioEndpoint` como “nenhum padrão” (`DeviceGone`, reabertura que gasta orçamento) | registrado (não corrigido) |
| I14-2 | B | No cpal 0.18.2 o WASAPI não emite `Xrun`/`RealtimeDenied` na saída (logs de estalo/MMCSS nunca disparam); falha de `SetThreadPriority` vira `Lost(Other)` | registrado (não corrigido) |
| I14-3 | B | `description()` do cpal com `expect`: dispositivo que some durante a abertura vira “falha interna” em vez de `DeviceGone` | registrado (não corrigido) |
| I14-4 | B | `.tmp` somente leitura deixado por build antigo impede a renovação daquele `.bak` (só aviso no log) | registrado (não corrigido) |
| U14-1 | B | “Atualizar item carregado” aberto em Presets e setlists não diz qual item será sobrescrito (o carregado pode diferir do selecionado) | registrado (não corrigido) |
| U14-2 | B | Avisos flutuantes provavelmente ficam por cima do fundo do diálogo modal e clicáveis (efeito inofensivo) | registrado (não corrigido) |

## Pedido R3 — botões −/+ do modo compacto

| # | Pedido | Status |
|---|---|---|
| R3-1 | No compacto o “−” ficava mais alto que o “+” (entrava na linha antes da leitura e era centralizado na altura de então) e os dois ficavam longe do número | feito (linha com a altura da leitura e `Align::Center`; leitura com largura fixa de 140 px e o grupo − BPM + centralizado à esquerda do Play; teste `step_buttons_are_aligned_and_close_to_the_bpm`; conferido no app) |
