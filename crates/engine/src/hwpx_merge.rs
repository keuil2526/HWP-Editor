//! Saving an edited HWPX without rewriting what was not edited.
//!
//! rhwp writes the whole package again, and its writer drops what it does not model
//! (`hp:switch`, `hh:heading`, `hp:presentation`, …). Three versions are compared:
//! the original file, rhwp's output for the *unedited* document (base) and rhwp's
//! output for the edited one (new). Wherever base and new agree, nothing was edited
//! there, so the original bytes are kept: whole ZIP entries (copied compressed, as
//! they were) and, inside changed XML parts, whole elements. Only the elements the
//! edit touched come from rhwp. The caller checks the result and falls back to the
//! plain rhwp output when the check fails.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

/// One XML node, kept as the exact bytes it came from.
enum Node<'a> {
    Elem(Elem<'a>),
    /// text, whitespace, comments, processing instructions, CDATA
    Other(&'a [u8]),
}

struct Elem<'a> {
    raw: &'a [u8],
    start: &'a [u8],
    name: &'a [u8],
    children: Vec<Node<'a>>,
    /// empty for a self-closing element
    end: &'a [u8],
}

impl Node<'_> {
    fn raw(&self) -> &[u8] {
        match self {
            Node::Elem(e) => e.raw,
            Node::Other(b) => b,
        }
    }
}

fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    b.get(from..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| from + p)
}

/// Index of the `>` closing the tag that starts at `i` (quotes respected).
fn tag_end(b: &[u8], i: usize) -> Option<usize> {
    let mut quote = None;
    for (k, &c) in b.iter().enumerate().skip(i + 1) {
        match (quote, c) {
            (None, b'"' | b'\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, b'>') => return Some(k),
            _ => {}
        }
    }
    None
}

/// Comment, CDATA or processing instruction at `i`: its end (exclusive).
fn special_end(b: &[u8], i: usize) -> Option<Option<usize>> {
    let tail = &b[i..];
    let close: &[u8] = if tail.starts_with(b"<!--") {
        b"-->"
    } else if tail.starts_with(b"<![CDATA[") {
        b"]]>"
    } else if tail.starts_with(b"<?") {
        b"?>"
    } else if tail.starts_with(b"<!") {
        b">"
    } else {
        return Some(None);
    };
    Some(Some(find(b, i + 2, close)? + close.len()))
}

fn parse_elem(b: &[u8], i: usize, depth: usize) -> Option<(Elem<'_>, usize)> {
    if depth > 256 {
        return None;
    }
    let e = tag_end(b, i)?;
    let start = &b[i..=e];
    let name_end = start
        .iter()
        .position(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>'))?;
    let name = &start[1..name_end];
    if start.ends_with(b"/>") {
        let elem = Elem {
            raw: start,
            start,
            name,
            children: Vec::new(),
            end: &[],
        };
        return Some((elem, e + 1));
    }
    let mut children = Vec::new();
    let mut j = e + 1;
    // line breaks and indentation between elements (a pretty-printed file; rhwp writes
    // none) go with the node that follows, so children line up with rhwp's
    let mut ws: Option<usize> = None;
    loop {
        if j >= b.len() {
            return None;
        }
        let from = ws.take().unwrap_or(j);
        if b[j..].starts_with(b"</") {
            let k = tag_end(b, j)?;
            if b[j + 2..k].trim_ascii() != name {
                return None;
            }
            let elem = Elem {
                raw: &b[i..=k],
                start,
                name,
                children,
                end: &b[from..=k],
            };
            return Some((elem, k + 1));
        }
        if b[j] == b'<' {
            if let Some(k) = special_end(b, j)? {
                children.push(Node::Other(&b[from..k]));
                j = k;
            } else {
                let (mut child, k) = parse_elem(b, j, depth + 1)?;
                child.raw = &b[from..k];
                children.push(Node::Elem(child));
                j = k;
            }
        } else {
            let k = find(b, j, b"<").unwrap_or(b.len());
            let text = &b[j..k];
            // spaces inside a text element (`hp:t`) are text, line breaks never are
            let text_elem = name.rsplit(|&c| c == b':').next() == Some(b"t");
            if text.trim_ascii().is_empty() && k < b.len() && (text.contains(&b'\n') || !text_elem)
            {
                ws = Some(from);
            } else {
                children.push(Node::Other(&b[from..k]));
            }
            j = k;
        }
    }
}

/// (text before the root, root, text after it)
fn parse_doc(b: &[u8]) -> Option<(&[u8], Elem<'_>, &[u8])> {
    let mut i = 0;
    loop {
        while i < b.len() && b[i] != b'<' {
            if !b[i].is_ascii_whitespace() && !(i < 3 && b.starts_with(b"\xEF\xBB\xBF")) {
                return None;
            }
            i += 1;
        }
        match special_end(b, i)? {
            Some(k) => i = k,
            None => break,
        }
    }
    let (root, k) = parse_elem(b, i, 0)?;
    Some((&b[..i], root, &b[k..]))
}

/// An element whose content is compared as a whole: self-closing, or holding text.
fn atomic(e: &Elem) -> bool {
    e.end.is_empty()
        || e.children.iter().any(|c| match c {
            Node::Other(t) => {
                let t = t.trim_ascii_start();
                !t.starts_with(b"<") && !t.is_empty()
            }
            Node::Elem(_) => false,
        })
}

/// Elements carrying an `id`, by (name, id); `None` when the id is used more than once.
type Ids<'a> = HashMap<(&'a [u8], &'a [u8]), Option<&'a Elem<'a>>>;

/// Where the unedited elements are, for elements the edit moved to another parent
/// (rhwp splits a run when text with a new character shape is typed into it).
struct Ctx<'a> {
    orig: Ids<'a>,
    base: Ids<'a>,
}

fn id_of(start: &[u8]) -> Option<&[u8]> {
    let i = find(start, 0, b" id=\"")? + 5;
    let v = &start[i..i + start[i..].iter().position(|&c| c == b'"')?];
    (!v.is_empty()).then_some(v)
}

fn collect_ids<'a>(e: &'a Elem<'a>, ids: &mut Ids<'a>) {
    if let Some(id) = id_of(e.start) {
        ids.entry((e.name, id))
            .and_modify(|v| *v = None)
            .or_insert(Some(e));
    }
    for c in &e.children {
        if let Node::Elem(c) = c {
            collect_ids(c, ids);
        }
    }
}

/// Write an element of the edited output, putting back the original bytes of any
/// element inside it that rhwp wrote exactly as in the unedited output.
fn emit_new(n: &Node, cx: &Ctx, out: &mut Vec<u8>) {
    match n {
        Node::Elem(e) => emit_new_elem(e, cx, out),
        Node::Other(t) => out.extend_from_slice(t),
    }
}

fn emit_new_elem(n: &Elem, cx: &Ctx, out: &mut Vec<u8>) {
    if let Some(id) = id_of(n.start) {
        if let (Some(Some(b)), Some(Some(o))) =
            (cx.base.get(&(n.name, id)), cx.orig.get(&(n.name, id)))
        {
            if b.raw == n.raw {
                out.extend_from_slice(o.raw);
                return;
            }
        }
    }
    if atomic(n) {
        out.extend_from_slice(n.raw);
        return;
    }
    out.extend_from_slice(n.start);
    for c in &n.children {
        emit_new(c, cx, out);
    }
    out.extend_from_slice(n.end);
}

fn merge_elem(o: &Elem, b: &Elem, n: &Elem, cx: &Ctx, out: &mut Vec<u8>) {
    if b.raw == n.raw {
        out.extend_from_slice(o.raw);
        return;
    }
    // the original's indentation before the element stays
    out.extend_from_slice(&o.raw[..o.start.as_ptr() as usize - o.raw.as_ptr() as usize]);
    if atomic(o) || atomic(b) || atomic(n) {
        emit_new_elem(n, cx, out);
        return;
    }
    if o.children.len() != b.children.len() {
        if merge_with_extras(o, b, n, cx, out) {
            return;
        }
        match merge_regrouped(
            &refs(&o.children),
            &refs(&b.children),
            &refs(&n.children),
            cx,
        ) {
            Some(pieces) => {
                out.extend_from_slice(if b.start == n.start { o.start } else { n.start });
                pieces.iter().for_each(|p| out.extend_from_slice(p));
                out.extend_from_slice(o.end);
            }
            None => emit_new_elem(n, cx, out),
        }
        return;
    }
    // attributes the edit did not change keep their original spelling (and the
    // attributes rhwp does not write)
    out.extend_from_slice(if b.start == n.start { o.start } else { n.start });
    merge_children(&o.children, &b.children, &n.children, cx, out);
    out.extend_from_slice(o.end);
}

fn refs<'a, 'b>(v: &'b [Node<'a>]) -> Vec<&'b Node<'a>> {
    v.iter().collect()
}

/// `o` and `b` have the same length: child `k` of base is child `k` of the original.
fn merge_children(o: &[Node], b: &[Node], n: &[Node], cx: &Ctx, out: &mut Vec<u8>) {
    for piece in merge_aligned_refs(&refs(o), &refs(b), &refs(n), cx) {
        out.extend_from_slice(&piece);
    }
}

/// The merged bytes for each child of `n`, in order (children of `o` the edit
/// removed are left out).
/// Lengths of the common prefix and suffix of `b` and `n`.
fn bounds(b: &[&Node], n: &[&Node]) -> (usize, usize) {
    let mut p = 0;
    while p < b.len() && p < n.len() && b[p].raw() == n[p].raw() {
        p += 1;
    }
    let mut s = 0;
    while s < b.len() - p && s < n.len() - p && b[b.len() - 1 - s].raw() == n[n.len() - 1 - s].raw()
    {
        s += 1;
    }
    (p, s)
}

/// Children only the original has (elements rhwp does not write at all, such as
/// `hh:binDataList`) are set aside, the rest is merged, and they go back before the
/// child they preceded. False when the children do not line up that way.
fn merge_with_extras(o: &Elem, b: &Elem, n: &Elem, cx: &Ctx, out: &mut Vec<u8>) -> bool {
    let in_b = |name: &[u8]| {
        b.children
            .iter()
            .any(|c| matches!(c, Node::Elem(e) if e.name == name))
    };
    // extras[k]: the original-only children before matched child k (the last: after all)
    let mut matched: Vec<&Node> = Vec::new();
    let mut extras: Vec<Vec<&Node>> = vec![Vec::new()];
    let mut j = 0;
    for c in &o.children {
        let pairs = match (c, b.children.get(j)) {
            (Node::Elem(x), Some(Node::Elem(y))) => x.name == y.name,
            (Node::Other(_), Some(Node::Other(_))) => true,
            _ => false,
        };
        if pairs {
            matched.push(c);
            extras.push(Vec::new());
            j += 1;
        } else if matches!(c, Node::Elem(e) if !in_b(e.name)) {
            extras.last_mut().unwrap().push(c);
        } else {
            return false;
        }
    }
    if j != b.children.len() || extras.iter().all(Vec::is_empty) {
        return false;
    }
    let (br, nr) = (refs(&b.children), refs(&n.children));
    let (p, s) = bounds(&br, &nr);
    // the piece of `n` an original child's place maps to
    let at = |k: usize| {
        if k < p {
            k
        } else if k >= br.len() - s {
            nr.len() - (br.len() - k)
        } else {
            p
        }
    };
    let pieces = merge_aligned_refs(&matched, &br, &nr, cx);
    out.extend_from_slice(if b.start == n.start { o.start } else { n.start });
    let mut next = 0;
    for (i, piece) in pieces.iter().enumerate() {
        while next < matched.len() && at(next) <= i {
            extras[next]
                .iter()
                .for_each(|c| out.extend_from_slice(c.raw()));
            next += 1;
        }
        out.extend_from_slice(piece);
    }
    for e in &extras[next..] {
        e.iter().for_each(|c| out.extend_from_slice(c.raw()));
    }
    out.extend_from_slice(o.end);
    true
}

/// `o` in `b`'s order: as it is when child `k` of each is the same kind of node, or
/// reordered by element name when the original lists the same elements in another
/// order (each name once). `None` when neither holds.
fn align<'a, 'b>(o: &[&'b Node<'a>], b: &[&'b Node<'a>]) -> Option<Vec<&'b Node<'a>>> {
    let kind = |c: &Node<'a>| match c {
        Node::Elem(e) => Some(e.name),
        Node::Other(_) => None,
    };
    if o.len() != b.len() {
        return None;
    }
    if o.iter().zip(b).all(|(x, y)| kind(x) == kind(y)) {
        return Some(o.to_vec());
    }
    let mut out = Vec::with_capacity(b.len());
    for y in b {
        let name = kind(y)?;
        let mut same = o.iter().filter(|x| kind(x) == Some(name));
        let (Some(x), None) = (same.next(), same.next()) else {
            return None;
        };
        out.push(*x);
    }
    Some(out)
}

fn merge_aligned_refs(o: &[&Node], b: &[&Node], n: &[&Node], cx: &Ctx) -> Vec<Vec<u8>> {
    let Some(o) = align(o, b) else {
        return n
            .iter()
            .map(|c| {
                let mut out = Vec::new();
                emit_new(c, cx, &mut out);
                out
            })
            .collect();
    };
    let o = &o[..];
    let (p, s) = bounds(b, n);
    let mut pieces: Vec<Vec<u8>> = o[..p].iter().map(|c| c.raw().to_vec()).collect();
    let (bm, nm) = (&b[p..b.len() - s], &n[p..n.len() - s]);
    if bm.len() == nm.len() {
        let single = bm.len() == 1;
        for (k, (bc, nc)) in bm.iter().zip(nm).enumerate() {
            let mut out = Vec::new();
            match (o[p + k], *bc, *nc) {
                // one changed element is the edited one; in a longer run a pair must also
                // keep its start tag (id, properties), so a deleted-and-inserted element
                // is not taken for an edited one and given the other's original content
                (Node::Elem(oe), Node::Elem(be), Node::Elem(ne))
                    if oe.name == be.name
                        && be.name == ne.name
                        && (single || be.start == ne.start) =>
                {
                    merge_elem(oe, be, ne, cx, &mut out)
                }
                _ if bc.raw() == nc.raw() => out.extend_from_slice(o[p + k].raw()),
                _ => emit_new(nc, cx, &mut out),
            }
            pieces.push(out);
        }
    } else if let Some(split) = merge_regrouped(&o[p..o.len() - s], bm, nm, cx) {
        pieces.extend(split);
    } else {
        for c in nm {
            let mut out = Vec::new();
            emit_new(c, cx, &mut out);
            pieces.push(out);
        }
    }
    pieces.extend(o[o.len() - s..].iter().map(|c| c.raw().to_vec()));
    pieces
}

/// The same children grouped differently: rhwp splits an `hp:run` where the
/// original had one (and again where text with a new character shape is typed).
/// The children of all the runs are merged together and regrouped as in `n`.
fn merge_regrouped(o: &[&Node], b: &[&Node], n: &[&Node], cx: &Ctx) -> Option<Vec<Vec<u8>>> {
    fn parts<'a, 'b>(v: impl Iterator<Item = &'b Node<'a>>) -> Option<Vec<&'b Elem<'a>>> {
        v.map(|c| match c {
            Node::Elem(e) if !atomic(e) => Some(e),
            _ => None,
        })
        .collect()
    }
    let (op, bp, np) = (
        parts(o.iter().copied())?,
        parts(b.iter().copied())?,
        parts(n.iter().copied())?,
    );
    let name = op.first()?.name;
    if op.iter().chain(&bp).chain(&np).any(|e| e.name != name) || np.is_empty() {
        return None;
    }
    let of: Vec<&Node> = op.iter().flat_map(|e| e.children.iter()).collect();
    let bf: Vec<&Node> = bp.iter().flat_map(|e| e.children.iter()).collect();
    let nf: Vec<&Node> = np.iter().flat_map(|e| e.children.iter()).collect();
    if of.len() != bf.len() {
        return None;
    }
    let mut merged = merge_aligned_refs(&of, &bf, &nf, cx).into_iter();
    let mut pieces = Vec::new();
    for (k, e) in np.iter().enumerate() {
        let mut out = Vec::new();
        out.extend_from_slice(if k == 0 && e.start == bp.first()?.start {
            op[0].start
        } else {
            e.start
        });
        for _ in &e.children {
            out.extend(merged.next()?);
        }
        out.extend_from_slice(e.end);
        pieces.push(out);
    }
    Some(pieces)
}

/// Merge one XML part; `None` if any of the three does not parse or the roots differ.
fn merge_part(orig: &[u8], base: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    merge_part_as_is(orig, base, new).or_else(|| {
        // A package written with other prefixes for Hancom's namespaces (`ns0:` for `hh:`,
        // as some tools write it) matches rhwp's element names once the prefixes are the
        // same: the same XML, so the original's content can be kept.
        merge_part_as_is(&with_prefixes_of(orig, base)?, base, new)
    })
}

/// `xmlns:P="uri"` declarations on the root element of `xml`.
fn root_prefixes(xml: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let (_, root, _) = parse_doc(xml)?;
    let mut out = Vec::new();
    let mut i = 0;
    let start = root.start;
    while let Some(k) = find(start, i, b"xmlns:") {
        let name_end = k + 6 + start[k + 6..].iter().position(|&c| c == b'=')?;
        let q = *start.get(name_end + 1)?;
        let val_end = name_end + 2 + start[name_end + 2..].iter().position(|&c| c == q)?;
        out.push((
            start[k + 6..name_end].to_vec(),
            start[name_end + 2..val_end].to_vec(),
        ));
        i = val_end;
    }
    Some(out)
}

/// `orig` with each namespace prefix renamed to the one `base` declares for the same URI;
/// `None` when nothing differs or the renaming could clash.
fn with_prefixes_of(orig: &[u8], base: &[u8]) -> Option<Vec<u8>> {
    let (op, bp) = (root_prefixes(orig)?, root_prefixes(base)?);
    let mut map: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    for (p, uri) in &op {
        if let Some((q, _)) = bp.iter().find(|(_, u)| u == uri) {
            if q != p {
                map.insert(p.clone(), q.clone());
            }
        }
    }
    if map.is_empty() {
        return None;
    }
    // a target prefix the original already uses for something else would merge two namespaces
    if map
        .values()
        .any(|q| op.iter().any(|(p, _)| p == q && !map.contains_key(p)))
    {
        return None;
    }
    let rename = |name: &[u8], out: &mut Vec<u8>| {
        let (prefix, local, xmlns) = match name.strip_prefix(b"xmlns:") {
            Some(p) => (p, &b""[..], true),
            None => match name.iter().position(|&c| c == b':') {
                Some(c) => (&name[..c], &name[c..], false),
                None => (&b""[..], name, false),
            },
        };
        match map.get(prefix) {
            Some(q) if xmlns => {
                out.extend_from_slice(b"xmlns:");
                out.extend_from_slice(q);
            }
            Some(q) => {
                out.extend_from_slice(q);
                out.extend_from_slice(local);
            }
            None => out.extend_from_slice(name),
        }
    };
    let mut out = Vec::with_capacity(orig.len());
    let mut i = 0;
    while i < orig.len() {
        if orig[i] != b'<' {
            out.push(orig[i]);
            i += 1;
            continue;
        }
        if let Some(k) = special_end(orig, i)? {
            out.extend_from_slice(&orig[i..k]);
            i = k;
            continue;
        }
        let end = tag_end(orig, i)?;
        let tag = &orig[i..=end];
        // `<` or `</`, then the element name
        let mut j = if tag.get(1) == Some(&b'/') { 2 } else { 1 };
        out.extend_from_slice(&tag[..j]);
        let name_len = tag[j..]
            .iter()
            .position(|c| c.is_ascii_whitespace() || *c == b'/' || *c == b'>')?;
        rename(&tag[j..j + name_len], &mut out);
        j += name_len;
        // attributes: name="value", values copied as they are
        while j < tag.len() {
            let c = tag[j];
            if c.is_ascii_whitespace() || c == b'/' || c == b'>' {
                out.push(c);
                j += 1;
                continue;
            }
            let eq = j + tag[j..].iter().position(|&c| c == b'=')?;
            rename(&tag[j..eq], &mut out);
            let q = *tag.get(eq + 1)?;
            let close = eq + 2 + tag[eq + 2..].iter().position(|&c| c == q)?;
            out.extend_from_slice(&tag[eq..=close]);
            j = close + 1;
        }
        i = end + 1;
    }
    Some(out)
}

fn merge_part_as_is(orig: &[u8], base: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let (op, o, oe) = parse_doc(orig)?;
    let (_, b, _) = parse_doc(base)?;
    let (_, n, _) = parse_doc(new)?;
    if o.name != b.name || b.name != n.name {
        return None;
    }
    let mut cx = Ctx {
        orig: HashMap::new(),
        base: HashMap::new(),
    };
    collect_ids(&o, &mut cx.orig);
    collect_ids(&b, &mut cx.base);
    let mut out = Vec::with_capacity(new.len());
    out.extend_from_slice(op);
    merge_elem(&o, &b, &n, &cx, &mut out);
    out.extend_from_slice(oe);
    Some(out)
}

fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".hpf") || name.ends_with(".rdf")
}

type Archive<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

fn read(z: &mut Archive, name: &str) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    z.by_name(name)
        .map_err(|e| format!("{name}: {e}"))?
        .read_to_end(&mut v)
        .map_err(|e| format!("{name}: {e}"))?;
    Ok(v)
}

/// The merged package (see the module comment). Entry order follows the original,
/// entries only the edit created come last.
pub fn merge(orig: &[u8], base: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let open = |b| zip::ZipArchive::new(Cursor::new(b)).map_err(|e| e.to_string());
    let (mut oz, mut bz, mut nz): (Archive, Archive, Archive) =
        (open(orig)?, open(base)?, open(new)?);
    let names = |z: &Archive| z.file_names().map(str::to_owned).collect::<Vec<_>>();
    let (onames, bnames, nnames) = (names(&oz), names(&bz), names(&nz));
    // keep the original's order, which file_names() does not promise
    let mut order: Vec<(usize, String)> = onames
        .iter()
        .map(|n| (oz.index_for_name(n).unwrap_or(usize::MAX), n.clone()))
        .collect();
    order.sort();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = |name: &str, method| {
        zip::write::SimpleFileOptions::default().compression_method(if name == "mimetype" {
            zip::CompressionMethod::Stored
        } else {
            method
        })
    };
    let deflated = zip::CompressionMethod::Deflated;
    let err = |e: zip::result::ZipError| e.to_string();
    let mut exported_as: Vec<String> = Vec::new();
    for (idx, name) in &order {
        let in_base = bnames.contains(name);
        let in_new = nnames.contains(name);
        let copy = if !in_new {
            // gone from the edited output: deleted by the edit, or never written by rhwp
            let found = (!in_base && !is_xml(name))
                .then(|| renamed(&mut oz, &mut bz, &mut nz, name, &onames, &nnames))
                .transpose()?
                .flatten();
            if let Some((r, _)) = &found {
                // rhwp's copy under its own name is not written next to the original's
                exported_as.push(r.clone());
            }
            match found.and_then(|(_, nb)| nb) {
                // rhwp wrote this part under another name (ole1.ole → image1.OLE) and
                // the edit changed it (차트 데이터): the original's name gets the new bytes
                Some(nb) => {
                    let method = oz.by_index_raw(*idx).map_err(err)?.compression();
                    w.start_file(name.as_str(), opts(name, method))
                        .map_err(err)?;
                    w.write_all(&nb).map_err(|e| e.to_string())?;
                    false
                }
                None => !in_base,
            }
        } else if in_base {
            let (bb, nb) = (read(&mut bz, name)?, read(&mut nz, name)?);
            if bb == nb {
                true
            } else {
                let method = oz.by_index_raw(*idx).map_err(err)?.compression();
                let ob = read(&mut oz, name)?;
                let body = is_xml(name)
                    .then(|| merge_part(&ob, &bb, &nb))
                    .flatten()
                    .unwrap_or(nb);
                w.start_file(name.as_str(), opts(name, method))
                    .map_err(err)?;
                w.write_all(&body).map_err(|e| e.to_string())?;
                false
            }
        } else {
            let nb = read(&mut nz, name)?;
            w.start_file(name.as_str(), opts(name, deflated))
                .map_err(err)?;
            w.write_all(&nb).map_err(|e| e.to_string())?;
            false
        };
        if copy {
            w.raw_copy_file(oz.by_index_raw(*idx).map_err(err)?)
                .map_err(err)?;
        }
    }
    for name in nnames
        .iter()
        .filter(|n| !onames.contains(n) && !exported_as.contains(n))
    {
        let nb = read(&mut nz, name)?;
        w.start_file(name.as_str(), opts(name, deflated))
            .map_err(err)?;
        w.write_all(&nb).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(err)?.into_inner())
}

/// (rhwp's name, edited bytes if changed).
type Renamed = (String, Option<Vec<u8>>);

/// rhwp's name for the original's binary part `name` when it exported the same bytes
/// under a name of its own (ole1.ole → image1.OLE), with the edited bytes if the edit
/// changed them there.
fn renamed(
    oz: &mut Archive,
    bz: &mut Archive,
    nz: &mut Archive,
    name: &str,
    onames: &[String],
    nnames: &[String],
) -> Result<Option<Renamed>, String> {
    let ob = read(oz, name)?;
    for r in nnames.iter().filter(|r| !onames.contains(r) && !is_xml(r)) {
        let Ok(bb) = read(bz, r) else { continue };
        if bb == ob {
            let nb = read(nz, r)?;
            return Ok(Some((r.clone(), (nb != bb).then_some(nb))));
        }
    }
    Ok(None)
}

/// The same entries with the same contents, except line breaks and indentation
/// between XML tags (rhwp carries some of the original's over verbatim).
pub fn same_package(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    let open = |b| zip::ZipArchive::new(Cursor::new(b)).ok();
    let (Some(mut az), Some(mut bz)) = (open(a), open(b)) else {
        return false;
    };
    let names = |z: &Archive| z.file_names().map(str::to_owned).collect::<Vec<_>>();
    let (mut an, mut bn) = (names(&az), names(&bz));
    an.sort();
    bn.sort();
    if an != bn {
        return false;
    }
    an.iter()
        .all(|n| match (read(&mut az, n), read(&mut bz, n)) {
            (Ok(x), Ok(y)) => x == y || (is_xml(n) && squeeze(&x) == squeeze(&y)),
            _ => false,
        })
}

/// `x` without whitespace-only text that holds a line break between two tags.
fn squeeze(x: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(x.len());
    let mut i = 0;
    while i < x.len() {
        if x[i] == b'>' {
            out.push(b'>');
            let j = i
                + 1
                + x[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_whitespace())
                    .count();
            if j < x.len() && x[j] == b'<' && x[i + 1..j].contains(&b'\n') {
                i = j;
                continue;
            }
            i += 1;
        } else {
            out.push(x[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(o: &str, b: &str, n: &str) -> String {
        String::from_utf8(merge_part(o.as_bytes(), b.as_bytes(), n.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn unedited_elements_keep_original_bytes() {
        // the original has an element rhwp drops (x:keep) and its own attribute order
        let o = r#"<?xml version="1.0"?><r><p a="1"  b="2"><x:keep/><t>one</t></p><p><t>two</t></p></r>"#;
        let b = r#"<r><p b="2" a="1"><t>one</t></p><p><t>two</t></p></r>"#;
        let n = r#"<r><p b="2" a="1"><t>one</t></p><p><t>TWO</t></p></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<?xml version="1.0"?><r><p a="1"  b="2"><x:keep/><t>one</t></p><p><t>TWO</t></p></r>"#
        );
    }

    #[test]
    fn other_prefixes_for_the_same_namespaces_still_merge() {
        // `ns0:` where rhwp writes `hh:`; the original's extra element must survive
        let o = r#"<?xml version="1.0"?><!-- <ns0:c> --><ns0:r xmlns:ns0="urn:h" xmlns:x="urn:x"><ns0:f/><x:keep v="ns0:z"/><ns0:c ns0:n="1"><ns0:t>a</ns0:t></ns0:c><ns0:s/></ns0:r>"#;
        let b = r#"<hh:r xmlns:hh="urn:h" xmlns:x="urn:x"><hh:f/><hh:c hh:n="1"><hh:t>a</hh:t></hh:c><hh:s/></hh:r>"#;
        let n = r#"<hh:r xmlns:hh="urn:h" xmlns:x="urn:x"><hh:f/><hh:c hh:n="2"><hh:t>a</hh:t></hh:c><hh:s/></hh:r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<?xml version="1.0"?><!-- <ns0:c> --><hh:r xmlns:hh="urn:h" xmlns:x="urn:x"><hh:f/><x:keep v="ns0:z"/><hh:c hh:n="2"><hh:t>a</hh:t></hh:c><hh:s/></hh:r>"#
        );
        // a prefix the original already uses for another namespace is not borrowed
        let o = r#"<ns0:r xmlns:ns0="urn:h" xmlns:hh="urn:other"><ns0:t>one</ns0:t></ns0:r>"#;
        assert!(with_prefixes_of(o.as_bytes(), b.as_bytes()).is_none());
    }

    #[test]
    fn edits_inside_a_paragraph_keep_its_untouched_children() {
        let o = r#"<r><p><run><secPr><presentation/></secPr><t>a</t></run></p></r>"#;
        let b = r#"<r><p><run><secPr/><t>a</t></run></p></r>"#;
        let n = r#"<r><p><run><secPr/><t>Xa</t></run></p></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><p><run><secPr><presentation/></secPr><t>Xa</t></run></p></r>"#
        );
    }

    #[test]
    fn appended_items_join_the_original_list() {
        // a new char shape for new formatting: the list grows, its count changes
        let o = r#"<r><h c="2"><i id="0" k="o"/><i id="1"/></h><p/></r>"#;
        let b = r#"<r><h c="2"><i id="0"/><i id="1"/></h><p/></r>"#;
        let n = r#"<r><h c="3"><i id="0"/><i id="1"/><i id="2"/></h><p/></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><h c="3"><i id="0" k="o"/><i id="1"/><i id="2"/></h><p/></r>"#
        );
    }

    #[test]
    fn unaligned_changes_take_the_edit_rather_than_guess() {
        // h changed and p deleted: pairing by position or name could move original
        // content into the wrong element, so the changed range comes from the edit
        let o = r#"<r><h k="o"><i/></h><p/></r>"#;
        let b = r#"<r><h><i/></h><p/></r>"#;
        let n = r#"<r><h><i/><j/></h></r>"#;
        assert_eq!(m(o, b, n), n);
    }

    #[test]
    fn line_breaks_between_elements_do_not_misalign() {
        let o = "<r>\n  <p><t>a</t><x:keep/></p>\n  <p><t>b</t></p>\n</r>";
        let b = "<r><p><t>a</t></p><p><t>b</t></p></r>";
        let n = "<r><p><t>a</t></p><p><t>B</t></p></r>";
        assert_eq!(
            m(o, b, n),
            "<r>\n  <p><t>a</t><x:keep/></p>\n  <p><t>B</t></p>\n</r>"
        );
    }

    #[test]
    fn runs_rhwp_splits_keep_their_original_children() {
        // one original run; rhwp writes it as two, and typing changes the second
        let o = r#"<r><p><run c="0"><sec><hdr/></sec><ctrl/><t>a</t></run></p></r>"#;
        let b = r#"<r><p><run c="0"><sec/><ctrl/></run><run c="0"><t>a</t></run></p></r>"#;
        let n = r#"<r><p><run c="0"><sec/><ctrl/></run><run c="0"><t>Xa</t></run></p></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><p><run c="0"><sec><hdr/></sec><ctrl/></run><run c="0"><t>Xa</t></run></p></r>"#
        );
        // typing with a new shape splits one run into two: the shape moves along
        let o = r#"<r><p><run c="0"><t>a</t><pic id="7"><shadow/></pic></run></p></r>"#;
        let b = r#"<r><p><run c="0"><t>a</t><pic id="7"/></run></p></r>"#;
        let n = r#"<r><p><run c="0"><t>a</t></run><run c="1"><t>X</t><pic id="7"/></run></p></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><p><run c="0"><t>a</t></run><run c="1"><t>X</t><pic id="7"><shadow/></pic></run></p></r>"#
        );
    }

    #[test]
    fn elements_rhwp_never_writes_stay_in_place() {
        // hh:binDataList exists only in the original; a changed sibling must not drop it
        let o = r#"<r><f/><bin><i/></bin><c n="1"><t>a</t></c><s/></r>"#;
        let b = r#"<r><f/><c n="1"><t>a</t></c><s/></r>"#;
        let n = r#"<r><f/><c n="2"><t>a</t></c><s/></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><f/><bin><i/></bin><c n="2"><t>a</t></c><s/></r>"#
        );
        // also when the edit changes what follows it
        let n = r#"<r><f/><c n="1"><t>a</t></c><s/><s/></r>"#;
        assert_eq!(
            m(o, b, n),
            r#"<r><f/><bin><i/></bin><c n="1"><t>a</t></c><s/><s/></r>"#
        );
    }

    #[test]
    fn line_breaks_between_tags_are_not_differences() {
        assert_eq!(squeeze(b"<a>\n  <b> x </b>\n</a>"), b"<a><b> x </b></a>");
        assert_ne!(squeeze(b"<t> </t>"), squeeze(b"<t></t>"));
    }

    #[test]
    fn children_in_another_order_pair_by_name() {
        let o = r#"<r><l><c><x/></c><f/><b/></l></r>"#;
        let b = r#"<r><l><f/><b/><c/></l></r>"#;
        let n = r#"<r><l><f/><b k="1"/><c/></l></r>"#;
        assert_eq!(m(o, b, n), r#"<r><l><f/><b k="1"/><c><x/></c></l></r>"#);
    }

    #[test]
    fn indentation_without_line_breaks_is_not_a_child() {
        let o = "<r>  <p><t>a</t></p>  <p><t> <tab/></t></p></r>";
        let b = "<r><p><t>a</t></p><p><t> <tab/></t></p></r>";
        let n = "<r><p><t>A</t></p><p><t> <tab/></t></p></r>";
        assert_eq!(
            m(o, b, n),
            "<r>  <p><t>A</t></p>  <p><t> <tab/></t></p></r>"
        );
    }

    #[test]
    fn mismatched_shapes_fall_back_to_the_edit() {
        // the original has one more <b> than base: which one rhwp wrote is unknown
        let o = r#"<r><p><a/><b/><b/></p></r>"#;
        let b = r#"<r><p><a/><b/></p></r>"#;
        let n = r#"<r><p><a/><B/></p></r>"#;
        assert_eq!(m(o, b, n), n);
        assert!(merge_part(b"<r>", b.as_bytes(), n.as_bytes()).is_none());
    }
}
