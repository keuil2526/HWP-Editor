//! 표 레이아웃 commands done on cell text: 자동 채우기 (a series down each column of a
//! 셀 블록), 1,000 단위 구분 쉼표 넣기/빼기, and 캡션 넣기/지우기. Each is one undo step.

use super::*;

/// Hwp-style fill lists: a seed found in one of them continues through it, cycling.
const FILL_LISTS: [&[&str]; 9] = [
    &["월", "화", "수", "목", "금", "토", "일"],
    &[
        "월요일",
        "화요일",
        "수요일",
        "목요일",
        "금요일",
        "토요일",
        "일요일",
    ],
    &["갑", "을", "병", "정", "무", "기", "경", "신", "임", "계"],
    &[
        "자", "축", "인", "묘", "진", "사", "오", "미", "신", "유", "술", "해",
    ],
    &[
        "가", "나", "다", "라", "마", "바", "사", "아", "자", "차", "카", "타", "파", "하",
    ],
    &[
        "ㄱ", "ㄴ", "ㄷ", "ㄹ", "ㅁ", "ㅂ", "ㅅ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
    ],
    &[
        "①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨", "⑩", "⑪", "⑫", "⑬", "⑭", "⑮",
    ],
    &["Ⅰ", "Ⅱ", "Ⅲ", "Ⅳ", "Ⅴ", "Ⅵ", "Ⅶ", "Ⅷ", "Ⅸ", "Ⅹ"],
    &[
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ],
];

/// `s` split around its last run of digits: (prefix, number, suffix, digits).
fn split_number(s: &str) -> Option<(&str, i64, &str, usize)> {
    let end = s.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = s[..end]
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
    let n: i64 = s[start..end].parse().ok()?;
    let neg = s[..start].ends_with('-') && s[..start].len() == 1;
    let (prefix, n) = if neg { ("", -n) } else { (&s[..start], n) };
    Some((prefix, n, &s[end..], end - start))
}

/// The `k`-th value (0 = first seed) of the series started by `seeds` (one or two
/// texts). `None` if the seeds are not a series this knows.
pub(super) fn series(seeds: &[String], k: usize) -> Option<String> {
    let a = seeds.first()?.trim();
    if let Some(list) = FILL_LISTS.iter().find(|l| l.contains(&a)) {
        let i = list.iter().position(|x| *x == a)?;
        let step = match seeds.get(1).map(|b| b.trim()) {
            Some(b) => {
                let j = list.iter().position(|x| *x == b)?;
                (j + list.len() - i) % list.len()
            }
            None => 1,
        };
        return Some(list[(i + step * k) % list.len()].to_string());
    }
    let (pre, n, suf, digits) = split_number(a)?;
    let step = match seeds.get(1) {
        Some(b) => {
            let (p2, m, s2, _) = split_number(b.trim())?;
            if p2 != pre || s2 != suf {
                return None;
            }
            m - n
        }
        None => 1,
    };
    let v = n + step * k as i64;
    // keep leading zeros ("01", "02" …) when the seed has them
    let body = if a[pre.len()..].starts_with('0') && digits > 1 && v >= 0 {
        format!("{v:0digits$}")
    } else {
        v.to_string()
    };
    Some(format!("{pre}{body}{suf}"))
}

/// Thousands separators added to (or removed from) every number in `s`.
pub(super) fn commas(s: &str, add: bool) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            out.push(c[i]);
            i += 1;
            continue;
        }
        // one number: digits with commas between them, then optional decimals
        let mut int = String::new();
        while i < c.len()
            && (c[i].is_ascii_digit()
                || c[i] == ',' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            if c[i] != ',' {
                int.push(c[i]);
            }
            i += 1;
        }
        if add {
            let n = int.len();
            for (k, d) in int.chars().enumerate() {
                if k > 0 && (n - k).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(d);
            }
        } else {
            out.push_str(&int);
        }
        if i < c.len() && c[i] == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) {
            out.push('.');
            i += 1;
            while i < c.len() && c[i].is_ascii_digit() {
                out.push(c[i]);
                i += 1;
            }
        }
    }
    out
}

impl Editor {
    pub(super) fn install_table_tool_actions(self: &Rc<Self>) {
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
        add("table-join", |ed| {
            ed.edit(|d, p, _| d.join_next_table(p).map(Some))
        });
        add("table-caption", |ed| {
            ed.edit(|d, p, _| d.insert_table_caption(p).map(Some))
        });
        add("table-caption-remove", |ed| {
            ed.edit(|d, p, _| d.remove_table_caption(p).map(Some))
        });
        add("table-fill", |ed| ed.auto_fill());
        add("table-comma-add", |ed| ed.cell_commas(true));
        add("table-comma-remove", |ed| ed.cell_commas(false));
    }

    /// Cells to work on: the 셀 블록, or the caret's cell; each as a whole-cell range.
    fn target_cells(&self) -> Option<Vec<Range>> {
        self.cell_block_ranges().or_else(|| {
            let st = self.state.borrow();
            let p = st.caret.filter(|p| matches!(p, Pos::Cell { .. }))?;
            Some(vec![st.loaded.as_ref()?.doc.container_range(p)])
        })
    }

    fn apply_cell_texts(self: &Rc<Self>, edits: Vec<(Range, String)>, none: &str) {
        if edits.is_empty() {
            self.toast(none);
            return;
        }
        let result = {
            let mut st = self.state.borrow_mut();
            let Some(l) = st.loaded.as_mut() else { return };
            let before = l.doc.page_count();
            l.doc
                .set_texts(&edits)
                .map(|_| before != l.doc.page_count())
        };
        match result {
            Ok(changed) => {
                self.after_model_change(changed);
                let p = self.state.borrow().caret;
                self.set_caret(p);
            }
            Err(e) => self.toast(&format!("바꿀 수 없습니다: {e}")),
        }
    }

    /// 1,000 단위 구분 쉼표 넣기/빼기 in the selected cells (or the caret's cell).
    fn cell_commas(self: &Rc<Self>, add: bool) {
        let Some(cells) = self.target_cells() else {
            self.toast("표 안에 캐럿을 두세요");
            return;
        };
        let edits: Vec<(Range, String)> = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            cells
                .into_iter()
                // one paragraph per cell only: joining paragraphs would lose their breaks
                .filter(|r| l.doc.text_in(*r).is_some())
                .filter_map(|r| {
                    let t = l.doc.range_text(r);
                    let n = commas(&t, add);
                    (n != t).then_some((r, n))
                })
                .collect()
        };
        self.apply_cell_texts(edits, "바꿀 숫자가 없습니다");
    }

    /// 자동 채우기: in each column of the 셀 블록, the first cell (or first two, when
    /// both are filled) start a series that fills the cells below.
    fn auto_fill(self: &Rc<Self>) {
        let Some(cells) = self.cell_block_ranges() else {
            self.toast("채울 셀들을 끌어서 고르세요 (첫 셀에 시작 값)");
            return;
        };
        let edits: Vec<(Range, String)> = {
            let st = self.state.borrow();
            let Some(l) = st.loaded.as_ref() else { return };
            let mut cols: std::collections::BTreeMap<u16, Vec<(u16, Range)>> = Default::default();
            for r in cells {
                if let Some(i) = l.doc.cell_info(r.start) {
                    cols.entry(i.col).or_default().push((i.row, r));
                }
            }
            let mut edits = Vec::new();
            for col in cols.values_mut() {
                col.sort_by_key(|c| c.0);
                let texts: Vec<String> = col.iter().map(|c| l.doc.range_text(c.1)).collect();
                let Some(first) = texts.first().filter(|t| !t.trim().is_empty()) else {
                    continue;
                };
                // a second filled cell that continues the first sets the step
                let two = vec![first.clone(), texts.get(1).cloned().unwrap_or_default()];
                let seeds = if texts.len() > 2 && series(&two, 1).is_some() {
                    two
                } else {
                    vec![first.clone()]
                };
                for (k, (_, r)) in col.iter().enumerate().skip(seeds.len()) {
                    if let Some(v) = series(&seeds, k) {
                        if l.doc.range_text(*r) != v {
                            edits.push((*r, v));
                        }
                    }
                }
            }
            edits
        };
        self.apply_cell_texts(
            edits,
            "채울 수 있는 시작 값이 없습니다 (숫자·요일·간지·가나다 …)",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn fill_series() {
        let go = |seeds: &[&str], n| {
            (0..n)
                .map(|k| series(&s(seeds), k).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(go(&["1"], 4), ["1", "2", "3", "4"]);
        assert_eq!(go(&["10", "20"], 4), ["10", "20", "30", "40"]);
        assert_eq!(go(&["제1장"], 3), ["제1장", "제2장", "제3장"]);
        assert_eq!(go(&["01"], 3), ["01", "02", "03"]);
        assert_eq!(go(&["토"], 3), ["토", "일", "월"]);
        assert_eq!(go(&["월요일", "수요일"], 3), ["월요일", "수요일", "금요일"]);
        assert_eq!(go(&["-2"], 3), ["-2", "-1", "0"]);
        assert!(series(&s(&["표"]), 1).is_none());
        assert!(series(&s(&["1월", "2일"]), 2).is_none());
    }

    #[test]
    fn thousands_commas() {
        assert_eq!(
            commas("1234567원, 12.345, 999", true),
            "1,234,567원, 12.345, 999"
        );
        assert_eq!(commas("1,234,567원", false), "1234567원");
        assert_eq!(commas("1,234,567", true), "1,234,567");
        assert_eq!(commas("가, 나", true), "가, 나");
    }
}
