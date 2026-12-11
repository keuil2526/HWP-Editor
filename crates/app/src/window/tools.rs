//! Hwp 2022 commands done in the app: 블록 계산, 한자 입력 (libhangul's dictionary),
//! 개인 정보 찾아서 가리기, 창 목록, 차트 데이터 편집. Only 한자 입력 and 가리기 change the text, through
//! the engine's ordinary text replace (one undo step each).

use super::*;
use std::collections::HashMap as Map;
use std::sync::OnceLock;

/// ibus-hangul / libhangul's dictionary: `한글:漢字:뜻` lines.
const HANJA_TXT: &str = "/usr/share/libhangul/hanja/hanja.txt";

/// Numbers written in `s`: optional minus, digits with optional thousands commas,
/// optional decimals ("1,200원" → 1200, "-3.5" → -3.5).
pub(super) fn numbers_in(s: &str) -> Vec<f64> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let neg = i > 0 && c[i - 1] == '-' && (i < 2 || !c[i - 2].is_ascii_digit());
        let mut t = String::new();
        while i < c.len() {
            let d = c[i];
            let next_digit = c.get(i + 1).is_some_and(|n| n.is_ascii_digit());
            if d.is_ascii_digit() {
                t.push(d);
            } else if d == ',' && next_digit && !t.contains('.') {
            } else if d == '.' && next_digit && !t.contains('.') {
                t.push('.');
            } else {
                break;
            }
            i += 1;
        }
        if let Ok(v) = t.parse::<f64>() {
            out.push(if neg { -v } else { v });
        }
    }
    out
}

/// A result as Hwp shows it: no trailing zeros, at most 10 decimals.
pub(super) fn fmt_num(v: f64) -> String {
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

type HanjaDict = Map<String, Vec<(String, String)>>;

fn hanja_dict() -> Option<&'static HanjaDict> {
    static D: OnceLock<Option<HanjaDict>> = OnceLock::new();
    D.get_or_init(|| {
        let text = std::fs::read_to_string(HANJA_TXT).ok()?;
        let mut m = HanjaDict::new();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let mut f = line.splitn(3, ':');
            if let (Some(k), Some(h)) = (f.next(), f.next()) {
                if !k.is_empty() && !h.is_empty() {
                    let meaning = f.next().unwrap_or("").to_owned();
                    m.entry(k.to_owned())
                        .or_default()
                        .push((h.to_owned(), meaning));
                }
            }
        }
        Some(m)
    })
    .as_ref()
}

fn is_hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// Personal information in `text`, each with its masked form: 주민등록번호
/// (뒷자리 첫 숫자만 남김), 휴대전화 번호 (가운데 자리), 전자 우편 (아이디 첫 글자만 남김).
pub(super) fn find_personal(text: &str) -> Vec<(&'static str, String, String)> {
    let c: Vec<char> = text.chars().collect();
    let digits = |from: usize, n: usize| {
        (from..from + n).all(|k| c.get(k).is_some_and(|d| d.is_ascii_digit()))
    };
    let free = |k: usize| c.get(k).is_none_or(|d| !d.is_ascii_digit() && *d != '-');
    let mut out: Vec<(&'static str, String, String)> = Vec::new();
    let mut push = |kind, s: String, m: String| {
        if !out.iter().any(|(_, o, _)| *o == s) {
            out.push((kind, s, m));
        }
    };
    for i in 0..c.len() {
        let start_ok = i == 0 || free(i - 1);
        // 주민등록번호 123456-1234567
        if start_ok
            && digits(i, 6)
            && c.get(i + 6) == Some(&'-')
            && digits(i + 7, 7)
            && free(i + 14)
            && ('1'..='8').contains(&c[i + 7])
        {
            let s: String = c[i..i + 14].iter().collect();
            let m: String = c[i..i + 8].iter().collect::<String>() + "******";
            push("주민등록번호", s, m);
        }
        // 휴대전화 010-1234-5678 / 011-123-4567
        if start_ok
            && c.get(i) == Some(&'0')
            && c.get(i + 1) == Some(&'1')
            && digits(i, 3)
            && c.get(i + 3) == Some(&'-')
        {
            for mid in [4, 3] {
                if digits(i + 4, mid)
                    && c.get(i + 4 + mid) == Some(&'-')
                    && digits(i + 5 + mid, 4)
                    && free(i + 9 + mid)
                {
                    let s: String = c[i..i + 9 + mid].iter().collect();
                    let m = format!(
                        "{}-{}-{}",
                        c[i..i + 3].iter().collect::<String>(),
                        "*".repeat(mid),
                        c[i + 5 + mid..i + 9 + mid].iter().collect::<String>()
                    );
                    push("전화번호", s, m);
                    break;
                }
            }
        }
        // 전자 우편 id@domain.tld
        if c[i] == '@' {
            let ok = |d: &char| d.is_ascii_alphanumeric() || "._%+-".contains(*d);
            let mut a = i;
            while a > 0 && ok(&c[a - 1]) {
                a -= 1;
            }
            let mut b = i + 1;
            while b < c.len() && (c[b].is_ascii_alphanumeric() || ".-".contains(c[b])) {
                b += 1;
            }
            while b > i + 1 && c[b - 1] == '.' {
                b -= 1;
            }
            let domain: String = c[i + 1..b].iter().collect();
            if a < i && domain.contains('.') && !domain.starts_with('.') {
                let s: String = c[a..b].iter().collect();
                let m = format!("{}{}@{domain}", c[a], "*".repeat(i - a - 1));
                push("전자 우편", s, m);
            }
        }
    }
    out
}

impl Editor {
    pub(super) fn install_tool_actions(self: &Rc<Self>) {
        type Handler = fn(&Rc<Editor>);
        let add = |name: &str, f: Handler| {
            let a = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(ed) = weak.upgrade() {
                    f(&ed);
                }
            });
            self.win.add_action(&a);
        };
        add("block-calc", |ed| ed.block_calc());
        add("hanja", |ed| ed.hanja_dialog());
        add("privacy", |ed| ed.privacy_dialog());
        add("window-list", |ed| ed.window_list());
        add("chart-data", |ed| ed.chart_data_dialog());
    }

    /// 블록 계산: 합계·평균·곱 of the numbers in a 셀 블록 (one per cell) or in the
    /// selected text. Shown with 복사 buttons; the document is not changed.
    fn block_calc(self: &Rc<Self>) {
        let cells = self.cell_block_ranges();
        let sel = self.selection();
        let (nums, source) = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            match (cells, sel) {
                (Some(cells), _) => {
                    let n = cells.len();
                    let v: Vec<f64> = cells
                        .iter()
                        .filter_map(|r| match numbers_in(&l.doc.range_text(*r))[..] {
                            [x] => Some(x),
                            _ => None,
                        })
                        .collect();
                    (v, format!("셀 {n}개"))
                }
                (None, Some(r)) => (numbers_in(&l.doc.range_text(r)), "고른 글".into()),
                (None, None) => {
                    drop(st);
                    self.toast("계산할 셀이나 글을 먼저 고르세요");
                    return;
                }
            }
        };
        if nums.is_empty() {
            self.toast("고른 범위에 숫자가 없습니다");
            return;
        }
        let sum: f64 = nums.iter().sum();
        let rows = [
            ("합계", fmt_num(sum)),
            ("평균", fmt_num(sum / nums.len() as f64)),
            ("곱", fmt_num(nums.iter().product())),
        ];
        let g = features::form();
        for (i, (name, value)) in rows.iter().enumerate() {
            g.attach(&features::caption(name), 0, i as i32, 1, 1);
            let v = gtk::Label::builder()
                .label(value)
                .xalign(1.0)
                .selectable(true)
                .hexpand(true)
                .build();
            v.add_css_class("numeric");
            g.attach(&v, 1, i as i32, 1, 1);
            let b = gtk::Button::with_label("복사");
            let (win, value) = (self.win.clone(), value.clone());
            b.connect_clicked(move |_| win.clipboard().set_text(&value));
            g.attach(&b, 2, i as i32, 1, 1);
        }
        let d = adw::AlertDialog::new(
            Some("블록 계산"),
            Some(&format!(
                "{source}에서 숫자 {}개를 계산했습니다.",
                nums.len()
            )),
        );
        d.set_extra_child(Some(&g));
        d.add_response("close", "닫기");
        d.set_close_response("close");
        d.present(Some(&self.win));
    }

    /// 한자 입력 (F9): the selected word, or the Hangul just before the caret (the
    /// longest ending that is in the dictionary), with its 한자 to choose from.
    fn hanja_dialog(self: &Rc<Self>) {
        let Some(dict) = hanja_dict() else {
            self.alert(
                "한자 사전이 없습니다",
                &format!("{HANJA_TXT} 가 필요합니다 (libhangul-data 꾸러미)."),
            );
            return;
        };
        let target = {
            let st = self.state.borrow();
            let (Some(l), Some(p)) = (&st.loaded, st.caret) else {
                return;
            };
            match self.selection() {
                Some(r) => l.doc.text_in(r).map(|t| (r, t)),
                None => {
                    let before = l
                        .doc
                        .text_in(Range {
                            start: p.with_offset(0),
                            end: p,
                        })
                        .unwrap_or_default();
                    let run: Vec<char> = before
                        .chars()
                        .rev()
                        .take_while(|c| is_hangul(*c))
                        .take(10)
                        .collect();
                    (1..=run.len()).rev().find_map(|n| {
                        let w: String = run[..n].iter().rev().collect();
                        dict.contains_key(&w).then(|| {
                            let r = Range {
                                start: p.with_offset(p.offset() - n),
                                end: p,
                            };
                            (r, w)
                        })
                    })
                }
            }
        };
        let Some((range, word)) = target else {
            self.toast("캐럿 앞에 한자로 바꿀 한글 낱말이 없습니다");
            return;
        };
        let Some(list) = dict.get(word.trim()) else {
            self.toast(&format!("「{word}」에 해당하는 한자가 사전에 없습니다"));
            return;
        };
        let word = word.trim().to_owned();
        let style = gtk::DropDown::from_strings(&["漢字", "漢字(한글)", "한글(漢字)"]);
        let flow = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        flow.add_css_class("boxed-list");
        let d = adw::AlertDialog::new(
            Some("한자로 바꾸기"),
            Some(&format!("「{word}」: 고른 한자로 바꿉니다.")),
        );
        for (hanja, meaning) in list {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let h = gtk::Label::new(Some(hanja));
            h.add_css_class("title-3");
            row.append(&h);
            row.append(
                &gtk::Label::builder()
                    .label(meaning)
                    .xalign(0.0)
                    .wrap(true)
                    .hexpand(true)
                    .build(),
            );
            let b = gtk::Button::builder().child(&row).build();
            b.add_css_class("flat");
            let (weak, d2, style, hanja, word) = (
                Rc::downgrade(self),
                d.clone(),
                style.clone(),
                hanja.clone(),
                word.clone(),
            );
            b.connect_clicked(move |_| {
                d2.close();
                let text = match style.selected() {
                    1 => format!("{hanja}({word})"),
                    2 => format!("{word}({hanja})"),
                    _ => hanja.clone(),
                };
                if let Some(ed) = weak.upgrade() {
                    ed.edit(move |doc, _, _| doc.replace_range(range, &text).map(Some));
                }
            });
            flow.append(&b);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&flow)
            .min_content_height(260)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let v = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        top.append(&gtk::Label::new(Some("입력 형식")));
        top.append(&style);
        v.append(&top);
        v.append(&scroll);
        d.set_extra_child(Some(&v));
        d.add_response("cancel", "취소");
        d.set_close_response("cancel");
        d.present(Some(&self.win));
    }

    /// 개인 정보 찾아서 가리기: 주민등록번호·전화번호·전자 우편을 찾아 `*`로 바꿈.
    /// Unlike Hwp's 개인 정보 보호 (암호로 되돌리는 보호, 형식 근거 없음) this only
    /// replaces text; 되돌리기 is the undo step.
    fn privacy_dialog(self: &Rc<Self>) {
        let found = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            find_personal(&l.doc.all_text())
        };
        if found.is_empty() {
            self.toast("주민등록번호·전화번호·전자 우편을 찾지 못했습니다");
            return;
        }
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list.add_css_class("boxed-list");
        let mut checks = Vec::new();
        for (kind, s, m) in &found {
            let c = gtk::CheckButton::builder()
                .label(format!("{kind}: {s} → {m}"))
                .active(true)
                .build();
            list.append(&c);
            checks.push(c);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .min_content_height(200)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let d = adw::AlertDialog::new(
            Some("개인 정보 찾아서 가리기"),
            Some("고른 항목을 문서 전체에서 * 로 바꿉니다. 실행 취소로 되돌릴 수 있습니다."),
        );
        d.set_extra_child(Some(&scroll));
        d.add_responses(&[("cancel", "취소"), ("ok", "가리기")]);
        d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
        d.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            if r != "ok" {
                return;
            }
            let Some(ed) = weak.upgrade() else { return };
            let pairs: Vec<(String, String)> = found
                .iter()
                .zip(&checks)
                .filter(|(_, c)| c.is_active())
                .map(|((_, s, m), _)| (s.clone(), m.clone()))
                .collect();
            let result = {
                let mut st = ed.state.borrow_mut();
                let Some(l) = st.loaded.as_mut() else { return };
                let before = l.doc.page_count();
                l.doc
                    .replace_many(&pairs)
                    .map(|n| (n, before != l.doc.page_count()))
            };
            match result {
                Ok((0, _)) => ed.toast("바꿀 수 있는 곳이 없습니다 (글상자·중첩 표 안은 못 바꿈)"),
                Ok((n, changed)) => {
                    ed.after_model_change(changed);
                    let p = ed.state.borrow().caret;
                    ed.set_caret(p);
                    ed.toast(&format!("{n}곳을 가렸습니다"));
                }
                Err(e) => ed.toast(&format!("바꿀 수 없습니다: {e}")),
            }
        });
        d.present(Some(&self.win));
    }

    /// 창 목록: every hwpedit window, by title; choosing one brings it to the front.
    fn window_list(self: &Rc<Self>) {
        let Some(app) = self.win.application() else {
            return;
        };
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list.add_css_class("boxed-list");
        let d = adw::AlertDialog::new(Some("창 목록"), None);
        for w in app.windows() {
            let title = w.title().map_or("제목 없음".into(), |t| t.to_string());
            let b = gtk::Button::with_label(&title);
            b.add_css_class("flat");
            let d2 = d.clone();
            b.connect_clicked(move |_| {
                d2.close();
                w.present();
            });
            list.append(&b);
        }
        d.set_extra_child(Some(&list));
        d.add_response("close", "닫기");
        d.set_close_response("close");
        d.present(Some(&self.win));
    }

    /// 차트 데이터 편집: the numbers of a chart already in the document, one row per
    /// label and one column per series (rows and series cannot be added here).
    fn chart_data_dialog(self: &Rc<Self>) {
        let charts = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            l.doc.charts()
        };
        if charts.is_empty() {
            self.toast("문서에 차트가 없습니다");
            return;
        }
        let names: Vec<String> = charts
            .iter()
            .map(|c| format!("차트 {} ({})", c.index + 1, c.plot))
            .collect();
        let pick =
            gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let entries: Rc<RefCell<Vec<Vec<gtk::Entry>>>> = Rc::default();
        let fill = {
            let (holder, entries, charts) = (holder.clone(), entries.clone(), charts.clone());
            move |i: usize| {
                while let Some(c) = holder.first_child() {
                    holder.remove(&c);
                }
                entries.borrow_mut().clear();
                let c = &charts[i];
                if !c.ok {
                    holder.append(&gtk::Label::new(Some(
                        "이 차트의 데이터는 읽을 수 없습니다",
                    )));
                    return;
                }
                let g = features::form();
                for (j, (name, values)) in c.series.iter().enumerate() {
                    let head = gtk::Label::new(Some(name));
                    head.add_css_class("heading");
                    g.attach(&head, j as i32 + 1, 0, 1, 1);
                    let col: Vec<gtk::Entry> = values
                        .iter()
                        .enumerate()
                        .map(|(r, v)| {
                            let e = gtk::Entry::builder().text(v).width_chars(8).build();
                            g.attach(&e, j as i32 + 1, r as i32 + 1, 1, 1);
                            e
                        })
                        .collect();
                    entries.borrow_mut().push(col);
                }
                let rows = c.series.iter().map(|s| s.1.len()).max().unwrap_or(0);
                for r in 0..rows {
                    let label = c.labels.get(r).cloned().unwrap_or_default();
                    g.attach(&features::caption(&label), 0, r as i32 + 1, 1, 1);
                }
                let scroll = gtk::ScrolledWindow::builder()
                    .child(&g)
                    .min_content_height(220)
                    .min_content_width(360)
                    .build();
                holder.append(&scroll);
            }
        };
        fill(0);
        pick.connect_selected_notify(move |d| fill(d.selected() as usize));
        let v = gtk::Box::new(gtk::Orientation::Vertical, 8);
        v.append(&pick);
        v.append(&holder);
        let d = adw::AlertDialog::new(
            Some("차트 데이터 편집"),
            Some("숫자만 고칠 수 있습니다. 줄·계열 추가는 아직 안 됩니다."),
        );
        d.set_extra_child(Some(&v));
        d.add_responses(&[("cancel", "취소"), ("ok", "바꾸기")]);
        d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        d.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            if r != "ok" {
                return;
            }
            let Some(ed) = weak.upgrade() else { return };
            let values: Vec<Vec<String>> = entries
                .borrow()
                .iter()
                .map(|col| col.iter().map(|e| e.text().trim().to_owned()).collect())
                .collect();
            if values.is_empty() {
                return;
            }
            let index = charts[pick.selected() as usize].index;
            let result = {
                let mut st = ed.state.borrow_mut();
                let Some(l) = st.loaded.as_mut() else { return };
                let before = l.doc.page_count();
                l.doc
                    .set_chart_values(index, &values)
                    .map(|_| before != l.doc.page_count())
            };
            match result {
                Ok(changed) => {
                    ed.after_model_change(changed);
                    let p = ed.state.borrow().caret;
                    ed.set_caret(p);
                    ed.toast("차트 데이터를 바꿨습니다");
                }
                Err(e) => ed.alert("차트를 바꿀 수 없습니다", &e.to_string()),
            }
        });
        d.present(Some(&self.win));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_text() {
        assert_eq!(numbers_in("1,200원 + -3.5, 7"), vec![1200.0, -3.5, 7.0]);
        assert_eq!(numbers_in("2026-12-06"), vec![2026.0, 12.0, 6.0]);
        assert_eq!(numbers_in("없음"), Vec::<f64>::new());
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
        assert_eq!(fmt_num(1200.0), "1200");
    }

    #[test]
    fn personal_info_is_found_and_masked() {
        let f = find_personal("주민 900101-1234567, 010-1234-5678 / kim.a@ex.co.kr 2026-12-06");
        let got: Vec<_> = f.iter().map(|(_, s, m)| (s.as_str(), m.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("900101-1234567", "900101-1******"),
                ("010-1234-5678", "010-****-5678"),
                ("kim.a@ex.co.kr", "k****@ex.co.kr"),
            ]
        );
        // longer digit runs are not 주민등록번호
        assert!(find_personal("1900101-12345678").is_empty());
    }
}
