//! Thêm / xoá 1 dòng bảng, sửa thẳng trên XML gốc. Dòng khác giữ nguyên byte
//! (trừ ô gộp dọc phải nối lại).

use crate::changes::{elements, Elem};
use crate::error::{AppError, AppResult};

fn refuse<T>(why: &str) -> AppResult<T> {
    Err(AppError(format!("NOT done: {why}")))
}

#[derive(Clone, Copy, PartialEq)]
enum Merge {
    None,
    Restart,
    Continue,
}

struct Cell<'a> {
    elem: &'a Elem,
    /// <w:tcPr> nếu có
    props: Option<&'a Elem>,
    column: u32,
    merge: Merge,
}

fn inside(outer: &Elem, inner: &Elem) -> bool {
    outer.start < inner.start && inner.end <= outer.end
}

// `all` được sắp theo byte bắt đầu, nên tìm con/cha không phải quét cả file.

fn sorted(xml: &str) -> AppResult<Vec<Elem>> {
    let mut all = elements(xml)?;
    all.sort_unstable_by_key(|e| e.start);
    Ok(all)
}

/// Mọi element nằm bên trong `outer`.
fn within<'a>(all: &'a [Elem], outer: &Elem) -> &'a [Elem] {
    let from = all.partition_point(|e| e.start <= outer.start);
    let to = all.partition_point(|e| e.start < outer.end);
    &all[from..to]
}

/// Phần tử `name` gần nhất bao quanh `inner`.
fn around<'a>(all: &'a [Elem], name: &str, inner: &Elem) -> Option<&'a Elem> {
    let before = all.partition_point(|e| e.start < inner.start);
    all[..before].iter().rev().find(|e| e.name == name && inside(e, inner))
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.split(&format!(" {name}=\"")).nth(1)?.split('"').next()
}

/// Các ô của 1 dòng, kèm cột lưới và trạng thái gộp dọc.
fn cells<'a>(xml: &str, all: &'a [Elem], row: &Elem) -> Vec<Cell<'a>> {
    // con của riêng dòng này (không lấy của bảng lồng)
    let own = |name: &'static str| -> Vec<&Elem> {
        within(all, row)
            .iter()
            .filter(|e| e.name == name && around(all, "w:tr", e).is_some_and(|r| r.start == row.start))
            .collect()
    };
    let value = |outer: &Elem, name: &str| {
        first(all, name, outer)
            .and_then(|e| attr(&xml[e.start..e.open_end], "w:val")?.parse::<u32>().ok())
    };
    let mut column = own("w:trPr").first().and_then(|p| value(p, "w:gridBefore")).unwrap_or(0);
    own("w:tc")
        .into_iter()
        .map(|tc| {
            // tcPr đứng đầu ô nên cái đầu tiên là của chính ô này
            let props = within(all, tc).first().filter(|e| e.name == "w:tcPr");
            let merge = match props.and_then(|p| first(all, "w:vMerge", p)) {
                Some(m) if attr(&xml[m.start..m.open_end], "w:val") == Some("restart") => Merge::Restart,
                Some(_) => Merge::Continue,
                None => Merge::None,
            };
            let cell = Cell { elem: tc, props, column, merge };
            column += props.and_then(|p| value(p, "w:gridSpan")).unwrap_or(1);
            cell
        })
        .collect()
}

/// (danh sách element, dòng chứa paragraph, mọi dòng cùng bảng, vị trí dòng)
fn locate(all: &[Elem], paragraph_start: usize) -> AppResult<(Vec<&Elem>, usize, &Elem)> {
    let Some(para) = all.iter().find(|e| e.name == "w:p" && e.start == paragraph_start) else {
        return refuse("paragraph not found");
    };
    let Some(mut row) = around(all, "w:tr", para) else { return refuse("the cursor is not in a table") };
    // bảng lồng: buffer chỉ vẽ dòng của bảng ngoài cùng -> thao tác trên dòng đó
    while let Some(outer) = around(all, "w:tr", row) {
        row = outer;
    }
    let table = around(all, "w:tbl", row).ok_or_else(|| AppError("Row outside a table".to_string()))?;
    let rows: Vec<&Elem> = within(all, table)
        .iter()
        .filter(|e| e.name == "w:tr" && around(all, "w:tbl", e).is_some_and(|t| t.start == table.start))
        .collect();
    let at = rows.iter().position(|r| r.start == row.start).unwrap_or(0);
    Ok((rows, at, table))
}

/// Xoá mọi element `names` nằm trong đoạn XML.
fn strip(fragment: &str, names: &[&str]) -> AppResult<String> {
    let mut cuts: Vec<(usize, usize)> =
        elements(fragment)?.iter().filter(|e| names.contains(&e.name.as_str())).map(|e| (e.start, e.end)).collect();
    cuts.sort_unstable();
    let mut out = String::new();
    let mut at = 0;
    for (start, end) in cuts {
        if start >= at {
            out.push_str(&fragment[at..start]);
            at = end;
        }
    }
    out.push_str(&fragment[at..]);
    Ok(out)
}

/// Phần tử đầu tiên `name` bên trong `outer`.
fn first<'a>(all: &'a [Elem], name: &str, outer: &Elem) -> Option<&'a Elem> {
    within(all, outer).iter().find(|e| e.name == name)
}

/// Chèn 1 dòng trống cùng định dạng ngay trên/dưới dòng chứa paragraph.
pub fn add(xml: &str, paragraph_start: usize, above: bool) -> AppResult<String> {
    let all = sorted(xml)?;
    let (rows, at, _) = locate(&all, paragraph_start)?;
    let row = rows[at];
    let source = cells(xml, &all, row);
    let below_cells = rows.get(at + 1).map(|r| cells(xml, &all, r)).unwrap_or_default();
    let slice = |e: &Elem| &xml[e.start..e.end];

    let mut new_row = String::from("<w:tr>");
    let direct = |name: &str| {
        within(&all, row)
            .iter()
            .find(|e| e.name == name && around(&all, "w:tr", e).is_some_and(|r| r.start == row.start))
    };
    if let Some(e) = direct("w:tblPrEx") {
        new_row.push_str(slice(e));
    }
    if let Some(e) = direct("w:trPr") {
        let mut drop = vec!["w:ins", "w:del", "w:trPrChange", "w:cnfStyle"];
        // dòng tiêu đề lặp lại phải liền nhau ở đầu bảng
        let next_is_header = rows.get(at + 1).is_some_and(|r| first(&all, "w:tblHeader", r).is_some());
        if !above && !next_is_header {
            drop.push("w:tblHeader");
        }
        new_row.push_str(&strip(slice(e), &drop)?);
    }
    for cell in &source {
        // dòng mới nằm trong vùng gộp dọc thì ô của nó nối tiếp vùng đó
        let continues = if above {
            cell.merge == Merge::Continue
        } else {
            cell.merge != Merge::None
                && below_cells.iter().any(|b| b.column == cell.column && b.merge == Merge::Continue)
        };
        let mut props = match cell.props {
            Some(p) => strip(slice(p), &["w:vMerge", "w:tcPrChange", "w:cellIns", "w:cellDel", "w:cellMerge", "w:cnfStyle"])?,
            None => String::new(),
        };
        if continues {
            if props.is_empty() || props.ends_with("/>") && !props.contains("</") && props.matches('<').count() == 1 {
                props = "<w:tcPr></w:tcPr>".to_string();
            }
            // <w:vMerge> đứng sau tcW, gridSpan, hMerge theo schema
            let kids = crate::xml_emit::children(&props);
            let after = kids
                .iter()
                .filter(|k| matches!(k.0.as_str(), "cnfStyle" | "tcW" | "gridSpan" | "hMerge"))
                .map(|k| k.2)
                .max()
                .or_else(|| props.find('>').map(|i| i + 1))
                .unwrap_or(0);
            props.insert_str(after, "<w:vMerge/>");
        }
        // giữ định dạng đoạn và chữ đầu tiên của ô nguồn, bỏ nội dung
        let mut paragraph = String::new();
        if let Some(p) = first(&all, "w:p", cell.elem) {
            if let Some(ppr) = first(&all, "w:pPr", p) {
                paragraph = strip(slice(ppr), &["w:sectPr", "w:pPrChange", "w:rPrChange", "w:ins", "w:del", "w:cnfStyle"])?;
            }
            if let Some(rpr) = first(&all, "w:r", p).and_then(|r| first(&all, "w:rPr", r)) {
                paragraph.push_str(&format!("<w:r>{}</w:r>", strip(slice(rpr), &["w:rPrChange"])?));
            }
        }
        new_row.push_str(&format!("<w:tc>{props}<w:p>{paragraph}</w:p></w:tc>"));
    }
    new_row.push_str("</w:tr>");

    let pos = if above { row.start } else { row.end };
    Ok(format!("{}{new_row}{}", &xml[..pos], &xml[pos..]))
}

/// Xoá dòng chứa paragraph. Nội dung ô gộp dọc bắt đầu ở dòng này được
/// chuyển xuống dòng kế.
pub fn delete(xml: &str, paragraph_start: usize) -> AppResult<String> {
    let all = sorted(xml)?;
    let (rows, at, _) = locate(&all, paragraph_start)?;
    if rows.len() == 1 {
        return refuse("a table needs at least one row");
    }
    let row = rows[at];
    let gone = &xml[row.start..row.end];
    // field / comment / bookmark bắt đầu trong dòng mà kết thúc bên ngoài
    let count = |what: &str| gone.matches(what).count();
    if count("w:fldCharType=\"begin\"") != count("w:fldCharType=\"end\"")
        || count("<w:commentRangeStart ") != count("<w:commentRangeEnd ")
        || count("<w:bookmarkStart ") != count("<w:bookmarkEnd ")
    {
        return refuse("a field, comment or bookmark starts or ends in this row; use Word");
    }
    // (start, end, thay bằng)
    let mut edits = vec![(row.start, row.end, String::new())];
    if let Some(next) = rows.get(at + 1) {
        let below = cells(xml, &all, next);
        for cell in cells(xml, &all, row).iter().filter(|c| c.merge == Merge::Restart) {
            let Some(heir) = below.iter().find(|b| b.column == cell.column && b.merge == Merge::Continue) else {
                continue;
            };
            let (Some(old), Some(new)) = (cell.props, heir.props) else { continue };
            // ô kế thành ô mở đầu, nhận nội dung của ô bị xoá
            let merge = first(&all, "w:vMerge", new).ok_or_else(|| AppError("vMerge missing".to_string()))?;
            let props = format!(
                "{}<w:vMerge w:val=\"restart\"/>{}",
                &xml[new.start..merge.start],
                &xml[merge.end..new.end]
            );
            let mut content = xml[old.end..cell.elem.close_start].to_string();
            // ô nối tiếp thường rỗng; nếu có nội dung thì giữ lại phía sau
            let own = &xml[new.end..heir.elem.close_start];
            if ["<w:t>", "<w:t ", "<w:drawing", "<w:pict", "<w:object", "<w:sym ", "<w:fldChar", "<m:oMath"]
                .iter()
                .any(|tag| own.contains(tag))
            {
                content.push_str(own);
            }
            edits.push((new.start, heir.elem.close_start, format!("{props}{content}")));
        }
    }
    edits.sort_by_key(|e| e.0);
    let mut out = xml.to_string();
    for (start, end, text) in edits.into_iter().rev() {
        out.replace_range(start..end, &text);
    }
    Ok(out)
}
