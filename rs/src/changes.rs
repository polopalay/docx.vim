//! Chấp nhận / từ chối toàn bộ track changes. Chỉ xử lý phần làm được chắc
//! chắn (chữ chèn/xoá/chuyển, và đoạn/dòng mới được giữ lại); mọi trường hợp
//! khác từ chối, không ghi file.

use crate::error::{AppError, AppResult};
use quick_xml::events::Event;
use quick_xml::reader::Reader;

const REFUSE: &str = "NOT done: ";

pub struct Elem {
    pub name: String,
    pub start: usize,
    pub open_end: usize,
    pub close_start: usize,
    pub end: usize,
}

/// Mọi element của `xml` (theo thứ tự đóng thẻ).
pub fn elements(xml: &str) -> AppResult<Vec<Elem>> {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<(String, usize, usize)> = Vec::new();
    let mut out = Vec::new();
    loop {
        let start = reader.buffer_position();
        let event = reader.read_event()?;
        let end = reader.buffer_position();
        match event {
            Event::Start(e) => open.push((String::from_utf8_lossy(e.name().as_ref()).into_owned(), start, end)),
            Event::Empty(e) => out.push(Elem {
                name: String::from_utf8_lossy(e.name().as_ref()).into_owned(),
                start,
                open_end: end,
                close_start: end,
                end,
            }),
            Event::End(_) => {
                let (name, s, open_end) = open.pop().ok_or_else(|| AppError("Unbalanced XML".to_string()))?;
                out.push(Elem { name, start: s, open_end, close_start: start, end });
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// Trả về document.xml mới và số thay đổi đã xử lý.
pub fn resolve(xml: &str, accept: bool) -> AppResult<(String, usize)> {
    let all = elements(xml)?;
    // định dạng cũ lưu kèm: chấp nhận = bỏ đi; từ chối phải khôi phục -> không làm
    let format_change = |e: &Elem| {
        e.name.starts_with("w:")
            && (e.name.ends_with("PrChange") || e.name.ends_with("GridChange") || e.name == "w:numberingChange")
    };
    if let Some(e) = all.iter().find(|e| {
        (!accept && format_change(e))
            || matches!(e.name.as_str(), "w:cellIns" | "w:cellDel" | "w:cellMerge")
            || e.name.starts_with("w:customXml") && e.name.ends_with("RangeStart")
    }) {
        return Err(AppError(format!("{REFUSE}the document has {} changes; use Word", e.name)));
    }
    // các khoảng (start, end) sẽ cắt khỏi xml gốc
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut count = 0;
    let old_format: Vec<(usize, usize)> = all.iter().filter(|e| format_change(e)).map(|e| (e.start, e.end)).collect();
    for &(start, end) in &old_format {
        cuts.push((start, end));
        count += 1;
    }
    for e in &all {
        if old_format.iter().any(|&(a, b)| a <= e.start && e.end <= b) {
            continue;
        }
        let inserted = matches!(e.name.as_str(), "w:ins" | "w:moveTo");
        let deleted = matches!(e.name.as_str(), "w:del" | "w:moveFrom");
        if e.name.starts_with("w:move") && e.name.contains("Range") {
            cuts.push((e.start, e.end));
            continue;
        }
        if !inserted && !deleted {
            continue;
        }
        count += 1;
        let keep = inserted == accept;
        if e.open_end != e.end {
            // bọc quanh run: giữ nội dung thì chỉ bỏ 2 thẻ
            if keep {
                cuts.push((e.start, e.open_end));
                cuts.push((e.close_start, e.end));
            } else {
                cuts.push((e.start, e.end));
            }
            continue;
        }
        // thẻ rỗng = đánh dấu cả dấu đoạn / dòng bảng
        cuts.push((e.start, e.end));
        if keep {
            continue;
        }
        // element `name` gần nhất bao quanh `inner`
        let around = |name: &str, inner: &Elem| {
            all.iter()
                .filter(|p| p.name == name && p.start < inner.start && inner.end < p.end)
                .max_by_key(|p| p.start)
        };
        // dấu nằm ngoài paragraph = cả dòng bảng bị bỏ
        let Some(para) = around("w:p", e) else {
            let row = around("w:tr", e).ok_or_else(|| AppError(format!("{REFUSE}unsupported mark; use Word")))?;
            cuts.push((row.start, row.end));
            continue;
        };
        // bỏ cả đoạn: chỉ làm khi đoạn không còn chữ nào ngoài phần bị bỏ
        let removed = |r: &Elem| {
            all.iter().any(|w| {
                matches!(w.name.as_str(), "w:ins" | "w:moveTo" | "w:del" | "w:moveFrom")
                    && matches!(w.name.as_str(), "w:ins" | "w:moveTo") != accept
                    && w.open_end != w.end
                    && w.start < r.start
                    && r.end < w.end
            })
        };
        let keeps_content = all
            .iter()
            .any(|r| r.name == "w:r" && para.start < r.start && r.end < para.end && !removed(r));
        if keeps_content || xml[para.start..para.end].contains("<w:sectPr") {
            return Err(AppError(format!("{REFUSE}two paragraphs would have to be merged; use Word")));
        }
        cuts.push((para.start, para.end));
    }
    // bảng mà mọi dòng đều bị bỏ -> bỏ cả bảng (không để <w:tbl> rỗng)
    for table in all.iter().filter(|e| e.name == "w:tbl") {
        let inside = |r: &&Elem| r.name == "w:tr" && table.start < r.start && r.end < table.end;
        let mut rows = all.iter().filter(inside).peekable();
        if rows.peek().is_some() && rows.all(|r| cuts.contains(&(r.start, r.end))) {
            cuts.push((table.start, table.end));
        }
    }
    cuts.sort_unstable_by_key(|c| (c.0, usize::MAX - c.1));
    let mut out = String::with_capacity(xml.len());
    let mut at = 0;
    for (start, end) in cuts {
        if start >= at {
            out.push_str(&xml[at..start]);
            at = end;
        } else {
            at = at.max(end); // nằm trong đoạn đã cắt
        }
    }
    out.push_str(&xml[at..]);
    if !accept {
        for (from, to) in [("w:delText", "w:t"), ("w:delInstrText", "w:instrText")] {
            for (a, b) in [(' ', ' '), ('>', '>')] {
                out = out.replace(&format!("<{from}{a}"), &format!("<{to}{b}"));
            }
            out = out.replace(&format!("</{from}>"), &format!("</{to}>"));
        }
    }
    // mỗi ô bảng vẫn phải kết thúc bằng paragraph
    for bad in ["</w:tcPr></w:tc>", "<w:tc></w:tc>", "</w:tbl></w:tc>"] {
        if out.matches(bad).count() > xml.matches(bad).count() {
            return Err(AppError(format!("{REFUSE}a table cell would be left without a paragraph; use Word")));
        }
    }
    if crate::parser::parse_document(out.as_bytes())?.paragraphs.is_empty() {
        return Err(AppError(format!("{REFUSE}no paragraph would remain")));
    }
    Ok((out, count))
}
