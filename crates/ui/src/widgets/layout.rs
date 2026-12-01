//! Layouts das telas: colunas fixas, duas colunas responsivas, grade de cards, cards da
//! mesma linha com a mesma altura e a altura que sobra na janela.

use std::fmt::Debug;
use std::hash::Hash;

use egui::{Align, Id, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

/// Espaço entre colunas e entre cards lado a lado.
pub const COLUMN_GAP: f32 = 16.0;

/// Largura mínima da coluna da esquerda no layout de duas colunas (fonte única da regra
/// de quebra: abaixo disso, a tela vira uma coluna).
pub const MIN_LEFT: f32 = 560.0;

/// Colunas lado a lado com larguras fixas. Cada coluna fica presa ao próprio retângulo
/// (com recorte), então conteúdo largo nunca empurra a vizinha.
pub fn fixed_columns(ui: &mut Ui, widths: &[f32], gap: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let top = ui.cursor().min;
    let mut x = top.x;
    let mut bottom = top.y;
    for (i, w) in widths.iter().copied().enumerate() {
        let rect = Rect::from_min_size(pos2(x, top.y), vec2(w, f32::INFINITY));
        let builder = UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min));
        let response = ui.scope_builder(builder, |ui| {
            ui.set_width(w);
            let column = Rect::from_min_max(
                pos2(x - 4.0, f32::NEG_INFINITY),
                pos2(x + w + 4.0, f32::INFINITY),
            );
            ui.set_clip_rect(ui.clip_rect().intersect(column));
            add(ui, i);
        });
        bottom = bottom.max(response.response.rect.bottom());
        x += w + gap;
    }
    ui.allocate_rect(
        Rect::from_min_max(top, pos2(x - gap, bottom)),
        Sense::hover(),
    );
}

/// Coluna do layout de duas colunas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Cabem duas colunas (a da esquerda com pelo menos [`MIN_LEFT`])?
pub fn two_columns_fit(available: f32, right_width: f32) -> bool {
    available - right_width - COLUMN_GAP >= MIN_LEFT
}

/// Layout de duas colunas que vira uma em janelas estreitas (`add` é chamado uma vez por coluna).
pub fn columns(ui: &mut Ui, right_width: f32, mut add: impl FnMut(&mut Ui, Side)) {
    let avail = ui.available_width();
    if two_columns_fit(avail, right_width) {
        let left_w = avail - right_width - COLUMN_GAP;
        fixed_columns(ui, &[left_w, right_width], COLUMN_GAP, |ui, i| {
            add(ui, if i == 0 { Side::Left } else { Side::Right });
        });
    } else {
        add(ui, Side::Left);
        ui.add_space(COLUMN_GAP);
        add(ui, Side::Right);
    }
}

/// Altura igual para cards da mesma linha: guarda a maior altura natural do conteúdo
/// medida neste quadro e a devolve como altura mínima no seguinte (a linha acompanha o
/// conteúdo, que pode crescer ou diminuir).
pub struct EqualHeights {
    id: Id,
    target: f32,
    tallest: f32,
}

impl EqualHeights {
    pub fn begin(ui: &Ui, id_salt: impl Hash + Debug) -> Self {
        let id = ui.scope_id().with(("altura-igual", id_salt));
        Self {
            id,
            target: ui.data(|d| d.get_temp(id)).unwrap_or(0.0),
            tallest: 0.0,
        }
    }

    /// Altura mínima do conteúdo de cada card neste quadro.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Registra a altura natural do conteúdo de um card.
    pub fn measure(&mut self, natural: f32) {
        self.tallest = self.tallest.max(natural);
    }

    /// Guarda a maior altura para o próximo quadro (e pede outro se ela mudou).
    pub fn finish(self, ui: &Ui) {
        if (self.tallest - self.target).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(self.id, self.tallest));
            ui.ctx().request_repaint();
        }
    }
}

/// Como [`columns`], com os dois cards da mesma altura quando lado a lado. `add` recebe a
/// altura mínima do conteúdo e devolve a altura natural dele.
pub fn columns_equal(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    right_width: f32,
    mut add: impl FnMut(&mut Ui, Side, f32) -> f32,
) {
    let mut heights = EqualHeights::begin(ui, id_salt);
    let side_by_side = two_columns_fit(ui.available_width(), right_width);
    let target = if side_by_side { heights.target() } else { 0.0 };
    columns(ui, right_width, |ui, side| {
        heights.measure(add(ui, side, target));
    });
    if side_by_side {
        heights.finish(ui);
    }
}

/// Fundo da área visível da página rolável com a rolagem no topo. A moldura o registra no
/// início do conteúdo rolável de cada quadro; ele acompanha o conteúdo (desce e sobe com a
/// rolagem), então a distância até o cursor não muda quando a página rola.
pub struct PageViewport;

impl PageViewport {
    fn id() -> Id {
        Id::unique("pagina-fundo-visivel")
    }

    /// Roda `add` (o conteúdo rolável da página, cujo `ui` começa no topo do conteúdo e
    /// recorta na área visível) com o fundo registrado; tira o registro no fim.
    pub fn scope<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let bottom = ui.cursor().top() + ui.clip_rect().height();
        ui.data_mut(|d| d.insert_temp(Self::id(), bottom));
        let inner = add(ui);
        ui.data_mut(|d| d.remove::<f32>(Self::id()));
        inner
    }

    /// O fundo registrado neste quadro (fora de [`Self::scope`], nenhum).
    fn bottom(ui: &Ui) -> Option<f32> {
        ui.data(|d| d.get_temp(Self::id()))
    }
}

/// Altura que sobra na área visível abaixo do cursor, descontando `reserve` (o que ainda
/// vem depois, como a borda do card), e nunca menor que `min`. Dentro da página rolável a
/// conta é a da página sem rolagem ([`PageViewport`]): rolar a página não estica uma lista
/// que usa esta altura (e o que vem depois dela continua alcançável).
pub fn remaining_height(ui: &Ui, reserve: f32, min: f32) -> f32 {
    let bottom = PageViewport::bottom(ui).unwrap_or_else(|| ui.clip_rect().bottom());
    (bottom - ui.cursor().top() - reserve).max(min)
}

/// Quantos cards de largura mínima `min_width` cabem por linha (4, 2 ou 1).
pub fn cards_per_row(available: f32, count: usize, min_width: f32, gap: f32) -> usize {
    let fits = |n: usize| {
        #[allow(clippy::cast_precision_loss)]
        let n_f = n as f32;
        n_f * min_width + (n_f - 1.0) * gap <= available
    };
    if fits(count) {
        count
    } else if count > 1 && fits(count.div_ceil(2)) {
        count.div_ceil(2)
    } else {
        1
    }
}

/// Grade de cards de mesma largura: todos numa linha ou quebrados em linhas de metade, e
/// os cards de cada linha com a mesma altura. `add(ui, índice, altura mínima)` devolve a
/// altura natural do conteúdo do card.
pub fn card_grid(
    ui: &mut Ui,
    id_salt: impl Hash + Debug + Copy,
    count: usize,
    min_width: f32,
    mut add: impl FnMut(&mut Ui, usize, f32) -> f32,
) {
    let gap = ui.spacing().item_spacing.x;
    let per_row = cards_per_row(ui.available_width(), count, min_width, gap);
    let mut index = 0;
    while index < count {
        let row = per_row.min(count - index);
        let mut heights = EqualHeights::begin(ui, (id_salt, index));
        let target = heights.target();
        ui.columns(per_row, |cols| {
            for (offset, col) in cols.iter_mut().take(row).enumerate() {
                heights.measure(add(col, index + offset, target));
            }
        });
        heights.finish(ui);
        index += row;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_columns_need_the_left_minimum() {
        assert!(two_columns_fit(MIN_LEFT + COLUMN_GAP + 340.0, 340.0));
        assert!(!two_columns_fit(MIN_LEFT + COLUMN_GAP + 339.0, 340.0));
    }

    #[test]
    fn cards_break_into_two_by_two() {
        assert_eq!(cards_per_row(1000.0, 4, 220.0, 8.0), 4);
        assert_eq!(cards_per_row(700.0, 4, 220.0, 8.0), 2);
        assert_eq!(cards_per_row(300.0, 4, 220.0, 8.0), 1);
    }
}
