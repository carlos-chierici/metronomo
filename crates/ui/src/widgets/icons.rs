//! Ícones de traço desenhados com o `Painter` (sem arquivos de imagem).
//!
//! Cada ícone é uma lista de primitivas numa grade 24×24; `paint` só as escala.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Metronome,
    Trainer,
    Poly,
    List,
    Clock,
    Sliders,
    Compact,
    Play,
    Stop,
    Prev,
    Next,
    Pin,
    Expand,
    Speaker,
    Plus,
    Minus,
    Up,
    Down,
    Pencil,
    Close,
    Trash,
    Warning,
}

type P = (f32, f32);

/// Primitiva de desenho na grade 24×24.
enum Part {
    /// Linha poligonal com o traço do ícone.
    Line(&'static [P]),
    /// Circunferência (centro, raio).
    Ring(P, f32),
    /// Ponto cheio (centro, raio).
    Dot(P, f32),
    /// Retângulo só com contorno (cantos, raio do canto).
    Frame(P, P, f32),
    /// Retângulo cheio (cantos, raio do canto).
    Block(P, P, f32),
    /// Polígono convexo cheio.
    Fill(&'static [P]),
}

const METRONOME: &[Part] = &[
    Part::Line(&[
        (8.0, 21.0),
        (16.0, 21.0),
        (13.5, 3.0),
        (10.5, 3.0),
        (8.0, 21.0),
    ]),
    Part::Line(&[(12.0, 16.0), (17.0, 7.0)]),
];
const TRAINER: &[Part] = &[
    Part::Line(&[(3.0, 17.0), (9.0, 11.0), (13.0, 15.0), (21.0, 7.0)]),
    Part::Line(&[(14.0, 7.0), (21.0, 7.0), (21.0, 14.0)]),
];
const POLY: &[Part] = &[Part::Ring((12.0, 12.0), 9.0), Part::Ring((12.0, 12.0), 4.0)];
const LIST: &[Part] = &[
    Part::Line(&[(9.0, 6.0), (21.0, 6.0)]),
    Part::Line(&[(9.0, 12.0), (21.0, 12.0)]),
    Part::Line(&[(9.0, 18.0), (21.0, 18.0)]),
    Part::Dot((4.5, 6.0), 1.3),
    Part::Dot((4.5, 12.0), 1.3),
    Part::Dot((4.5, 18.0), 1.3),
];
const CLOCK: &[Part] = &[
    Part::Ring((12.0, 13.0), 8.0),
    Part::Line(&[(12.0, 9.0), (12.0, 13.0), (14.5, 15.5)]),
    Part::Line(&[(9.0, 2.5), (15.0, 2.5)]),
];
const SLIDERS: &[Part] = &[
    Part::Line(&[(4.0, 6.0), (13.0, 6.0)]),
    Part::Line(&[(17.0, 6.0), (20.0, 6.0)]),
    Part::Line(&[(4.0, 12.0), (7.0, 12.0)]),
    Part::Line(&[(11.0, 12.0), (20.0, 12.0)]),
    Part::Line(&[(4.0, 18.0), (15.0, 18.0)]),
    Part::Line(&[(19.0, 18.0), (20.0, 18.0)]),
    Part::Ring((15.0, 6.0), 2.0),
    Part::Ring((9.0, 12.0), 2.0),
    Part::Ring((17.0, 18.0), 2.0),
];
const COMPACT: &[Part] = &[
    Part::Frame((3.0, 4.0), (21.0, 20.0), 2.0),
    Part::Block((12.0, 12.0), (19.0, 18.0), 1.0),
];
const PLAY: &[Part] = &[Part::Fill(&[(8.0, 5.0), (19.5, 12.0), (8.0, 19.0)])];
const STOP: &[Part] = &[Part::Block((6.0, 6.0), (18.0, 18.0), 2.0)];
const PREV: &[Part] = &[Part::Line(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)])];
const NEXT: &[Part] = &[Part::Line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)])];
const PIN: &[Part] = &[
    Part::Line(&[(12.0, 17.0), (12.0, 22.0)]),
    Part::Line(&[
        (9.0, 3.0),
        (15.0, 3.0),
        (14.0, 9.0),
        (17.0, 13.0),
        (7.0, 13.0),
        (10.0, 9.0),
        (9.0, 3.0),
    ]),
];
const EXPAND: &[Part] = &[
    Part::Line(&[(15.0, 3.0), (21.0, 3.0), (21.0, 9.0)]),
    Part::Line(&[(9.0, 21.0), (3.0, 21.0), (3.0, 15.0)]),
    Part::Line(&[(21.0, 3.0), (14.0, 10.0)]),
    Part::Line(&[(3.0, 21.0), (10.0, 14.0)]),
];
const SPEAKER: &[Part] = &[
    Part::Line(&[
        (11.0, 5.0),
        (6.0, 9.0),
        (3.0, 9.0),
        (3.0, 15.0),
        (6.0, 15.0),
        (11.0, 19.0),
        (11.0, 5.0),
    ]),
    Part::Line(&[(15.5, 8.5), (17.0, 12.0), (15.5, 15.5)]),
];
const PLUS: &[Part] = &[
    Part::Line(&[(12.0, 5.0), (12.0, 19.0)]),
    Part::Line(&[(5.0, 12.0), (19.0, 12.0)]),
];
const MINUS: &[Part] = &[Part::Line(&[(5.0, 12.0), (19.0, 12.0)])];
const UP: &[Part] = &[Part::Line(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)])];
const DOWN: &[Part] = &[Part::Line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)])];
const PENCIL: &[Part] = &[Part::Line(&[
    (4.0, 20.0),
    (5.0, 15.0),
    (16.0, 4.0),
    (20.0, 8.0),
    (9.0, 19.0),
    (4.0, 20.0),
])];
const CLOSE: &[Part] = &[
    Part::Line(&[(6.0, 6.0), (18.0, 18.0)]),
    Part::Line(&[(18.0, 6.0), (6.0, 18.0)]),
];

const TRASH: &[Part] = &[
    Part::Line(&[(4.0, 6.5), (20.0, 6.5)]),
    Part::Line(&[(9.5, 6.5), (10.0, 3.5), (14.0, 3.5), (14.5, 6.5)]),
    Part::Line(&[(6.5, 6.5), (7.5, 20.5), (16.5, 20.5), (17.5, 6.5)]),
    Part::Line(&[(10.0, 10.5), (10.0, 17.0)]),
    Part::Line(&[(14.0, 10.5), (14.0, 17.0)]),
];
const WARNING: &[Part] = &[
    Part::Line(&[(12.0, 3.0), (22.0, 20.5), (2.0, 20.5), (12.0, 3.0)]),
    Part::Line(&[(12.0, 9.5), (12.0, 14.5)]),
    Part::Dot((12.0, 17.5), 1.3),
];

impl Icon {
    fn parts(self) -> &'static [Part] {
        match self {
            Self::Metronome => METRONOME,
            Self::Trainer => TRAINER,
            Self::Poly => POLY,
            Self::List => LIST,
            Self::Clock => CLOCK,
            Self::Sliders => SLIDERS,
            Self::Compact => COMPACT,
            Self::Play => PLAY,
            Self::Stop => STOP,
            Self::Prev => PREV,
            Self::Next => NEXT,
            Self::Pin => PIN,
            Self::Expand => EXPAND,
            Self::Speaker => SPEAKER,
            Self::Plus => PLUS,
            Self::Minus => MINUS,
            Self::Up => UP,
            Self::Down => DOWN,
            Self::Pencil => PENCIL,
            Self::Close => CLOSE,
            Self::Trash => TRASH,
            Self::Warning => WARNING,
        }
    }

    /// Desenha o ícone (grade 24×24) dentro de `rect`.
    pub fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
        let grid = Grid::fit(rect);
        let stroke = Stroke::new((1.8 * grid.scale).max(1.2), color);
        for part in self.parts() {
            grid.paint(painter, part, stroke, color);
        }
    }
}

/// Transformação da grade 24×24 para a tela.
struct Grid {
    origin: Pos2,
    scale: f32,
}

impl Grid {
    fn fit(rect: Rect) -> Self {
        let scale = rect.width().min(rect.height()) / 24.0;
        Self {
            origin: rect.center() - vec2(12.0 * scale, 12.0 * scale),
            scale,
        }
    }

    fn at(&self, (x, y): P) -> Pos2 {
        self.origin + vec2(x * self.scale, y * self.scale)
    }

    fn rect(&self, a: P, b: P) -> Rect {
        Rect::from_min_max(self.at(a), self.at(b))
    }

    fn radius(&self, r: f32) -> CornerRadius {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let r = (r * self.scale).round().clamp(0.0, 255.0) as u8;
        CornerRadius::same(r)
    }

    fn paint(&self, painter: &Painter, part: &Part, stroke: Stroke, color: Color32) {
        match part {
            Part::Line(points) => {
                painter.add(Shape::line(
                    points.iter().map(|p| self.at(*p)).collect(),
                    stroke,
                ));
            }
            Part::Ring(c, r) => {
                painter.circle_stroke(self.at(*c), r * self.scale, stroke);
            }
            Part::Dot(c, r) => {
                painter.circle_filled(self.at(*c), r * self.scale, color);
            }
            Part::Frame(a, b, r) => {
                painter.rect_stroke(
                    self.rect(*a, *b),
                    self.radius(*r),
                    stroke,
                    StrokeKind::Middle,
                );
            }
            Part::Block(a, b, r) => {
                painter.rect_filled(self.rect(*a, *b), self.radius(*r), color);
            }
            Part::Fill(points) => {
                painter.add(Shape::convex_polygon(
                    points.iter().map(|p| self.at(*p)).collect(),
                    color,
                    Stroke::NONE,
                ));
            }
        }
    }
}
