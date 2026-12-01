//! Tabelas desenhadas: colunas com largura mínima real, uma coluna flexível e rolagem
//! horizontal quando a área é mais estreita que a soma das colunas.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Color32, FontId, Painter, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, font};
use crate::widgets::hover::hover_hint;

/// Espaço horizontal entre células.
pub const CELL_SPACING: f32 = 8.0;

/// Uma coluna: título (já em caixa alta), largura (mínima, se flexível) e alinhamento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub title: &'static str,
    pub width: f32,
    pub flex: bool,
    pub align: Align,
}

impl Column {
    pub const fn fixed(title: &'static str, width: f32, align: Align) -> Self {
        Self {
            title,
            width,
            flex: false,
            align,
        }
    }

    pub const fn flex(title: &'static str, min_width: f32) -> Self {
        Self {
            title,
            width: min_width,
            flex: true,
            align: Align::Min,
        }
    }
}

/// Texto de uma célula, com uma segunda linha menor opcional (p.ex. o resumo das
/// rotinas sob o nome).
#[derive(Clone, Debug, PartialEq)]
pub struct Cell<'a> {
    pub text: &'a str,
    pub font: FontId,
    pub color: Color32,
    pub detail: Option<&'a str>,
}

impl<'a> Cell<'a> {
    /// Célula de uma linha só.
    pub fn plain(text: &'a str, font: FontId, color: Color32) -> Self {
        Self {
            text,
            font,
            color,
            detail: None,
        }
    }
}

/// Tamanho do texto dos títulos das colunas.
pub const HEADER_SIZE: f32 = 11.0;

/// Cor e fonte da segunda linha das células.
const DETAIL_SIZE: f32 = 11.0;

/// Definição da tabela (colunas e largura fixa depois das células, p.ex. botões).
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    columns: &'a [Column],
    trailing: f32,
}

/// Larguras resolvidas para a área disponível.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    flex: f32,
}

impl<'a> Table<'a> {
    pub const fn new(columns: &'a [Column], trailing: f32) -> Self {
        Self { columns, trailing }
    }

    fn spacing_total(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let gaps = self.columns.len().saturating_sub(1) as f32;
        gaps * CELL_SPACING
    }

    fn fixed_total(&self) -> f32 {
        self.columns
            .iter()
            .filter(|c| !c.flex)
            .map(|c| c.width)
            .sum()
    }

    fn flex_min(&self) -> f32 {
        self.columns
            .iter()
            .filter(|c| c.flex)
            .map(|c| c.width)
            .sum()
    }

    /// Largura das células (sem a parte fixa do fim).
    pub fn cells_min_width(&self) -> f32 {
        self.fixed_total() + self.flex_min() + self.spacing_total()
    }

    /// Parte fixa depois das células, com o espaço que a separa delas.
    fn trailing_total(&self) -> f32 {
        if self.trailing > 0.0 {
            self.trailing + CELL_SPACING
        } else {
            0.0
        }
    }

    /// Largura mínima real da linha inteira.
    pub fn min_width(&self) -> f32 {
        self.cells_min_width() + self.trailing_total()
    }

    /// Largura da linha inteira com a coluna flexível resolvida.
    pub fn row_width(&self, r: Resolved) -> f32 {
        self.cells_width(r) + self.trailing_total()
    }

    /// Distribui a sobra para a coluna flexível.
    pub fn resolve(&self, available: f32) -> Resolved {
        let extra = (available - self.min_width()).max(0.0);
        Resolved {
            flex: self.flex_min() + extra,
        }
    }

    fn width(column: &Column, r: Resolved) -> f32 {
        if column.flex { r.flex } else { column.width }
    }

    /// Largura das células com a coluna flexível resolvida.
    pub fn cells_width(&self, r: Resolved) -> f32 {
        self.fixed_total() + r.flex + self.spacing_total()
    }

    /// Mostra a tabela; rola na horizontal se a área for menor que a largura mínima.
    pub fn show(&self, ui: &mut Ui, id_salt: &str, add: impl FnOnce(&mut Ui, Resolved)) {
        let available = ui.available_width();
        if available >= self.min_width() {
            add(ui, self.resolve(available));
        } else {
            let resolved = self.resolve(self.min_width());
            egui::ScrollArea::horizontal()
                .id_salt(("tabela", id_salt))
                .auto_shrink([false, true])
                .show(ui, |ui| add(ui, resolved));
        }
    }

    /// Linha de títulos, discreta (texto terciário pequeno e um fio embaixo).
    pub fn header(&self, ui: &mut Ui, p: &Palette, r: Resolved) {
        let (rect, _) = ui.allocate_exact_size(vec2(self.row_width(r), 22.0), Sense::hover());
        let mut x = rect.left();
        for column in self.columns {
            let w = Self::width(column, r);
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height() - 4.0));
            paint_text(
                ui.painter(),
                cell,
                column.title,
                font(HEADER_SIZE),
                p.text3,
                column.align,
            );
            x += w + CELL_SPACING;
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            egui::Stroke::new(1.0, p.border),
        );
    }

    /// Pinta as células numa faixa já alocada (a segunda linha em texto terciário);
    /// devolve se algum texto foi cortado com “…” (para [`full_text_hint`]).
    pub fn paint_cells(
        &self,
        painter: &Painter,
        p: &Palette,
        rect: Rect,
        r: Resolved,
        cells: &[Cell<'_>],
    ) -> bool {
        let mut cut = false;
        let mut x = rect.left();
        for (column, cell) in self.columns.iter().zip(cells) {
            let w = Self::width(column, r);
            let area = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            let (main, detail) = match cell.detail {
                Some(_) => {
                    let (top, bottom) = area
                        .shrink2(vec2(0.0, 4.0))
                        .split_top_bottom_at_fraction(0.55);
                    (top, Some(bottom))
                }
                None => (area, None),
            };
            cut |= paint_text(
                painter,
                main,
                cell.text,
                cell.font.clone(),
                cell.color,
                column.align,
            );
            if let (Some(text), Some(area)) = (cell.detail, detail) {
                cut |= paint_text(
                    painter,
                    area,
                    text,
                    font(DETAIL_SIZE),
                    p.text3,
                    column.align,
                );
            }
            x += w + CELL_SPACING;
        }
        cut
    }

    /// Linha só de leitura, com o texto completo para o leitor de tela e, com alguma
    /// célula cortada, no hover ([`full_text_hint`]).
    pub fn row(
        &self,
        ui: &mut Ui,
        p: &Palette,
        r: Resolved,
        height: f32,
        cells: &[Cell<'_>],
        accessible: &str,
    ) -> Response {
        let (rect, response) =
            ui.allocate_exact_size(vec2(self.cells_width(r), height), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Row, true, accessible));
        let cut = ui.is_rect_visible(rect) && self.paint_cells(ui.painter(), p, rect, r, cells);
        full_text_hint(response, cut, accessible)
    }
}

/// Linha de tabela com alguma célula cortada (regra única das linhas, U10-5; também o
/// card de setlist, U11-4): o texto completo (`accessible`, o nome da linha ou do card)
/// aparece no hover; sem corte, nada.
pub fn full_text_hint(response: Response, cut: bool, accessible: &str) -> Response {
    if cut {
        hover_hint(response, accessible, accessible)
    } else {
        response
    }
}

/// Texto numa linha, cortado com “…” se não couber; devolve se foi cortado.
pub fn paint_text(
    painter: &Painter,
    area: Rect,
    text: &str,
    font: FontId,
    color: Color32,
    align: Align,
) -> bool {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(area.width().max(1.0));
    let galley = painter.layout_job(job);
    let cut = galley.elided;
    let size = galley.size();
    let x = match align {
        Align::Min => area.left(),
        Align::Center => area.center().x - size.x / 2.0,
        Align::Max => area.right() - size.x,
    };
    painter.galley(pos2(x, area.center().y - size.y / 2.0), galley, color);
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMNS: [Column; 3] = [
        Column::fixed("#", 28.0, Align::Center),
        Column::flex("Nome", 100.0),
        Column::fixed("BPM", 44.0, Align::Center),
    ];

    #[test]
    fn min_width_is_the_real_sum() {
        let table = Table::new(&COLUMNS, 68.0);
        assert!((table.min_width() - (28.0 + 100.0 + 44.0 + 2.0 * 8.0 + 68.0 + 8.0)).abs() < 0.01);
        let r = table.resolve(table.min_width() + 50.0);
        assert!(
            (r.flex - 150.0).abs() < 0.01,
            "a sobra vai para a coluna flexível"
        );
        assert!(
            (table.resolve(10.0).flex - 100.0).abs() < 0.01,
            "nunca abaixo do mínimo"
        );
    }
}
