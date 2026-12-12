//! Hwp's 개체 속성 (편집 › 고치기, double-click or right-click on a 그림/도형): 크기,
//! 크기 고정, 글자처럼 취급, 본문과의 배치, 가로·세로 위치, 바깥 여백, and for 도형 선,
//! 채우기, 모서리 곡률 and 글상자 안 여백·세로 정렬. Also 순서 (맨 앞으로 …) and
//! 도형 안에 글자 넣기.

use super::page::{form_dialog, labelled_dropdown};
use super::*;
use hwpedit_engine::{ObjectBox, ObjectProps, PictureLook, ShapeLine, ZOrder};

const WRAPS: [(&str, &str); 4] = [
    ("어울림", "Square"),
    ("자리 차지", "TopAndBottom"),
    ("글 뒤로", "BehindText"),
    ("글 앞으로", "InFrontOfText"),
];
const HORZ_RELS: [(&str, &str); 4] = [
    ("종이", "Paper"),
    ("쪽", "Page"),
    ("단", "Column"),
    ("문단", "Para"),
];
const HORZ_ALIGNS: [(&str, &str); 3] =
    [("왼쪽", "Left"), ("가운데", "Center"), ("오른쪽", "Right")];
const VERT_RELS: [(&str, &str); 3] = [("종이", "Paper"), ("쪽", "Page"), ("문단", "Para")];
const VERT_ALIGNS: [(&str, &str); 3] = [("위", "Top"), ("가운데", "Center"), ("아래", "Bottom")];
const EFFECTS: [(&str, &str); 3] = [
    ("효과 없음", "RealPic"),
    ("회색조", "GrayScale"),
    ("흑백", "BlackWhite"),
];
const LINE_KINDS: [(&str, &str); 7] = [
    ("없음", "0"),
    ("실선", "1"),
    ("파선", "2"),
    ("점선", "3"),
    ("일점 쇄선", "4"),
    ("이점 쇄선", "5"),
    ("긴 파선", "6"),
];

/// A drop-down of `items` (label, stored value) showing `current`; a stored value the list
/// does not have is added as itself so it is kept unless changed.
struct Choice {
    drop: gtk::DropDown,
    values: Vec<String>,
}

impl Choice {
    fn new(items: &[(&str, &str)], current: &str) -> Self {
        let mut labels: Vec<String> = items.iter().map(|i| i.0.to_string()).collect();
        let mut values: Vec<String> = items.iter().map(|i| i.1.to_string()).collect();
        if !values.iter().any(|v| v == current) {
            labels.push(current.to_string());
            values.push(current.to_string());
        }
        let at = values.iter().position(|v| v == current).unwrap_or(0);
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        Choice {
            drop: labelled_dropdown(&refs, at),
            values,
        }
    }

    fn value(&self) -> String {
        self.values[self.drop.selected() as usize].clone()
    }
}

/// 본문과의 배치 as four picture buttons, as Hwp shows them. A stored value the four do
/// not cover (Tight, Through) leaves none pressed and is kept unless one is pressed.
struct WrapPicker {
    row: gtk::Box,
    value: Rc<RefCell<String>>,
}

impl WrapPicker {
    fn new(current: &str) -> Self {
        let value = Rc::new(RefCell::new(current.to_string()));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mut first: Option<gtk::ToggleButton> = None;
        for (label, v) in WRAPS {
            let area = gtk::DrawingArea::builder()
                .content_width(44)
                .content_height(34)
                .build();
            area.set_draw_func(move |a, cr, w, h| draw_wrap(&a.color(), cr, w as f64, h as f64, v));
            let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
            b.append(&area);
            b.append(&gtk::Label::new(Some(label)));
            let t = gtk::ToggleButton::builder()
                .child(&b)
                .tooltip_text(label)
                .active(v == current)
                .build();
            match &first {
                Some(f) => t.set_group(Some(f)),
                None => first = Some(t.clone()),
            }
            let value = value.clone();
            t.connect_toggled(move |t| {
                if t.is_active() {
                    *value.borrow_mut() = v.to_string();
                }
            });
            row.append(&t);
        }
        WrapPicker { row, value }
    }

    fn value(&self) -> String {
        self.value.borrow().clone()
    }
}

/// A 배치 picture: lines of text and the object (blue box) placed as `wrap` places it.
fn draw_wrap(fg: &gdk::RGBA, cr: &cairo::Context, w: f64, h: f64, wrap: &str) {
    let (bx, by, bw, bh) = (
        (w * 0.32).round(),
        (h * 0.28).round(),
        (w * 0.36).round(),
        (h * 0.44).round(),
    );
    let blue = |cr: &cairo::Context, a: f64| cr.set_source_rgba(0.21, 0.52, 0.89, a);
    let ink = |cr: &cairo::Context| {
        cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.75)
    };
    let boxed = |cr: &cairo::Context, fill: f64| {
        cr.rectangle(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0);
        blue(cr, fill);
        let _ = cr.fill_preserve();
        blue(cr, 1.0);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    };
    if wrap == "BehindText" {
        boxed(cr, 0.35);
    }
    ink(cr);
    cr.set_line_width(1.5);
    let mut y = 3.5;
    while y < h - 2.0 {
        let beside = y > by - 1.0 && y < by + bh + 1.0;
        match (wrap, beside) {
            ("Square", true) => {
                cr.move_to(3.0, y);
                cr.line_to(bx - 3.0, y);
                cr.move_to(bx + bw + 3.0, y);
                cr.line_to(w - 3.0, y);
            }
            ("TopAndBottom", true) => {}
            _ => {
                cr.move_to(3.0, y);
                cr.line_to(w - 3.0, y);
            }
        }
        y += 4.0;
    }
    let _ = cr.stroke();
    match wrap {
        "BehindText" => {}
        "InFrontOfText" => boxed(cr, 1.0),
        _ => boxed(cr, 0.35),
    }
}

/// 비율 유지: while `keep` is on, a new width sets the height (and the other way) at the
/// ratio the two had when it was turned on.
fn keep_ratio(keep: &gtk::CheckButton, width: &gtk::SpinButton, height: &gtk::SpinButton) {
    let ratio = Rc::new(std::cell::Cell::new(
        width.value() / height.value().max(0.01),
    ));
    let busy = Rc::new(std::cell::Cell::new(false));
    {
        let (ratio, width, height) = (ratio.clone(), width.clone(), height.clone());
        keep.connect_toggled(move |k| {
            if k.is_active() {
                ratio.set(width.value() / height.value().max(0.01));
            }
        });
    }
    for (from, to, scale) in [(width, height, false), (height, width, true)] {
        let (keep, to, ratio, busy) = (keep.clone(), to.clone(), ratio.clone(), busy.clone());
        from.connect_value_changed(move |f| {
            if !keep.is_active() || busy.get() {
                return;
            }
            busy.set(true);
            let r = ratio.get();
            to.set_value(if scale { f.value() * r } else { f.value() / r });
            busy.set(false);
        });
    }
}

fn spin(value: f64, min: f64, max: f64, step: f64, digits: u32) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(min, max, step);
    s.set_digits(digits);
    s.set_value(value);
    s.set_width_chars(7);
    s
}

fn color_button(hex: &str) -> gtk::ColorDialogButton {
    let b =
        gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
    b.set_rgba(&gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLACK));
    b
}

fn hex(c: gdk::RGBA) -> String {
    let b = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.red()), b(c.green()), b(c.blue()))
}

/// Four 여백 spins (왼쪽, 오른쪽, 위쪽, 아래쪽) on rows `row`, `row + 1` of `g`.
fn margins(g: &gtk::Grid, row: i32, mm: [f64; 4]) -> Vec<gtk::SpinButton> {
    ["왼쪽", "오른쪽", "위쪽", "아래쪽"]
        .iter()
        .zip(mm)
        .enumerate()
        .map(|(i, (name, v))| {
            let s = spin(v, 0.0, 100.0, 0.5, 2);
            let (r, c) = (row + (i / 2) as i32, (i % 2) as i32 * 2);
            g.attach(&features::caption(&format!("{name} (mm)")), c, r, 1, 1);
            g.attach(&s, c + 1, r, 1, 1);
            s
        })
        .collect()
}

impl Editor {
    pub(super) fn install_object_props_action(self: &Rc<Self>) {
        // 순서: 맨 앞으로 / 맨 뒤로 / 앞으로 / 뒤로
        let a = gio::SimpleAction::new("object-z", Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, v| {
            let Some(ed) = weak.upgrade() else { return };
            let z = match v.and_then(|v| v.str()) {
                Some("front") => ZOrder::Front,
                Some("back") => ZOrder::Back,
                Some("forward") => ZOrder::Forward,
                Some("backward") => ZOrder::Backward,
                _ => return,
            };
            let Some((page, o)) = ed.selected_object() else {
                ed.toast("그림이나 도형을 먼저 고르세요");
                return;
            };
            ed.state.borrow_mut().caret = Some(o.pos);
            ed.edit(move |d, _, _| d.set_object_z(&o, z).map(|_| Some(o.pos)));
            ed.select_object(Some((page, o.pos, o.control)));
        });
        self.win.add_action(&a);
        // 그림 바꾸기: same frame, another image file
        let a = gio::SimpleAction::new("picture-replace", None);
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            let Some(ed) = weak.upgrade() else { return };
            let Some((page, o)) = ed.selected_object().filter(|(_, o)| o.picture) else {
                ed.toast("바꿀 그림을 먼저 고르세요");
                return;
            };
            ed.pick_picture("그림 바꾸기", move |ed, bytes, ext, px| {
                ed.state.borrow_mut().caret = Some(o.pos);
                ed.edit(move |d, _, _| {
                    d.replace_picture(&o, &bytes, &ext, px).map(|_| Some(o.pos))
                });
                ed.select_object(Some((page, o.pos, o.control)));
            });
        });
        self.win.add_action(&a);
        // 그림 캡션 넣기·지우기: 넣으면 캐럿이 「그림 N」 뒤로 가서 바로 이어 쓴다
        let a = gio::SimpleAction::new("picture-caption", None);
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            let Some(ed) = weak.upgrade() else { return };
            let Some((page, o)) = ed.selected_object().filter(|(_, o)| o.picture) else {
                ed.toast("캡션을 달 그림을 먼저 고르세요");
                return;
            };
            let captioned = ed
                .state
                .borrow()
                .loaded
                .as_ref()
                .is_some_and(|l| l.doc.picture_has_caption(&o));
            ed.state.borrow_mut().caret = Some(o.pos);
            if captioned {
                ed.edit(move |d, _, _| d.remove_picture_caption(&o).map(|_| Some(o.pos)));
                ed.select_object(Some((page, o.pos, o.control)));
            } else {
                ed.select_object(None);
                ed.edit(move |d, _, _| d.insert_picture_caption(&o).map(Some));
            }
        });
        self.win.add_action(&a);
        // 도형 안에 글자 넣기
        let a = gio::SimpleAction::new("shape-text", None);
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            let Some(ed) = weak.upgrade() else { return };
            let Some((_, o)) = ed.selected_object() else {
                ed.toast("도형을 먼저 고르세요");
                return;
            };
            let r = {
                let mut st = ed.state.borrow_mut();
                let Some(l) = st.loaded.as_mut() else { return };
                l.doc.put_text_in_shape(&o)
            };
            match r {
                Ok(at) => {
                    ed.after_model_change(false);
                    ed.place(Some(at), false);
                }
                Err(e) => ed.toast(&e.to_string()),
            }
        });
        self.win.add_action(&a);

        let a = gio::SimpleAction::new("object-props", None);
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            let Some(ed) = weak.upgrade() else { return };
            match ed.selected_object() {
                Some((_, o)) => ed.object_props_dialog(o),
                None => ed.toast("그림이나 도형을 먼저 고르세요"),
            }
        });
        self.win.add_action(&a);
    }

    /// Double-click on the selected object (not a 글상자, whose double-click is for its
    /// text): 개체 속성. True when handled.
    pub(super) fn object_double_click(self: &Rc<Self>, page: u32, x: f64, y: f64) -> bool {
        let zoom = self.state.borrow().zoom;
        let (px, py) = (x / zoom, y / zoom);
        let Some((_, o)) = self.selected_object().filter(|(p, o)| {
            let (ox, oy, w, h) = o.rect;
            *p == page
                && px >= ox - 4.0
                && px <= ox + w + 4.0
                && py >= oy - 4.0
                && py <= oy + h + 4.0
        }) else {
            return false;
        };
        let text_box = {
            let st = self.state.borrow();
            st.loaded
                .as_ref()
                .and_then(|l| l.doc.object_props(&o).ok())
                .is_some_and(|p| p.text_box.is_some())
        };
        if text_box {
            return false;
        }
        self.object_props_dialog(o);
        true
    }

    pub(super) fn object_props_dialog(self: &Rc<Self>, o: ObjectBox) {
        let cur = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            match l.doc.object_props(&o) {
                Ok(p) => p,
                Err(e) => {
                    drop(st);
                    self.toast(&format!("개체 속성을 읽지 못했습니다: {e}"));
                    return;
                }
            }
        };
        let tabs = gtk::Notebook::new();

        // 기본: 크기, 위치
        let g = features::form();
        let width = spin(cur.width_mm, 0.1, 1000.0, 1.0, 2);
        let height = spin(cur.height_mm, 0.1, 1000.0, 1.0, 2);
        let protect = gtk::CheckButton::builder()
            .label("크기 고정")
            .active(cur.size_protect)
            .build();
        g.attach(&features::caption("너비 (mm)"), 0, 0, 1, 1);
        g.attach(&width, 1, 0, 1, 1);
        g.attach(&features::caption("높이 (mm)"), 2, 0, 1, 1);
        g.attach(&height, 3, 0, 1, 1);
        // 비율 유지: not stored in the file, a dialog aid (on for 그림)
        let keep = gtk::CheckButton::builder()
            .label("비율 유지")
            .active(o.picture)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&protect);
        row.append(&keep);
        g.attach(&row, 1, 1, 3, 1);
        for s in [&width, &height] {
            s.set_sensitive(!cur.size_protect);
            protect
                .bind_property("active", s, "sensitive")
                .invert_boolean()
                .build();
        }
        keep_ratio(&keep, &width, &height);
        let inline = gtk::CheckButton::builder()
            .label("글자처럼 취급")
            .active(cur.inline)
            .build();
        g.attach(&inline, 0, 2, 4, 1);
        let wrap = WrapPicker::new(&cur.wrap);
        let horz_rel = Choice::new(&HORZ_RELS, &cur.horz_rel);
        let horz_align = Choice::new(&HORZ_ALIGNS, &cur.horz_align);
        let horz = spin(cur.horz_mm, -1000.0, 1000.0, 1.0, 2);
        let vert_rel = Choice::new(&VERT_RELS, &cur.vert_rel);
        let vert_align = Choice::new(&VERT_ALIGNS, &cur.vert_align);
        let vert = spin(cur.vert_mm, -1000.0, 1000.0, 1.0, 2);
        let restrict = gtk::CheckButton::builder()
            .label("쪽 영역 안으로 제한")
            .active(cur.restrict_in_page)
            .build();
        let overlap = gtk::CheckButton::builder()
            .label("서로 겹침 허용")
            .active(cur.allow_overlap)
            .build();
        let place = features::form();
        place.attach(&features::caption("본문과의 배치"), 0, 0, 1, 1);
        place.attach(&wrap.row, 1, 0, 3, 1);
        for (r, (name, rel, align, off)) in [
            ("가로", &horz_rel, &horz_align, &horz),
            ("세로", &vert_rel, &vert_align, &vert),
        ]
        .into_iter()
        .enumerate()
        {
            let r = r as i32 + 1;
            place.attach(&features::caption(name), 0, r, 1, 1);
            place.attach(&rel.drop, 1, r, 1, 1);
            place.attach(&align.drop, 2, r, 1, 1);
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            b.append(&features::caption("기준"));
            b.append(off);
            b.append(&features::caption("mm"));
            place.attach(&b, 3, r, 1, 1);
        }
        place.attach(&restrict, 1, 3, 3, 1);
        place.attach(&overlap, 1, 4, 3, 1);
        place.set_sensitive(!cur.inline);
        inline
            .bind_property("active", &place, "sensitive")
            .invert_boolean()
            .build();
        g.attach(&place, 0, 3, 4, 1);
        tabs.append_page(&g, Some(&gtk::Label::new(Some("기본"))));

        // 여백
        let g = features::form();
        g.attach(&features::caption("바깥 여백"), 0, 0, 4, 1);
        let outer = margins(&g, 1, cur.margin_mm);
        tabs.append_page(&g, Some(&gtk::Label::new(Some("여백"))));

        // 선
        let line = cur.line.as_ref().map(|l| {
            let g = features::form();
            let kind = Choice::new(&LINE_KINDS, &l.kind.to_string());
            let width = spin(l.width_mm, 0.0, 10.0, 0.1, 2);
            let color = color_button(&l.color);
            g.attach(&features::caption("종류"), 0, 0, 1, 1);
            g.attach(&kind.drop, 1, 0, 1, 1);
            g.attach(&features::caption("굵기 (mm)"), 0, 1, 1, 1);
            g.attach(&width, 1, 1, 1, 1);
            g.attach(&features::caption("색"), 0, 2, 1, 1);
            g.attach(&color, 1, 2, 1, 1);
            let round = cur.round_rate.map(|r| {
                let s = spin(r as f64, 0.0, 50.0, 5.0, 0);
                g.attach(&features::caption("모서리 곡률 (%)"), 0, 3, 1, 1);
                g.attach(&s, 1, 3, 1, 1);
                s
            });
            tabs.append_page(&g, Some(&gtk::Label::new(Some("선"))));
            (kind, width, color, round)
        });

        // 채우기
        let fill = cur.fill.as_ref().map(|f| {
            let g = features::form();
            let none = gtk::CheckButton::builder()
                .label("채우기 없음")
                .active(f.is_none())
                .build();
            let solid = gtk::CheckButton::builder()
                .label("면 색")
                .active(f.is_some())
                .group(&none)
                .build();
            let color = color_button(f.as_deref().unwrap_or("#ffffff"));
            solid
                .bind_property("active", &color, "sensitive")
                .sync_create()
                .build();
            g.attach(&none, 0, 0, 2, 1);
            g.attach(&solid, 0, 1, 1, 1);
            g.attach(&color, 1, 1, 1, 1);
            tabs.append_page(&g, Some(&gtk::Label::new(Some("채우기"))));
            (solid, color)
        });

        // 글상자
        let text_box = cur.text_box.as_ref().map(|(mg, va)| {
            let g = features::form();
            g.attach(&features::caption("안 여백"), 0, 0, 4, 1);
            let inner = margins(&g, 1, *mg);
            let valign = Choice::new(&VERT_ALIGNS, va);
            g.attach(&features::caption("세로 정렬"), 0, 3, 1, 1);
            g.attach(&valign.drop, 1, 3, 3, 1);
            tabs.append_page(&g, Some(&gtk::Label::new(Some("글상자"))));
            (inner, valign)
        });

        // 그림: 효과, 밝기·대비, 대칭
        let look = cur.picture.as_ref().map(|l| {
            let g = features::form();
            let effect = Choice::new(&EFFECTS, &l.effect);
            let bright = spin(l.brightness as f64, -100.0, 100.0, 5.0, 0);
            let contrast = spin(l.contrast as f64, -100.0, 100.0, 5.0, 0);
            let watermark = gtk::Button::with_label("워터마크");
            watermark.set_tooltip_text(Some("밝기 70 %, 대비 −50 %"));
            {
                let (b, c) = (bright.clone(), contrast.clone());
                watermark.connect_clicked(move |_| {
                    b.set_value(70.0);
                    c.set_value(-50.0);
                });
            }
            let hflip = gtk::CheckButton::builder()
                .label("좌우 대칭")
                .active(l.horz_flip)
                .build();
            let vflip = gtk::CheckButton::builder()
                .label("상하 대칭")
                .active(l.vert_flip)
                .build();
            g.attach(&features::caption("그림 효과"), 0, 0, 1, 1);
            g.attach(&effect.drop, 1, 0, 1, 1);
            g.attach(&watermark, 2, 0, 1, 1);
            g.attach(&features::caption("밝기 (%)"), 0, 1, 1, 1);
            g.attach(&bright, 1, 1, 1, 1);
            g.attach(&features::caption("대비 (%)"), 0, 2, 1, 1);
            g.attach(&contrast, 1, 2, 1, 1);
            g.attach(&hflip, 0, 3, 2, 1);
            g.attach(&vflip, 0, 4, 2, 1);
            tabs.append_page(&g, Some(&gtk::Label::new(Some("그림"))));
            (effect, bright, contrast, hflip, vflip)
        });

        let d = form_dialog(
            if o.picture {
                "그림 속성"
            } else {
                "개체 속성"
            },
            "",
            &tabs,
            "설정",
        );
        let weak = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            let Some(ed) = weak.upgrade() else { return };
            if r != "ok" {
                return;
            }
            let four =
                |s: &[gtk::SpinButton]| [s[0].value(), s[1].value(), s[2].value(), s[3].value()];
            let p = ObjectProps {
                width_mm: width.value(),
                height_mm: height.value(),
                size_protect: protect.is_active(),
                inline: inline.is_active(),
                wrap: wrap.value(),
                horz_rel: horz_rel.value(),
                horz_align: horz_align.value(),
                horz_mm: horz.value(),
                vert_rel: vert_rel.value(),
                vert_align: vert_align.value(),
                vert_mm: vert.value(),
                restrict_in_page: restrict.is_active(),
                allow_overlap: overlap.is_active(),
                margin_mm: four(&outer),
                line: line.as_ref().map(|(k, w, c, _)| ShapeLine {
                    kind: k.value().parse().unwrap_or(1),
                    width_mm: w.value(),
                    color: hex(c.rgba()),
                }),
                fill: fill
                    .as_ref()
                    .map(|(solid, c)| solid.is_active().then(|| hex(c.rgba()))),
                round_rate: line
                    .as_ref()
                    .and_then(|l| l.3.as_ref())
                    .map(|s| s.value() as u8)
                    .or(cur.round_rate),
                text_box: text_box
                    .as_ref()
                    .map(|(m, va)| (four(m), va.value()))
                    .or(cur.text_box.clone()),
                picture: look.as_ref().map(|(e, b, c, h, v)| PictureLook {
                    effect: e.value(),
                    brightness: b.value() as i8,
                    contrast: c.value() as i8,
                    horz_flip: h.is_active(),
                    vert_flip: v.is_active(),
                }),
            };
            ed.state.borrow_mut().caret = Some(o.pos);
            ed.edit(move |d, _, _| d.set_object_props(&o, &p).map(|_| Some(o.pos)));
        });
        d.present(Some(&self.win));
    }
}
