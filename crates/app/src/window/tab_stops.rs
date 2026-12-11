//! 서식 › 탭 설정: the caret paragraph's (or the selected paragraphs') tab stops and
//! 자동 탭s, like Hwp's 문단 모양 › 탭 설정 tab. One undo step.

use super::*;
use hwpedit_engine::{TabKind, TabStop};

const KINDS: [(TabKind, &str); 4] = [
    (TabKind::Left, "왼쪽"),
    (TabKind::Right, "오른쪽"),
    (TabKind::Center, "가운데"),
    (TabKind::Decimal, "소수점"),
];

/// 채울 모양 (HWPX line types 0..=8).
const FILLS: [&str; 9] = [
    "없음",
    "실선",
    "점선",
    "파선",
    "일점 쇄선",
    "이점 쇄선",
    "긴 파선",
    "원형 점선",
    "이중 실선",
];

fn kind_name(k: TabKind) -> &'static str {
    KINDS.iter().find(|x| x.0 == k).map_or("", |x| x.1)
}

/// `tabs` with `t` added, replacing a stop at the same position (to 0.1 pt), in order.
fn with_tab(tabs: &[TabStop], t: TabStop) -> Vec<TabStop> {
    let mut v: Vec<TabStop> = tabs
        .iter()
        .filter(|x| (x.pos_pt - t.pos_pt).abs() >= 0.05)
        .copied()
        .collect();
    v.push(t);
    v.sort_by(|a, b| a.pos_pt.total_cmp(&b.pos_pt));
    v
}

impl Editor {
    pub(super) fn tab_dialog(self: &Rc<Self>) {
        let ps = {
            let st = self.state.borrow();
            let (Some(l), Some(p)) = (&st.loaded, st.caret) else {
                return;
            };
            match l.doc.para_state(p) {
                Some(ps) => ps,
                None => return,
            }
        };
        let tabs = Rc::new(RefCell::new(ps.tab_stops.clone()));

        let kind = gtk::DropDown::from_strings(&KINDS.map(|k| k.1));
        let fill = gtk::DropDown::from_strings(&FILLS);
        let pos = gtk::SpinButton::with_range(0.0, 2000.0, 1.0);
        pos.set_digits(1);
        pos.set_value(40.0);
        let add = gtk::Button::with_label("추가");
        let remove = gtk::Button::with_label("지우기");
        let clear = gtk::Button::with_label("모두 지우기");
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["boxed-list"])
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .min_content_height(140)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let auto_left = gtk::CheckButton::with_label("내어쓰기용 자동 탭");
        auto_left.set_active(ps.tab_auto_left);
        let auto_right = gtk::CheckButton::with_label("문단 오른쪽 끝 자동 탭");
        auto_right.set_active(ps.tab_auto_right);

        let refill = {
            let (list, tabs) = (list.clone(), tabs.clone());
            move || {
                list.remove_all();
                for t in tabs.borrow().iter() {
                    let text = format!(
                        "{:.1} pt   {}   {}",
                        t.pos_pt,
                        kind_name(t.kind),
                        FILLS.get(t.fill as usize).copied().unwrap_or("?")
                    );
                    list.append(
                        &gtk::Label::builder()
                            .label(text)
                            .xalign(0.0)
                            .margin_start(8)
                            .build(),
                    );
                }
            }
        };
        refill();
        // picking a tab in the list shows it in the fields, so it can be changed and added
        {
            let (tabs, kind, fill, pos) = (tabs.clone(), kind.clone(), fill.clone(), pos.clone());
            list.connect_row_selected(move |_, row| {
                let Some(t) = row.and_then(|r| tabs.borrow().get(r.index() as usize).copied())
                else {
                    return;
                };
                pos.set_value(t.pos_pt);
                if let Some(i) = KINDS.iter().position(|k| k.0 == t.kind) {
                    kind.set_selected(i as u32);
                }
                fill.set_selected(t.fill as u32);
            });
        }
        {
            let (tabs, refill) = (tabs.clone(), refill.clone());
            let (kind, fill, pos) = (kind.clone(), fill.clone(), pos.clone());
            add.connect_clicked(move |_| {
                let t = TabStop {
                    pos_pt: (pos.value() * 10.0).round() / 10.0,
                    kind: KINDS[kind.selected() as usize].0,
                    fill: fill.selected() as u8,
                };
                let v = with_tab(&tabs.borrow(), t);
                *tabs.borrow_mut() = v;
                refill();
            });
        }
        {
            let (tabs, refill, list) = (tabs.clone(), refill.clone(), list.clone());
            remove.connect_clicked(move |_| {
                if let Some(r) = list.selected_row() {
                    let i = r.index() as usize;
                    if i < tabs.borrow().len() {
                        tabs.borrow_mut().remove(i);
                    }
                    refill();
                }
            });
        }
        {
            let (tabs, refill) = (tabs.clone(), refill.clone());
            clear.connect_clicked(move |_| {
                tabs.borrow_mut().clear();
                refill();
            });
        }

        let cap = |t: &str| gtk::Label::builder().label(t).xalign(0.0).build();
        let grid = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(8)
            .build();
        grid.attach(&cap("탭 종류"), 0, 0, 1, 1);
        grid.attach(&kind, 1, 0, 1, 1);
        grid.attach(&cap("채울 모양"), 0, 1, 1, 1);
        grid.attach(&fill, 1, 1, 1, 1);
        grid.attach(&cap("탭 위치"), 0, 2, 1, 1);
        let at = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        at.append(&pos);
        at.append(&gtk::Label::new(Some("pt")));
        grid.attach(&at, 1, 2, 1, 1);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.append(&add);
        buttons.append(&remove);
        buttons.append(&clear);
        grid.attach(&buttons, 0, 3, 2, 1);
        grid.attach(&cap("탭 목록 (문단 왼쪽 끝에서)"), 0, 4, 2, 1);
        grid.attach(&scroll, 0, 5, 2, 1);
        grid.attach(&auto_left, 0, 6, 2, 1);
        grid.attach(&auto_right, 0, 7, 2, 1);

        let d = adw::AlertDialog::new(Some("탭 설정"), None);
        d.set_extra_child(Some(&grid));
        d.add_responses(&[("cancel", "취소"), ("apply", "설정")]);
        d.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("apply"));
        d.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            let Some(ed) = weak.upgrade() else { return };
            if r != "apply" {
                return;
            }
            let changed = |v: bool, was: bool| (v != was).then_some(v);
            let now = tabs.borrow().clone();
            let f = ParaFormat {
                tab_stops: (now != ps.tab_stops).then_some(now),
                tab_auto_left: changed(auto_left.is_active(), ps.tab_auto_left),
                tab_auto_right: changed(auto_right.is_active(), ps.tab_auto_right),
                ..Default::default()
            };
            if f != ParaFormat::default() {
                ed.apply_para(f);
            }
        });
        d.present(Some(&self.win));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_tab_keeps_order_and_replaces_one_at_the_same_place() {
        let t = |p: f64, kind| TabStop {
            pos_pt: p,
            kind,
            fill: 0,
        };
        let v = with_tab(
            &[t(100.0, TabKind::Left), t(50.0, TabKind::Left)],
            t(80.0, TabKind::Right),
        );
        assert_eq!(
            v.iter().map(|x| x.pos_pt).collect::<Vec<_>>(),
            [50.0, 80.0, 100.0]
        );
        let v = with_tab(&v, t(100.0, TabKind::Center));
        assert_eq!(v.len(), 3);
        assert_eq!(v[2].kind, TabKind::Center);
    }
}
