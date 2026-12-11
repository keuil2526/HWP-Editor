//! 그림·도형 selected as objects, as in Hwp: a click selects the one under the pointer
//! (outline and 8 handles); dragging it moves it, dragging a handle resizes it; arrow
//! keys nudge it (1 mm), Delete removes it, Esc lets go. Each change is one undo step.
//! An object treated as a character (글자처럼 취급) can only be resized.

use super::*;
use hwpedit_engine::{ObjectBox, HWPUNIT_PER_PX, RESIZE_STEP_HWPUNIT};

/// What is being dragged: the object (None) or one of its handles, by (dx, dy) widget px.
#[derive(Debug, Clone, Copy)]
pub(super) struct ObjectDrag {
    pub page: u32,
    pub obj: ObjectBox,
    pub handle: Option<usize>,
    pub dx: f64,
    pub dy: f64,
    /// Shift held: a corner handle of a 그림 resizes freely instead of keeping its ratio.
    pub free: bool,
}

/// Handle centres of a box, in the order 왼쪽 위, 위, 오른쪽 위, 왼쪽, 오른쪽, 왼쪽 아래,
/// 아래, 오른쪽 아래.
pub(super) fn handles((x, y, w, h): (f64, f64, f64, f64)) -> [(f64, f64); 8] {
    let (xm, ym, x1, y1) = (x + w / 2.0, y + h / 2.0, x + w, y + h);
    [
        (x, y),
        (xm, y),
        (x1, y),
        (x, ym),
        (x1, ym),
        (x, y1),
        (xm, y1),
        (x1, y1),
    ]
}

fn handle_at(r: (f64, f64, f64, f64), x: f64, y: f64, tol: f64) -> Option<usize> {
    handles(r)
        .iter()
        .position(|(hx, hy)| (x - hx).abs() <= tol && (y - hy).abs() <= tol)
}

/// `r` after dragging `handle` (or the whole box) by (dx, dy); never thinner than 1 px.
/// `ratio`: a corner handle keeps `r`'s width:height, the opposite corner staying put.
fn dragged_rect(
    (x, y, w, h): (f64, f64, f64, f64),
    handle: Option<usize>,
    dx: f64,
    dy: f64,
    ratio: bool,
) -> (f64, f64, f64, f64) {
    let Some(i) = handle else {
        return (x + dx, y + dy, w, h);
    };
    if ratio && matches!(i, 0 | 2 | 5 | 7) && w >= 1.0 && h >= 1.0 {
        let (_, _, fw, fh) = dragged_rect((x, y, w, h), handle, dx, dy, false);
        let s = (fw / w).max(fh / h);
        let (nw, nh) = ((w * s).max(1.0), (h * s).max(1.0));
        let nx = if matches!(i, 0 | 5) { x + w - nw } else { x };
        let ny = if matches!(i, 0 | 2) { y + h - nh } else { y };
        return (nx, ny, nw, nh);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (x, y, x + w, y + h);
    if matches!(i, 0 | 3 | 5) {
        x0 = (x0 + dx).min(x1 - 1.0);
    }
    if matches!(i, 2 | 4 | 7) {
        x1 = (x1 + dx).max(x0 + 1.0);
    }
    if matches!(i, 0..=2) {
        y0 = (y0 + dy).min(y1 - 1.0);
    }
    if matches!(i, 5..=7) {
        y1 = (y1 + dy).max(y0 + 1.0);
    }
    (x0, y0, x1 - x0, y1 - y0)
}

const CURSORS: [&str; 8] = [
    "nwse-resize",
    "ns-resize",
    "nesw-resize",
    "ew-resize",
    "ew-resize",
    "nesw-resize",
    "ns-resize",
    "nwse-resize",
];

impl Editor {
    /// The selected object as it is drawn now (it may have moved or gone after an edit).
    pub(super) fn selected_object(&self) -> Option<(u32, ObjectBox)> {
        let st = self.state.borrow();
        let (page, pos, control) = st.object_selected?;
        let l = st.loaded.as_ref()?;
        l.doc
            .objects_on_page(page)
            .into_iter()
            .find(|o| o.pos == pos && o.control == control)
            .map(|o| (page, o))
    }

    pub(super) fn select_object(&self, sel: Option<(u32, Pos, usize)>) {
        let old = std::mem::replace(&mut self.state.borrow_mut().object_selected, sel);
        if old != sel {
            for a in self.areas.borrow().iter() {
                a.queue_draw();
            }
        }
    }

    /// A press on a page: grab a handle of the selected object, or select the object under
    /// the pointer and start moving it. False when the press is for the text.
    pub(super) fn object_press(&self, page: u32, x: f64, y: f64) -> bool {
        let zoom = self.state.borrow().zoom;
        let (px, py) = (x / zoom, y / zoom);
        if let Some((p, o)) = self.selected_object().filter(|(p, _)| *p == page) {
            if let Some(h) = handle_at(o.rect, px, py, 5.0 / zoom) {
                if o.size_protect {
                    self.toast("크기 고정된 개체입니다");
                } else {
                    self.state.borrow_mut().object_drag = Some(ObjectDrag {
                        page: p,
                        obj: o,
                        handle: Some(h),
                        dx: 0.0,
                        dy: 0.0,
                        free: false,
                    });
                }
                return true;
            }
        }
        let found = {
            let st = self.state.borrow();
            st.loaded.as_ref().and_then(|l| {
                let o = l.doc.object_at_point(page, px, py, 4.0 / zoom)?;
                // text drawn over a 글 뒤로 object is clicked first, as in Hwp
                let over_text =
                    o.behind_text && matches!(l.doc.hit_test(page, px, py), Ok(Hit::Editable(_)));
                (!over_text).then_some(o)
            })
        };
        let Some(o) = found else {
            self.select_object(None);
            return false;
        };
        self.finish_composition();
        {
            let mut st = self.state.borrow_mut();
            st.anchor = None;
            st.table_selected = None;
            st.caret = Some(o.pos);
            st.object_drag = Some(ObjectDrag {
                page,
                obj: o,
                handle: None,
                dx: 0.0,
                dy: 0.0,
                free: false,
            });
        }
        self.select_object(Some((page, o.pos, o.control)));
        self.set_caret_keep_anchor(Some(o.pos));
        true
    }

    /// Follow (and, when `done`, apply) the drag of the object or one of its handles.
    pub(super) fn object_drag(self: &Rc<Self>, dx: f64, dy: f64, free: bool, done: bool) {
        let Some(mut d) = self.state.borrow().object_drag else {
            return;
        };
        d.dx = dx;
        d.dy = dy;
        d.free = free;
        self.state.borrow_mut().object_drag = (!done).then_some(d);
        if let Some(a) = self.areas.borrow().get(d.page as usize) {
            a.queue_draw();
        }
        if !done || dx.hypot(dy) < 2.0 {
            return;
        }
        if d.handle.is_none() && d.obj.inline {
            self.toast("글자처럼 취급한 개체는 글자와 함께 움직입니다");
            return;
        }
        let zoom = self.state.borrow().zoom;
        let to = dragged_rect(
            d.obj.rect,
            d.handle,
            dx / zoom,
            dy / zoom,
            d.obj.picture && !free,
        );
        self.apply_object_rect(d.obj, to);
    }

    fn apply_object_rect(self: &Rc<Self>, o: ObjectBox, to: (f64, f64, f64, f64)) {
        self.state.borrow_mut().caret = Some(o.pos);
        self.edit(move |d, _, _| d.set_object_rect(&o, to).map(|_| Some(o.pos)));
    }

    /// The outline and handles of the selected object, and where a drag would put it.
    pub(super) fn draw_object_selection(&self, cr: &cairo::Context, page: u32) {
        let zoom = self.state.borrow().zoom;
        let Some((_, o)) = self.selected_object().filter(|(p, _)| *p == page) else {
            return;
        };
        let z = |(x, y, w, h): (f64, f64, f64, f64)| (x * zoom, y * zoom, w * zoom, h * zoom);
        let (x, y, w, h) = z(o.rect);
        cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
        cr.set_line_width(1.0);
        cr.rectangle(x + 0.5, y + 0.5, w, h);
        let _ = cr.stroke();
        for (hx, hy) in handles((x, y, w, h)) {
            cr.rectangle(hx - 3.5, hy - 3.5, 7.0, 7.0);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
            let _ = cr.stroke();
        }
        let drag = self.state.borrow().object_drag.filter(|d| d.page == page);
        if let Some(d) = drag.filter(|d| d.dx.hypot(d.dy) >= 2.0) {
            if d.handle.is_some() || !d.obj.inline {
                let ratio = d.obj.picture && !d.free;
                let (x, y, w, h) = z(dragged_rect(
                    d.obj.rect,
                    d.handle,
                    d.dx / zoom,
                    d.dy / zoom,
                    ratio,
                ));
                cr.set_dash(&[4.0, 3.0], 0.0);
                cr.rectangle(x + 0.5, y + 0.5, w, h);
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            }
        }
    }

    /// Pointer cursor over the selected object: a resize arrow on a handle, 이동 inside.
    /// True when it set one.
    pub(super) fn object_hover(&self, w: &gtk::Widget, page: u32, x: f64, y: f64) -> bool {
        let zoom = self.state.borrow().zoom;
        let Some((_, o)) = self.selected_object().filter(|(p, _)| *p == page) else {
            return false;
        };
        let (px, py) = (x / zoom, y / zoom);
        if let Some(h) = handle_at(o.rect, px, py, 5.0 / zoom) {
            w.set_cursor_from_name(Some(CURSORS[h]));
            return true;
        }
        let (rx, ry, rw, rh) = o.rect;
        if !o.inline && px >= rx && px <= rx + rw && py >= ry && py <= ry + rh {
            w.set_cursor_from_name(Some("move"));
            return true;
        }
        false
    }

    /// Keys for a selected object; true when handled.
    pub(super) fn object_key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let Some((_, o)) = self.selected_object() else {
            return false;
        };
        // a modifier on its own keeps the object selected (Ctrl+Shift+Home …)
        use gdk::Key as K;
        if matches!(
            key,
            K::Control_L
                | K::Control_R
                | K::Shift_L
                | K::Shift_R
                | K::Alt_L
                | K::Alt_R
                | K::Super_L
        ) {
            return false;
        }
        let cs = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK;
        if mods & cs == cs {
            // Hwp's 순서 keys
            let z = match key {
                gdk::Key::Home | gdk::Key::KP_Home => Some("front"),
                gdk::Key::End | gdk::Key::KP_End => Some("back"),
                gdk::Key::Page_Up | gdk::Key::KP_Page_Up => Some("forward"),
                gdk::Key::Page_Down | gdk::Key::KP_Page_Down => Some("backward"),
                _ => None,
            };
            if let Some(z) = z {
                WidgetExt::activate_action(&self.win, "win.object-z", Some(&z.to_variant())).ok();
                return true;
            }
        }
        let step = RESIZE_STEP_HWPUNIT / HWPUNIT_PER_PX;
        let (dx, dy) = match key {
            gdk::Key::Delete | gdk::Key::KP_Delete | gdk::Key::BackSpace => {
                self.select_object(None);
                self.state.borrow_mut().caret = Some(o.pos);
                self.edit(move |d, _, _| d.delete_object(o.pos, o.control).map(|_| Some(o.pos)));
                return true;
            }
            gdk::Key::Escape => {
                self.select_object(None);
                return true;
            }
            gdk::Key::Left | gdk::Key::KP_Left => (-step, 0.0),
            gdk::Key::Right | gdk::Key::KP_Right => (step, 0.0),
            gdk::Key::Up | gdk::Key::KP_Up => (0.0, -step),
            gdk::Key::Down | gdk::Key::KP_Down => (0.0, step),
            _ => {
                self.select_object(None);
                return false;
            }
        };
        if o.inline {
            self.select_object(None);
            return false;
        }
        let (x, y, w, h) = o.rect;
        self.apply_object_rect(o, (x + dx, y + dy, w, h));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_resize_from_their_side_and_never_flip() {
        let r = (10.0, 20.0, 100.0, 50.0);
        assert_eq!(handle_at(r, 110.0, 70.0, 3.0), Some(7));
        assert_eq!(handle_at(r, 60.0, 21.0, 3.0), Some(1));
        assert_eq!(handle_at(r, 60.0, 45.0, 3.0), None);
        assert_eq!(
            dragged_rect(r, None, 5.0, -5.0, false),
            (15.0, 15.0, 100.0, 50.0)
        );
        assert_eq!(
            dragged_rect(r, Some(0), 10.0, 10.0, false),
            (20.0, 30.0, 90.0, 40.0)
        );
        assert_eq!(
            dragged_rect(r, Some(4), 20.0, 99.0, false),
            (10.0, 20.0, 120.0, 50.0)
        );
        // dragged past the other side: 1 px wide, not turned over
        assert_eq!(dragged_rect(r, Some(3), 500.0, 0.0, false).2, 1.0);
        // a picture's corner keeps 2:1, the opposite corner (top-left) staying put
        assert_eq!(
            dragged_rect(r, Some(7), 20.0, 0.0, true),
            (10.0, 20.0, 120.0, 60.0)
        );
        // top-left corner: bottom-right stays at (110, 70)
        assert_eq!(
            dragged_rect(r, Some(0), -100.0, 0.0, true),
            (-90.0, -30.0, 200.0, 100.0)
        );
        // a side handle never keeps the ratio
        assert_eq!(
            dragged_rect(r, Some(4), 20.0, 0.0, true),
            (10.0, 20.0, 120.0, 50.0)
        );
    }
}
