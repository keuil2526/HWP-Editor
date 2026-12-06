//! Count controls by kind (top level and inside table cells) in each file, to tell
//! a real object loss from a text-representation difference after conversion.
use rhwp::document_core::DocumentCore;
use rhwp::model::control::Control;
use std::collections::BTreeMap;

fn walk(paras: &[rhwp::model::paragraph::Paragraph], m: &mut BTreeMap<String, usize>) {
    for p in paras {
        for c in &p.controls {
            let name = format!("{c:?}");
            let kind = name
                .split(['(', ' ', '{'])
                .next()
                .unwrap_or("?")
                .to_string();
            *m.entry(kind).or_default() += 1;
            if let Control::Table(t) = c {
                for cell in &t.cells {
                    walk(&cell.paragraphs, m);
                }
            }
        }
    }
}

fn main() {
    for f in std::env::args().skip(1) {
        let d = DocumentCore::from_bytes(&std::fs::read(&f).unwrap()).unwrap();
        let mut m = BTreeMap::new();
        for s in &d.document().sections {
            walk(&s.paragraphs, &mut m);
        }
        println!("{f}: {m:?}");
    }
}
