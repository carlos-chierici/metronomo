//! Apoio dos testes headless: contexto do egui sem janela, cliques e teclas, leitura da
//! árvore do AccessKit e um `AppController` montado com os dublês de `application`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use application::NoVoice;
use application::ports::{LoadOutcome, ReadOnlyReason, Repository, SaveResult};
use application::testing::{
    FakeClock, FakeDialogs, FakeExporter, FakeFiles, FakeShell, FakeVoiceSource, MemoryRepository,
    SimulatedAudioPort, read_only_outcome,
};
use application::view::{AppView, AudioPhase, FileKind, VisualState};
use application::{AppAction, AppController, AppDeps, AppState, Repositories, SaveTarget};
use domain::{AppSettings, ItemRef, PracticeLog, SetlistLibrary};
use egui::epaint::{CircleShape, RectShape};
use egui::{
    Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Stroke,
    Ui, Vec2, ViewportCommand, ViewportId, ViewportInfo, pos2, vec2,
};

use crate::context::{ScreenContext, UiRequests};
use crate::drafts::Drafts;
use crate::fonts::{FontBytes, FontLoader};
use crate::present_settle::PresentSettle;
use crate::router::ScreenId;
use crate::screens::Screen;
use crate::theme::{Palette, Theme};

/// Fontes do app lidas uma vez pela mesma carga do app (`SystemFonts`: Segoe UI, negrito e
/// Symbol de `%WINDIR%\Fonts`). Sem elas (fora do Windows) ficam as do egui; as medidas de
/// altura e largura dos testes valem para o app real só com elas (U5-1).
static APP_FONTS: LazyLock<FontBytes> = LazyLock::new(|| {
    let fonts = infrastructure::SystemFonts::load();
    FontBytes {
        regular: fonts.regular,
        bold: fonts.bold,
        symbol: fonts.symbol,
    }
});

/// As fontes do app estão nos testes? (Os testes de medida exigem isso no Windows.)
pub fn app_fonts_loaded() -> bool {
    let fonts = &*APP_FONTS;
    fonts.regular.is_some() && fonts.bold.is_some() && fonts.symbol.is_some()
}

/// Contexto com as famílias de fonte do app (a negrito precisa existir), sem tema.
fn bare_context() -> Context {
    let ctx = Context::default();
    FontLoader::install(&ctx, APP_FONTS.clone());
    ctx
}

/// Contexto com as fontes e o tema escuro do app.
fn new_context() -> Context {
    let ctx = bare_context();
    Theme::default().apply(&ctx);
    ctx
}

/// Descarta as texturas do quadro (sem renderizador nos testes).
fn settled(mut output: FullOutput) -> FullOutput {
    output.textures_delta.clear();
    output
}

fn screen(size: Vec2) -> Option<Rect> {
    Some(Rect::from_min_size(Pos2::ZERO, size))
}

/// Eventos de um clique: pressiona num quadro e solta no seguinte.
fn press_at(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

pub fn key_event(key: Key, pressed: bool, repeat: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    }
}

/// Um nó da árvore do AccessKit com retângulo.
pub struct NodeInfo {
    pub id: egui::accesskit::NodeId,
    pub label: Option<String>,
    pub role: egui::accesskit::Role,
    pub rect: Rect,
}

/// Todos os nós com retângulo do último quadro.
pub fn nodes(output: &FullOutput) -> Vec<NodeInfo> {
    let Some(update) = output.platform_output.accesskit_update.as_ref() else {
        return Vec::new();
    };
    update
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            let b = node.bounds()?;
            #[allow(clippy::cast_possible_truncation)]
            let rect = Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            );
            // Rótulos (`Role::Label`) guardam o texto em `value`.
            let label = node.label().or_else(|| {
                (node.role() == egui::accesskit::Role::Label)
                    .then(|| node.value())
                    .flatten()
            });
            Some(NodeInfo {
                id: *id,
                label: label.map(str::to_owned),
                role: node.role(),
                rect,
            })
        })
        .collect()
}

/// Rótulo do nó com o foco do teclado no quadro (`None`: nenhum, ou sem rótulo).
pub fn focused_label(output: &FullOutput) -> Option<String> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == update.focus)
        .and_then(|(_, node)| node.label().map(str::to_owned))
}

/// Pedido do leitor de tela para focar o nó `id` (vale no próximo quadro), como o foco
/// posto num botão pelo teclado.
pub fn focus_request(id: egui::accesskit::NodeId) -> Event {
    Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target_node: id,
        target_tree: egui::accesskit::TreeId::ROOT,
        data: None,
    })
}

/// Retângulos dos nós do AccessKit com o rótulo dado (de cima para baixo).
pub fn nodes_labeled(output: &FullOutput, label: &str) -> Vec<Rect> {
    nodes_where(output, |l| l == label)
}

/// Retângulos dos nós cujo rótulo satisfaz `matches` (de cima para baixo).
pub fn nodes_where(output: &FullOutput, matches: impl Fn(&str) -> bool) -> Vec<Rect> {
    let mut rects: Vec<Rect> = nodes(output)
        .into_iter()
        .filter(|n| n.label.as_deref().is_some_and(&matches))
        .map(|n| n.rect)
        .collect();
    rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rects
}

/// Retângulos dos botões com o rótulo dado (de cima para baixo).
pub fn buttons_labeled(output: &FullOutput, label: &str) -> Vec<Rect> {
    let mut rects: Vec<Rect> = nodes(output)
        .into_iter()
        .filter(|n| n.role == egui::accesskit::Role::Button && n.label.as_deref() == Some(label))
        .map(|n| n.rect)
        .collect();
    rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rects
}

/// O nó com o rótulo dado está desabilitado? (`None` se não existe.)
pub fn is_disabled(output: &FullOutput, label: &str) -> Option<bool> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .map(|(_, node)| node.is_disabled())
}

/// O nó com o rótulo dado está selecionado? (`None` se não existe ou não é selecionável.)
pub fn is_selected(output: &FullOutput, label: &str) -> Option<bool> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .and_then(|(_, node)| {
            // Rádios e caixas guardam a escolha em `toggled`; listas, em `selected`.
            node.toggled()
                .map(|t| t == egui::accesskit::Toggled::True)
                .or_else(|| node.is_selected())
        })
}

/// Descrição (texto da dica de hover) do nó com o rótulo dado (num `Role::Label`, o texto
/// fica em `value`, como em [`nodes`]).
pub fn description_of(output: &FullOutput, label: &str) -> Option<String> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.label() == Some(label)
                || (node.role() == egui::accesskit::Role::Label && node.value() == Some(label))
        })
        .and_then(|(_, node)| node.description().map(str::to_owned))
}

/// Nomes das listas suspensas (`Role::ComboBox`): o rótulo do nó ou, sem ele, o texto dos
/// nós que o nomeiam (`labelled_by`), como o leitor de tela lê (U8-1).
pub fn combo_names(output: &FullOutput) -> Vec<String> {
    let Some(update) = output.platform_output.accesskit_update.as_ref() else {
        return Vec::new();
    };
    let text_of = |id: egui::accesskit::NodeId| {
        update
            .nodes
            .iter()
            .find(|(other, _)| *other == id)
            .and_then(|(_, node)| node.label().or_else(|| node.value()))
            .map(str::to_owned)
    };
    update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == egui::accesskit::Role::ComboBox)
        .map(|(_, node)| {
            node.label().map(str::to_owned).unwrap_or_else(|| {
                node.labelled_by()
                    .iter()
                    .filter_map(|id| text_of(*id))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        })
        .collect()
}

/// Rótulo e retângulo de todos os nós rotulados do AccessKit.
pub fn labeled_rects(output: &FullOutput) -> Vec<(String, Rect)> {
    nodes(output)
        .into_iter()
        .filter_map(|n| Some((n.label?, n.rect)))
        .collect()
}

/// Ids do AccessKit dos nós com o rótulo dado (ids estáveis entre quadros).
pub fn node_ids_labeled(output: &FullOutput, label: &str) -> Vec<egui::accesskit::NodeId> {
    nodes(output)
        .into_iter()
        .filter(|n| n.label.as_deref() == Some(label))
        .map(|n| n.id)
        .collect()
}

/// Todas as formas do quadro, com as listas (`Shape::Vec`) abertas.
fn flat_shapes(output: &FullOutput) -> Vec<Shape> {
    fn push(shape: &Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(list) => list.iter().for_each(|s| push(s, out)),
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        push(&clipped.shape, &mut out);
    }
    out
}

/// Retângulos pintados no quadro.
pub fn rect_shapes(output: &FullOutput) -> Vec<RectShape> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Rect(r) => Some(r),
            _ => None,
        })
        .collect()
}

/// Círculos pintados no quadro.
pub fn circle_shapes(output: &FullOutput) -> Vec<CircleShape> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// Textos pintados direto com o `Painter` (sem nó no AccessKit).
pub fn text_shapes(output: &FullOutput) -> Vec<String> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Textos pintados com o retângulo que ocupam na tela.
pub fn text_rects(output: &FullOutput) -> Vec<(String, Rect)> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect()
}

/// Textos cortados com “…” cujo retângulo começa dentro de `region` (uma coluna, um card).
pub fn elided_texts_in(output: &FullOutput, region: Rect) -> Vec<String> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.elided && region.contains(t.visual_bounding_rect().min) => {
                Some(t.galley.text().to_owned())
            }
            _ => None,
        })
        .collect()
}

/// Textos pintados que foram cortados com “…” por falta de largura.
pub fn elided_texts(output: &FullOutput) -> Vec<String> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.elided => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Segmentos de reta pintados no quadro (pontas e traço).
pub fn line_segments(output: &FullOutput) -> Vec<([Pos2; 2], Stroke)> {
    flat_shapes(output)
        .into_iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, stroke } => Some((points, stroke)),
            _ => None,
        })
        .collect()
}

/// Papéis dos controles interativos (para as verificações de sobreposição e de nome),
/// com as linhas e os cards clicáveis do setlist (`ListItem`, U10-6).
fn is_control(role: egui::accesskit::Role) -> bool {
    use egui::accesskit::Role;
    matches!(
        role,
        Role::Button
            | Role::ListItem
            | Role::RadioButton
            | Role::CheckBox
            | Role::Switch
            | Role::Slider
            | Role::SpinButton
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::ComboBox
            | Role::Tab
    )
}

/// Controles interativos sem nome no AccessKit (nem `label` nem `labelled_by`): papel e
/// retângulo de cada um (U9-1). A dica de um campo (`placeholder`) não conta como nome.
pub fn unnamed_controls(output: &FullOutput) -> Vec<String> {
    let Some(update) = output.platform_output.accesskit_update.as_ref() else {
        return Vec::new();
    };
    update
        .nodes
        .iter()
        .filter(|(_, node)| is_control(node.role()))
        .filter(|(_, node)| node.label().is_none_or(str::is_empty) && node.labelled_by().is_empty())
        .map(|(_, node)| format!("{:?} em {:?}", node.role(), node.bounds()))
        .collect()
}

/// Pares de controles (botões, chips, campos…) cujos retângulos se sobrepõem.
pub fn overlapping_controls(output: &FullOutput) -> Vec<(String, String)> {
    let controls: Vec<NodeInfo> = nodes(output)
        .into_iter()
        .filter(|n| is_control(n.role))
        .collect();
    let name = |n: &NodeInfo| n.label.clone().unwrap_or_else(|| "?".to_owned());
    let mut pairs = Vec::new();
    for (i, a) in controls.iter().enumerate() {
        for b in &controls[i + 1..] {
            let overlap = a.rect.intersect(b.rect);
            if overlap.is_positive() && overlap.area() > 4.0 {
                pairs.push((name(a), name(b)));
            }
        }
    }
    pairs
}

/// Um `Ui` solto para testar widgets isolados.
pub struct UiHarness {
    ctx: Context,
    size: Vec2,
    events: Vec<Event>,
    palette: Palette,
}

impl UiHarness {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: new_context(),
            size: vec2(width, height),
            events: Vec::new(),
            palette: Palette::DARK,
        }
    }

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }

    pub fn press_key(&mut self, key: Key) {
        self.events.push(key_event(key, true, false));
    }

    pub fn push(&mut self, event: Event) {
        self.events.push(event);
    }

    /// Um quadro; devolve o que `add` devolveu na primeira passada.
    pub fn frame<R>(&mut self, add: impl FnOnce(&mut Ui, &Palette) -> R) -> R {
        let raw = RawInput {
            screen_rect: screen(self.size),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let palette = self.palette;
        let mut add = Some(add);
        let mut result = None;
        settled(self.ctx.run_ui(raw, |ui| {
            if let Some(add) = add.take() {
                result = Some(add(ui, &palette));
            }
        }));
        result.expect("o quadro rodou")
    }

    /// Um quadro com a saída completa (para ler a árvore do AccessKit).
    pub fn frame_output(&mut self, add: impl FnMut(&mut Ui, &Palette)) -> FullOutput {
        self.ctx.enable_accesskit();
        let raw = RawInput {
            screen_rect: screen(self.size),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let palette = self.palette;
        let mut add = add;
        settled(self.ctx.run_ui(raw, |ui| add(ui, &palette)))
    }

    /// Pressiona (este quadro) e solta (próximo) o botão do mouse em `pos`.
    pub fn click_events(&mut self, pos: Pos2, pressed: bool) {
        if pressed {
            self.events.push(Event::PointerMoved(pos));
        }
        self.events.push(press_at(pos, pressed));
    }
}

/// Contexto sem `Ui`, com o estado da janela (maximizada, geometria) controlado.
pub struct ViewportHarness {
    ctx: Context,
    viewport: ViewportInfo,
}

impl ViewportHarness {
    pub fn new() -> Self {
        let mut harness = Self {
            ctx: new_context(),
            viewport: ViewportInfo::default(),
        };
        // O primeiro quadro do egui envia o tema da janela; os testes olham os seguintes.
        harness.frame(|_| {});
        harness
    }

    pub fn set_window(&mut self, maximized: Option<bool>, rect: Rect) {
        self.viewport.maximized = maximized;
        self.viewport.inner_rect = Some(rect);
        self.viewport.outer_rect = Some(rect);
    }

    pub fn clear_window(&mut self) {
        self.viewport = ViewportInfo::default();
    }

    /// Um quadro; devolve os comandos de janela enviados nele.
    pub fn frame(&mut self, f: impl FnOnce(&Context)) -> Vec<ViewportCommand> {
        let mut raw = RawInput::default();
        raw.viewports
            .insert(ViewportId::ROOT, self.viewport.clone());
        let mut f = Some(f);
        let output = settled(self.ctx.run_pass(raw, |ctx| {
            if let Some(f) = f.take() {
                f(ctx);
            }
        }));
        output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }
}

/// `AppController` com repositórios em memória, áudio simulado e diálogos falsos.
pub fn controller() -> AppController {
    TestController::new().build()
}

/// Repositório em memória que entra em pânico ao esperar as gravações (só no
/// encerramento), marcando `reached` antes.
struct PanickingFlush<T> {
    inner: MemoryRepository<T>,
    reached: Arc<AtomicBool>,
}

impl<T> Repository<T> for PanickingFlush<T>
where
    MemoryRepository<T>: Repository<T>,
{
    fn load(&mut self) -> LoadOutcome<T> {
        self.inner.load()
    }

    fn save(&mut self, value: &T) {
        self.inner.save(value);
    }

    fn take_results(&mut self) -> Vec<SaveResult> {
        self.inner.take_results()
    }

    fn flush_blocking(&mut self, _deadline: Instant) -> bool {
        self.reached.store(true, Ordering::SeqCst);
        panic!("falha simulada ao gravar no encerramento");
    }

    fn path(&self) -> &Path {
        self.inner.path()
    }

    fn backup_path(&self) -> std::path::PathBuf {
        self.inner.backup_path()
    }

    fn serialize(&self, value: &T) -> Result<Vec<u8>, String> {
        self.inner.serialize(value)
    }
}

/// Montagem do `AppController` dos testes (histórico e arquivos protegidos; biblioteca
/// vazia, sem o exemplo).
#[derive(Default)]
pub struct TestController {
    history: PracticeLog,
    protected: Vec<FileKind>,
    /// O encerramento (`shutdown`) entra em pânico e marca esta bandeira.
    panic_on_shutdown: Option<Arc<AtomicBool>>,
    /// A contagem falada fica pronta logo (sem a dica de voz indisponível).
    voice: bool,
}

impl TestController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn history(mut self, log: PracticeLog) -> Self {
        self.history = log;
        self
    }

    /// O arquivo foi gravado por uma versão mais nova (protegido, com faixa fixa).
    pub fn protect(mut self, kind: FileKind) -> Self {
        self.protected.push(kind);
        self
    }

    /// O encerramento entra em pânico ao esperar as gravações; `reached` diz que chegou lá.
    pub fn panic_on_shutdown(mut self, reached: Arc<AtomicBool>) -> Self {
        self.panic_on_shutdown = Some(reached);
        self
    }

    /// A voz fica disponível depois da primeira consulta do controlador.
    pub fn with_voice(mut self) -> Self {
        self.voice = true;
        self
    }

    /// Leitura de um arquivo presente (protegido, se pedido).
    fn outcome<T>(&self, kind: FileKind, value: T) -> LoadOutcome<T> {
        if self.protected.contains(&kind) {
            read_only_outcome(value, ReadOnlyReason::NewerVersion)
        } else {
            LoadOutcome {
                missing: false,
                ..LoadOutcome::fresh(value)
            }
        }
    }

    /// Repositório do estado (o que entra em pânico no encerramento, se pedido).
    fn state_repository(&self, state: AppState) -> Box<dyn Repository<AppState>> {
        let inner = MemoryRepository::with_outcome(
            FileKind::State.file_name(),
            self.outcome(FileKind::State, state),
        );
        match &self.panic_on_shutdown {
            Some(reached) => Box::new(PanickingFlush {
                inner,
                reached: Arc::clone(reached),
            }),
            None => Box::new(inner),
        }
    }

    pub fn build(self) -> AppController {
        let (port, _sim) = SimulatedAudioPort::new(64);
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        let mut state = AppState::default();
        state.current.count_in = false;
        let library = SetlistLibrary::default();
        let deps = AppDeps {
            audio: Box::new(port),
            repositories: Repositories {
                settings: Box::new(MemoryRepository::with_outcome(
                    FileKind::Settings.file_name(),
                    self.outcome(FileKind::Settings, AppSettings::default()),
                )),
                state: self.state_repository(state),
                setlists: Box::new(MemoryRepository::with_outcome(
                    FileKind::Setlists.file_name(),
                    self.outcome(FileKind::Setlists, library),
                )),
                history: Box::new(MemoryRepository::with_outcome(
                    FileKind::History.file_name(),
                    self.outcome(FileKind::History, self.history.clone()),
                )),
            },
            dialogs: Box::new(FakeDialogs::default()),
            files: Box::new(FakeFiles::default()),
            exporter: Box::new(FakeExporter),
            clock: Box::new(clock),
            shell: Box::new(FakeShell::default()),
            voice: if self.voice {
                Box::new(FakeVoiceSource::new(0))
            } else {
                Box::new(NoVoice::new("sem voz nos testes"))
            },
            data_dir: PathBuf::from("C:/dados"),
            seed: 7,
        };
        AppController::new(deps, Instant::now())
    }
}

/// Histórico com sessões de nomes longos e modos variados (para testar a tabela).
pub fn sample_log() -> PracticeLog {
    use chrono::TimeZone;
    use domain::{HistoryEntry, SessionMode};
    let mut log = PracticeLog::default();
    let modes = [
        SessionMode::Free,
        SessionMode::SpeedTrainer {
            start: domain::Bpm::new(80.0),
            target: domain::Bpm::new(140.0),
        },
        SessionMode::Gap { play: 4, mute: 4 },
        SessionMode::Poly { a: 7, b: 4 },
    ];
    for (day, mode) in (17..21).zip(modes) {
        let start = chrono::FixedOffset::west_opt(3 * 3600)
            .and_then(|tz| tz.with_ymd_and_hms(2026, 11, day, 19, 30, 0).single());
        if let Some(start) = start {
            log.add(HistoryEntry {
                start,
                secs: 4500,
                item_id: None,
                exercise: "Escalas maiores em semicolcheias com acentos deslocados".to_owned(),
                mode,
                bpm_start: domain::Bpm::new(96.0),
                bpm_end: domain::Bpm::new(132.0),
                bpm_max: domain::Bpm::new(132.0),
                pulse: domain::Pulse::Figure,
                den: 4,
                run: None,
            });
        }
    }
    log
}

/// Histórico com `count` sessões curtas em novembro (para listas que rolam).
pub fn long_log(count: u32) -> PracticeLog {
    use chrono::TimeZone;
    use domain::{HistoryEntry, SessionMode};
    let mut log = PracticeLog::default();
    for i in 0..count {
        let start = chrono::FixedOffset::west_opt(3 * 3600).and_then(|tz| {
            tz.with_ymd_and_hms(2026, 11, 1 + i % 20, 8 + i / 20, 0, 0)
                .single()
        });
        if let Some(start) = start {
            log.add(HistoryEntry {
                start,
                secs: 600,
                item_id: None,
                exercise: format!("Sessão {i}"),
                mode: SessionMode::Free,
                bpm_start: domain::Bpm::new(90.0),
                bpm_end: domain::Bpm::new(100.0),
                bpm_max: domain::Bpm::new(100.0),
                pulse: domain::Pulse::Figure,
                den: 4,
                run: None,
            });
        }
    }
    log
}

/// Como [`controller`], com o histórico dado.
pub fn controller_with(history: PracticeLog) -> AppController {
    TestController::new().history(history).build()
}

/// Controlador com o preset corrente editado por `f` (cenários das telas).
pub fn controller_editing(f: impl FnOnce(&mut domain::Preset)) -> AppController {
    let mut ctl = controller();
    let now = Instant::now();
    let mut preset = ctl.view(now).preset.clone();
    f(&mut preset);
    ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
    ctl
}

/// Como [`controller_editing`], com o preset no modo `mode` (o modo só muda pelo Play:
/// toca nele e para).
pub fn controller_in(
    mode: domain::PlaybackMode,
    f: impl FnOnce(&mut domain::Preset),
) -> AppController {
    let mut ctl = controller_editing(f);
    let now = Instant::now();
    ctl.dispatch(AppAction::Play(mode), now);
    ctl.dispatch(AppAction::Stop, now);
    ctl
}

/// Valor numérico do nó com o rótulo dado (steppers e sliders).
pub fn numeric_value(output: &FullOutput, label: &str) -> Option<f64> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label) && node.numeric_value().is_some())
        .and_then(|(_, node)| node.numeric_value())
}

/// Texto do campo com o nome dado (o `value` do nó de um `TextField`).
pub fn text_value(output: &FullOutput, label: &str) -> Option<String> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.label() == Some(label) && node.role() == egui::accesskit::Role::TextInput
        })
        .and_then(|(_, node)| node.value().map(str::to_owned))
}

/// Um contexto de tela sobre `view` na tela de modo `screen_mode` (o rascunho é o preset
/// dela), para as regras do contexto sem desenhar a tela.
pub fn with_context<R>(
    view: &AppView<'_>,
    screen_mode: Option<domain::PlaybackMode>,
    f: impl FnOnce(&ScreenContext<'_, '_>) -> R,
) -> R {
    let mut draft = view.preset.clone();
    let mut settings = view.settings.clone();
    let mut actions = Vec::new();
    let mut requests = UiRequests::default();
    let ctx = ScreenContext {
        view,
        draft: &mut draft,
        settings: &mut settings,
        actions: &mut actions,
        palette: &Palette::LIGHT,
        now: Instant::now(),
        requests: &mut requests,
        pinned: false,
        screen_mode,
    };
    f(&ctx)
}

/// Cria o setlist `name` com um item por nome em `items`; devolve as referências.
pub fn add_setlist(ctl: &mut AppController, name: &str, items: &[&str]) -> Vec<ItemRef> {
    let now = Instant::now();
    ctl.dispatch(AppAction::CreateSetlist(name.to_owned()), now);
    let id = ctl
        .view(now)
        .library
        .setlists()
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.id)
        .expect("setlist criado");
    for item in items {
        ctl.dispatch(
            AppAction::SavePreset {
                name: (*item).to_owned(),
                target: SaveTarget::NewIn(Some(id)),
            },
            now,
        );
    }
    let view = ctl.view(now);
    view.library
        .setlist(id)
        .map(|s| {
            s.items
                .iter()
                .map(|i| ItemRef {
                    setlist: id,
                    item: i.id,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A moldura inteira (`Shell`) num contexto sem janela.
pub struct AppHarness {
    ctx: Context,
    pub shell: crate::shell::Shell,
    size: Vec2,
    events: Vec<Event>,
    system_theme: Option<egui::Theme>,
    /// Escala do Windows (1,0 = 100%; 1,25 e 1,5 nos testes de altura): o tamanho da
    /// janela continua em pontos, o texto é diagramado em pixels físicos.
    pixels_per_point: f32,
    /// A janela está minimizada (`None`: o “Windows” não informa).
    minimized: Option<bool>,
    /// A janela tem o foco (`None`: o “Windows” não informa).
    focused: Option<bool>,
}

impl AppHarness {
    /// O contexto começa sem o tema do app: a moldura o aplica, como no app real. A escada
    /// de repinturas de quando a janela aparece (V6-2) fica vazia: o tempo real dos testes
    /// não anda e ela só manteria os quadros acordados ([`Self::with_present_settle`] a
    /// liga).
    pub fn new(controller: AppController, size: Vec2) -> Self {
        Self::with_settle(controller, size, PresentSettle::new(&[]))
    }

    /// Como [`Self::new`], com a escada de repinturas do app.
    pub fn with_present_settle(controller: AppController, size: Vec2) -> Self {
        Self::with_settle(controller, size, PresentSettle::default())
    }

    fn with_settle(controller: AppController, size: Vec2, settle: PresentSettle) -> Self {
        let ctx = bare_context();
        ctx.enable_accesskit();
        let shell = crate::shell::Shell::with_settle(controller, &ctx, settle);
        Self {
            ctx,
            shell,
            size,
            events: Vec::new(),
            system_theme: None,
            pixels_per_point: 1.0,
            minimized: None,
            focused: None,
        }
    }

    /// Estado de minimizada que o “Windows” informa nos próximos quadros.
    pub fn set_minimized(&mut self, minimized: Option<bool>) {
        self.minimized = minimized;
    }

    /// Estado de foco que o “Windows” informa nos próximos quadros.
    pub fn set_focused(&mut self, focused: Option<bool>) {
        self.focused = focused;
    }

    /// Escala do Windows nos próximos quadros (125% = 1,25).
    pub fn set_pixels_per_point(&mut self, pixels_per_point: f32) {
        self.pixels_per_point = pixels_per_point;
    }

    /// Tema que o “Windows” informa nos próximos quadros.
    pub fn set_system_theme(&mut self, theme: Option<egui::Theme>) {
        self.system_theme = theme;
    }

    /// Envia uma ação direto ao controlador (preparação do teste).
    pub fn dispatch(&mut self, action: AppAction, now: Instant) {
        self.shell.controller_mut().dispatch(action, now);
    }

    pub fn ctx(&self) -> &Context {
        &self.ctx
    }

    pub fn push(&mut self, event: Event) {
        self.events.push(event);
    }

    /// Um quadro completo: gancho de entrada, lógica e interface (como o eframe faz).
    pub fn frame(&mut self) -> FullOutput {
        let mut raw = RawInput {
            screen_rect: screen(self.size),
            events: std::mem::take(&mut self.events),
            system_theme: self.system_theme,
            ..Default::default()
        };
        raw.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                native_pixels_per_point: Some(self.pixels_per_point),
                minimized: self.minimized,
                focused: self.focused,
                ..ViewportInfo::default()
            },
        );
        self.shell.raw_input_hook(&self.ctx, &mut raw);
        let shell = &mut self.shell;
        settled(self.ctx.run_ui(raw, |ui| {
            shell.logic(ui.ctx());
            shell.ui(ui);
        }))
    }

    /// Quadros até o layout assentar (medidas do cabeçalho, barras de rolagem surgindo):
    /// para quando o egui não pede outro quadro imediato (no máximo 40).
    pub fn settle(&mut self) -> FullOutput {
        let mut out = self.frame();
        for _ in 0..40 {
            let idle = out
                .viewport_output
                .get(&ViewportId::ROOT)
                .is_some_and(|v| v.repaint_delay > std::time::Duration::from_millis(100));
            if idle {
                break;
            }
            out = self.frame();
        }
        out
    }

    /// Arrasta com o botão esquerdo de `from` até `to` (em passos) e solta.
    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.hold_drag(from, to);
        self.release(to);
    }

    /// Pressiona em `from` e arrasta até `to` sem soltar; devolve o último quadro (com a
    /// marca de inserção desenhada).
    pub fn hold_drag(&mut self, from: Pos2, to: Pos2) -> FullOutput {
        self.events.push(Event::PointerMoved(from));
        self.events.push(press_at(from, true));
        let mut out = self.frame();
        for step in 1..=4 {
            #[allow(clippy::cast_precision_loss)]
            let t = step as f32 / 4.0;
            self.events.push(Event::PointerMoved(from.lerp(to, t)));
            out = self.frame();
        }
        out
    }

    /// Solta o botão em `pos` (fim de um [`Self::hold_drag`]).
    pub fn release(&mut self, pos: Pos2) {
        self.events.push(press_at(pos, false));
        self.frame();
        self.frame();
    }

    /// Clica no centro de `rect` segurando o botão por `frames` quadros (como um clique real,
    /// que pode cruzar vários quadros) e devolve a saída do quadro seguinte.
    pub fn click_held(&mut self, rect: Rect, frames: usize) -> FullOutput {
        let pos = rect.center();
        self.events.push(Event::PointerMoved(pos));
        self.events.push(press_at(pos, true));
        for _ in 0..frames {
            self.frame();
        }
        self.events.push(press_at(pos, false));
        self.frame();
        self.frame()
    }

    /// Pressiona e solta `key` (um quadro entre os dois) e espera a tela assentar.
    pub fn press(&mut self, key: Key) -> FullOutput {
        self.push(key_event(key, true, false));
        self.frame();
        self.push(key_event(key, false, false));
        self.settle()
    }

    /// Põe o foco do teclado no controle `label` da tela (como o Tab até ele) e devolve o
    /// quadro assentado com ele focado.
    pub fn focus(&mut self, label: &str) -> FullOutput {
        let out = self.settle();
        let ids = node_ids_labeled(&out, label);
        assert_eq!(ids.len(), 1, "{label}");
        self.push(focus_request(ids[0]));
        let out = self.settle();
        assert_eq!(focused_label(&out).as_deref(), Some(label));
        out
    }

    /// Clica no centro de `rect` (pressiona num quadro, solta no outro) e devolve a saída
    /// do quadro seguinte.
    pub fn click(&mut self, rect: Rect) -> FullOutput {
        let pos = rect.center();
        self.events.push(Event::PointerMoved(pos));
        self.events.push(press_at(pos, true));
        self.frame();
        self.events.push(press_at(pos, false));
        self.frame();
        self.frame()
    }
}

/// Ajustes da leitura de um quadro (estados difíceis de produzir com o áudio simulado).
#[derive(Clone, Debug, Default)]
pub struct ViewTweak {
    pub playing: Option<bool>,
    pub visual: Option<VisualState>,
    /// O treinador controla o BPM (tocando com ele ligado).
    pub trainer_locked: Option<bool>,
    /// Fase da saída de áudio; fora de `Ready`, sem stream e sem a voz, como no
    /// controlador (a voz só entra num stream aberto).
    pub audio_phase: Option<AudioPhase>,
}

impl ViewTweak {
    fn apply<'a>(&'a self, view: &mut AppView<'a>) {
        if let Some(playing) = self.playing {
            view.playing = playing;
        }
        if let Some(locked) = self.trainer_locked {
            view.trainer_locked = locked;
        }
        if let Some(visual) = &self.visual {
            view.visual = visual;
        }
        if let Some(phase) = &self.audio_phase {
            view.audio_phase = phase;
            if !matches!(phase, AudioPhase::Ready) {
                view.stream = None;
                view.voice_available = false;
            }
        }
    }
}

/// Qual tela da barra lateral é um tipo de tela nos testes (`None`: o compacto), para o
/// modo do Play dela chegar ao contexto como na moldura (`ScreenId::play_mode`, U11-7).
pub trait ScreenKind {
    const ID: Option<ScreenId>;
}

/// Uma tela sozinha num `Ui` solto, com um controlador de verdade e uma leitura que o
/// teste pode ajustar (tocando, posição do compasso…). Os rascunhos seguem a regra da
/// moldura ([`Drafts`]): uma edição da tela vira `EditPreset`/`EditSettings` nas ações do
/// quadro (U6-14).
pub struct ScreenHarness<S> {
    pub ui: UiHarness,
    pub ctl: AppController,
    pub screen: S,
    /// Pedidos à moldura feitos no último quadro.
    pub requests: UiRequests,
    drafts: Drafts,
}

impl<S: Screen + ScreenKind> ScreenHarness<S> {
    pub fn new(ctl: AppController, screen: S, width: f32, height: f32) -> Self {
        Self {
            ui: UiHarness::new(width, height),
            ctl,
            screen,
            requests: UiRequests::default(),
            drafts: Drafts::default(),
        }
    }

    /// Um quadro com a leitura do controlador; devolve as ações pedidas (sem despachar).
    pub fn frame(&mut self) -> Vec<AppAction> {
        self.frame_with(&ViewTweak::default()).0
    }

    /// Um quadro com a leitura ajustada; devolve as ações e a saída completa.
    pub fn frame_with(&mut self, tweak: &ViewTweak) -> (Vec<AppAction>, FullOutput) {
        let Self {
            ui,
            ctl,
            screen,
            requests: last,
            drafts,
        } = self;
        let now = Instant::now();
        let mut actions = Vec::new();
        *last = UiRequests::default();
        let out = ui.frame_output(|ui, p| {
            let mut view = ctl.view(now);
            tweak.apply(&mut view);
            drafts.sync(&view);
            let mut requests = UiRequests::default();
            let mut sctx = ScreenContext {
                view: &view,
                draft: &mut drafts.preset,
                settings: &mut drafts.settings,
                actions: &mut actions,
                palette: p,
                now,
                requests: &mut requests,
                pinned: false,
                screen_mode: S::ID.and_then(ScreenId::play_mode),
            };
            screen.show(ui, &mut sctx);
            drafts.take_edits(&view, &mut actions);
            *last = requests;
        });
        (actions, out)
    }

    /// Clica no centro de `rect` (pressiona num quadro, solta no seguinte); devolve as
    /// ações dos dois quadros (os pedidos à moldura ficam em `requests`).
    pub fn click(&mut self, rect: Rect) -> Vec<AppAction> {
        self.ui.click_events(rect.center(), true);
        let mut actions = self.frame();
        self.ui.click_events(rect.center(), false);
        actions.extend(self.frame());
        actions
    }

    pub fn dispatch(&mut self, actions: Vec<AppAction>) {
        for action in actions {
            self.ctl.dispatch(action, Instant::now());
        }
    }
}
