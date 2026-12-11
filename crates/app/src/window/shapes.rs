//! Hwp's 도형 그리기: pick a shape from the 도형˅ gallery (Hwp's 직선·직사각형·타원·글상자
//! and LibreOffice's basic shapes, block arrows, stars, flowchart and callout), then drag.
//! The shape floats in front of the text (글 앞으로) where it was drawn and is then
//! selected (see `objects.rs`); a 글상자 takes the caret for typing. Esc stops drawing.

use super::*;
use hwpedit_engine::ShapeKind;

/// Drawing in progress: the page and the drag's start and current point (widget px).
#[derive(Debug, Clone, Copy)]
pub(super) struct DrawDrag {
    pub page: u32,
    pub from: (f64, f64),
    pub to: (f64, f64),
}

impl Editor {
    pub(super) fn install_shape_actions(self: &Rc<Self>) {
        let a = gio::SimpleAction::new("shape", Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, v| {
            let Some(kind) = v.and_then(|v| v.str()).and_then(ShapeKind::from_id) else {
                return;
            };
            if let Some(ed) = weak.upgrade() {
                ed.start_drawing(kind);
            }
        });
        self.win.add_action(&a);
    }

    pub(super) fn refresh_shape_actions(&self, loaded: bool) {
        self.set_enabled("shape", loaded);
    }

    fn start_drawing(&self, kind: ShapeKind) {
        self.select_object(None);
        self.state.borrow_mut().draw_tool = Some(kind);
        for a in self.areas.borrow().iter() {
            a.set_cursor_from_name(Some("crosshair"));
        }
        self.toast("쪽 위에서 끌어 그리세요 (Esc: 그만)");
    }

    pub(super) fn stop_drawing(&self) {
        let mut st = self.state.borrow_mut();
        st.draw_tool = None;
        st.draw_drag = None;
        drop(st);
        for a in self.areas.borrow().iter() {
            a.set_cursor_from_name(None);
            a.queue_draw();
        }
    }

    /// A press while a 도형 is picked starts drawing it; false otherwise.
    pub(super) fn draw_press(&self, page: u32, x: f64, y: f64) -> bool {
        if self.state.borrow().draw_tool.is_none() {
            return false;
        }
        self.state.borrow_mut().draw_drag = Some(DrawDrag {
            page,
            from: (x, y),
            to: (x, y),
        });
        true
    }

    /// Follow the drawing drag; on release put the shape in.
    pub(super) fn draw_drag(self: &Rc<Self>, dx: f64, dy: f64, done: bool) {
        let (Some(mut d), Some(kind)) = ({
            let st = self.state.borrow();
            (st.draw_drag, st.draw_tool)
        }) else {
            return;
        };
        d.to = (d.from.0 + dx, d.from.1 + dy);
        self.state.borrow_mut().draw_drag = Some(d);
        if let Some(a) = self.areas.borrow().get(d.page as usize) {
            a.queue_draw();
        }
        if !done {
            return;
        }
        self.stop_drawing();
        if dx.abs().max(dy.abs()) < 3.0 {
            self.toast("도형은 끌어서 그립니다");
            return;
        }
        let zoom = self.state.borrow().zoom;
        let from = (d.from.0 / zoom, d.from.1 / zoom);
        let to = (d.to.0 / zoom, d.to.1 / zoom);
        let result = {
            let mut st = self.state.borrow_mut();
            let Some(l) = st.loaded.as_mut() else { return };
            let before = l.doc.page_count();
            l.doc
                .draw_shape(d.page, kind, from, to)
                .map(|o| (o, before != l.doc.page_count()))
        };
        match result {
            Ok((o, pages_changed)) => {
                self.after_model_change(pages_changed);
                if kind == ShapeKind::TextBox {
                    // type into the new 글상자 straight away, as in Hwp
                    let Pos::Body { section, para, .. } = o.pos else {
                        return;
                    };
                    self.place(
                        Some(Pos::Cell {
                            section,
                            parent_para: para,
                            control: o.control,
                            cell: 0,
                            cell_para: 0,
                            offset: 0,
                        }),
                        false,
                    );
                } else {
                    self.place(Some(o.pos), false);
                    self.select_object(Some((d.page, o.pos, o.control)));
                }
            }
            Err(e) => self.toast(&format!("그릴 수 없습니다: {e}")),
        }
    }

    /// The shape being drawn, dashed.
    pub(super) fn draw_drawing(&self, cr: &cairo::Context, page: u32) {
        let (Some(d), Some(kind)) = ({
            let st = self.state.borrow();
            (st.draw_drag.filter(|d| d.page == page), st.draw_tool)
        }) else {
            return;
        };
        let (x0, y0) = (d.from.0.min(d.to.0), d.from.1.min(d.to.1));
        let (w, h) = ((d.to.0 - d.from.0).abs(), (d.to.1 - d.from.1).abs());
        cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
        cr.set_line_width(1.0);
        cr.set_dash(&[4.0, 3.0], 0.0);
        if kind == ShapeKind::Line {
            let (w, h) = (d.to.0 - d.from.0, d.to.1 - d.from.1);
            shape_path(cr, kind, d.from.0, d.from.1, w, h, false);
        } else {
            shape_path(cr, kind, x0, y0, w, h, false);
        }
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    }
}

/// Trace `kind` in the box at (x, y), w × h (a 직선 runs corner to corner, so a negative
/// w or h gives the other diagonal); `icon` tightens a 직선 into the box for gallery
/// icons.
pub(crate) fn shape_path(
    cr: &cairo::Context,
    kind: ShapeKind,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    icon: bool,
) {
    if let Some(p) = kind.outline() {
        for (i, (px, py)) in p.iter().enumerate() {
            let (px, py) = (x + px * w, y + py * h);
            if i == 0 {
                cr.move_to(px, py);
            } else {
                cr.line_to(px, py);
            }
        }
        cr.close_path();
        return;
    }
    match kind {
        ShapeKind::Line if icon => {
            cr.move_to(x, y + h);
            cr.line_to(x + w, y);
        }
        ShapeKind::Line => {
            cr.move_to(x, y);
            cr.line_to(x + w, y + h);
        }
        ShapeKind::Ellipse if w.abs() > 0.0 && h.abs() > 0.0 => {
            let _ = cr.save();
            cr.translate(x + w / 2.0, y + h / 2.0);
            cr.scale(w.abs() / 2.0, h.abs() / 2.0);
            cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
            let _ = cr.restore();
        }
        ShapeKind::RoundRect => {
            let r = w.abs().min(h.abs()) * 0.1;
            let (x0, y0, x1, y1) = (x.min(x + w), y.min(y + h), x.max(x + w), y.max(y + h));
            use std::f64::consts::{FRAC_PI_2, PI};
            cr.new_sub_path();
            cr.arc(x1 - r, y0 + r, r, -FRAC_PI_2, 0.0);
            cr.arc(x1 - r, y1 - r, r, 0.0, FRAC_PI_2);
            cr.arc(x0 + r, y1 - r, r, FRAC_PI_2, PI);
            cr.arc(x0 + r, y0 + r, r, PI, 3.0 * FRAC_PI_2);
            cr.close_path();
        }
        _ => cr.rectangle(x.min(x + w), y.min(y + h), w.abs(), h.abs()),
    }
}
