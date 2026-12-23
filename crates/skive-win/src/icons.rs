use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1Factory, ID2D1RenderTarget, ID2D1StrokeStyle, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows_numerics::Vector2;

#[derive(Debug, Clone, Copy)]
pub enum IconKind {
    NotchBars,
    Refresh,
    Settings,
    Back,
    Pin(bool),
    Check,
    CheckCircle,
    Clock,
    Hourglass,
    Warning,
    Plus,
    ChevronUpDown,
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub unsafe fn draw_icon(
    factory: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    brush: &ID2D1Brush,
    stroke: &ID2D1StrokeStyle,
    kind: IconKind,
    cx: f32,
    cy: f32,
    size: f32,
) {
    let s = size / 16.0;
    let ox = cx - size * 0.5;
    let oy = cy - size * 0.5;
    let sw = (1.5 * s).max(1.05);

    let pt = |px: f32, py: f32| v(ox + px * s, oy + py * s);

    match kind {
        IconKind::NotchBars => {
            let widths = 2.6 * s;
            let bars = [(2.5, 4.0, 9.5), (6.7, 2.0, 11.5), (10.9, 6.0, 7.5)];
            for (bx, by, bh) in bars {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + bx * s,
                        top: oy + by * s,
                        right: ox + bx * s + widths,
                        bottom: oy + (by + bh) * s,
                    },
                    radiusX: widths * 0.5,
                    radiusY: widths * 0.5,
                };
                rt.FillRoundedRectangle(&rr, brush);
            }
        }
        IconKind::Refresh => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    let r = 5.2;
                    let steps = 14;
                    let start_a = -0.35f32;
                    let end_a = 4.55f32;
                    let a0 = start_a;
                    sink.BeginFigure(
                        pt(8.0 + r * a0.cos(), 8.0 + r * a0.sin()),
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    for i in 1..=steps {
                        let t = i as f32 / steps as f32;
                        let a = start_a + (end_a - start_a) * t;
                        sink.AddLine(pt(8.0 + r * a.cos(), 8.0 + r * a.sin()));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);

                    sink.BeginFigure(pt(11.3, 3.0), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(13.2, 6.0));
                    sink.AddLine(pt(10.0, 6.4));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                }
            }
        }
        IconKind::Settings => {
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(8.0, 8.0),
                    radiusX: 4.3 * s,
                    radiusY: 4.3 * s,
                },
                brush,
                sw,
                stroke,
            );
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(8.0, 8.0),
                    radiusX: 1.5 * s,
                    radiusY: 1.5 * s,
                },
                brush,
                sw,
                stroke,
            );
            for (x0, y0, x1, y1) in [
                (8.0, 1.5, 8.0, 3.3),
                (8.0, 12.7, 8.0, 14.5),
                (1.5, 8.0, 3.3, 8.0),
                (12.7, 8.0, 14.5, 8.0),
                (3.4, 3.4, 4.7, 4.7),
                (11.3, 11.3, 12.6, 12.6),
                (12.6, 3.4, 11.3, 4.7),
                (4.7, 11.3, 3.4, 12.6),
            ] {
                rt.DrawLine(pt(x0, y0), pt(x1, y1), brush, sw, stroke);
            }
        }
        IconKind::Back => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(10.0, 3.2), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(5.2, 8.0));
                    sink.AddLine(pt(10.0, 12.8));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw * 1.15, stroke);
                }
            }
        }
        IconKind::Pin(pinned) => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(5.2, 3.0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(10.8, 3.0));
                    sink.AddLine(pt(9.8, 6.8));
                    sink.AddLine(pt(12.0, 9.2));
                    sink.AddLine(pt(4.0, 9.2));
                    sink.AddLine(pt(6.2, 6.8));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if pinned {
                        rt.FillGeometry(&geo, brush, None);
                    } else {
                        let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                    }
                }
            }
            rt.DrawLine(pt(8.0, 9.2), pt(8.0, 14.0), brush, sw, stroke);
        }
        IconKind::Check => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(3.5, 8.4), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(6.7, 11.6));
                    sink.AddLine(pt(12.8, 4.6));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw * 1.25, stroke);
                }
            }
        }
        IconKind::CheckCircle => {
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(8.0, 8.0),
                    radiusX: 5.8 * s,
                    radiusY: 5.8 * s,
                },
                brush,
                sw,
                stroke,
            );
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(5.2, 8.2), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(7.2, 10.2));
                    sink.AddLine(pt(11.0, 6.0));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw * 1.1, stroke);
                }
            }
        }
        IconKind::Clock => {
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(8.0, 8.0),
                    radiusX: 5.6 * s,
                    radiusY: 5.6 * s,
                },
                brush,
                sw,
                stroke,
            );
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(8.0, 4.7), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(8.0, 8.2));
                    sink.AddLine(pt(10.5, 9.6));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                }
            }
        }
        IconKind::Hourglass => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(4.2, 2.5), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(11.8, 2.5));
                    sink.AddLine(pt(8.0, 8.0));
                    sink.AddLine(pt(11.8, 13.5));
                    sink.AddLine(pt(4.2, 13.5));
                    sink.AddLine(pt(8.0, 8.0));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                }
            }
        }
        IconKind::Warning => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(8.0, 2.6), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(13.8, 13.0));
                    sink.AddLine(pt(2.2, 13.0));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                }
            }
            rt.DrawLine(pt(8.0, 6.4), pt(8.0, 9.6), brush, sw, stroke);
            rt.DrawLine(pt(8.0, 11.1), pt(8.0, 11.4), brush, sw * 1.1, stroke);
        }
        IconKind::Plus => {
            rt.DrawLine(pt(8.0, 3.2), pt(8.0, 12.8), brush, sw, stroke);
            rt.DrawLine(pt(3.2, 8.0), pt(12.8, 8.0), brush, sw, stroke);
        }
        IconKind::ChevronUpDown => {
            if let Ok(geo) = factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(5.0, 6.2), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(8.0, 3.3));
                    sink.AddLine(pt(11.0, 6.2));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);

                    sink.BeginFigure(pt(5.0, 9.8), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLine(pt(8.0, 12.7));
                    sink.AddLine(pt(11.0, 9.8));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let _ = rt.DrawGeometry(&geo, brush, sw, stroke);
                }
            }
        }
    }
}
