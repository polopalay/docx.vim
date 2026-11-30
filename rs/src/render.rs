//! Render Document thành output cho Vim plugin. Hybrid approach:
//! - Mỗi paragraph = 1 dòng buffer.
//! - Paragraph trong table cell: prefix '├ ' (cell tiếp), hoặc ngắt row
//!   bằng dòng riêng '├─────┤' giữa các row.
//! - Paragraph trong sdt: prefix '┊ '.
//! - Heading: prefix '# '/'## '/'### ' theo level.
//! - Bullet: prefix '• '. Numbered: '1. '.
//! - Image run (is_drawing=true): hiển thị "[IMAGE: <tên file>]" trong nội
//!   dung (tên file resolve từ rels; fallback "[IMAGE]" nếu không có tên).
//!
//! Metadata blocks @@STYLE@@ và @@PARAMAP@@ y hệt design cũ. Số dòng buffer
//! = số paragraph + số row separator (1 dòng cho mỗi <w:tr> kết thúc).

use crate::model::*;
use crate::numbering::LvlTemplate;
use std::collections::HashMap;

/// Sinh placeholder text cho 1 drawing run. Nếu có media_name (resolve
/// được từ rels) -> "[IMAGE: ten_file.png]"; nếu không -> "[IMAGE]"
/// (fallback an toàn khi rels không đọc được hoặc rel_id không match).
pub fn image_placeholder(run: &Run) -> String {
    match (&run.media_name, &run.label) {
        (Some(name), Some(label)) => format!("[IMAGE: {name}] {label}"),
        (Some(name), None) => format!("[IMAGE: {name}]"),
        (None, Some(label)) => label.clone(),
        (None, None) => "[IMAGE]".to_string(),
    }
}

type StyleMeta = Vec<(
    usize, usize, usize, bool, bool,
    Option<f32>, Option<String>, Option<String>, Option<String>, String,
)>;

/// Metadata theo vùng ký tự, gom trong lúc render.
#[derive(Default)]
struct Marks {
    style: StyleMeta,
    /// (dòng, cstart, cend, đích link thô của run)
    links: Vec<(usize, usize, usize, String)>,
}

/// Ghi style/link của 1 run vào vùng ký tự cstart..=cend (1-based).
fn push_style(marks: &mut Marks, run: &Run, line: usize, cstart: usize, cend: usize) {
    if let Some(link) = &run.link {
        match marks.links.last_mut() {
            Some(l) if l.0 == line && l.2 + 1 == cstart && &l.3 == link => l.2 = cend,
            _ => marks.links.push((line, cstart, cend, link.clone())),
        }
    }
    if run.style.is_default() && !run.inserted {
        return;
    }
    // chữ chèn thêm (track changes) tô xanh lá
    let color = if run.inserted { Some("008000".to_string()) } else { run.style.color_hex.clone() };
    // cờ: u = gạch chân, s = gạch ngang, ^ = chỉ số trên, v = chỉ số dưới
    let mut flags = String::new();
    if run.style.underline.is_some() {
        flags.push('u');
    }
    if run.style.strike {
        flags.push('s');
    }
    match run.style.vert.as_deref() {
        Some("superscript") => flags.push('^'),
        Some("subscript") => flags.push('v'),
        _ => {}
    }
    if flags.is_empty() {
        flags.push('-');
    }
    marks.style.push((
        line, cstart, cend,
        run.style.bold, run.style.italic,
        run.style.size_half_pt.map(|h| h as f32 / 2.0),
        color,
        run.style.font_name.clone(),
        run.style.highlight.clone(),
        flags,
    ));
}

pub struct Rendered {
    pub text: String,
    /// (buffer_line, char_start, char_end, bold, italic, size_pt,
    ///  color_hex, font_name, highlight)
    pub style_meta: StyleMeta,
    /// (dòng, cstart, cend, màu nền ô)
    pub shades: Vec<(usize, usize, usize, String)>,
    /// (dòng, cstart, cend, đích link thô)
    pub link_spans: Vec<(usize, usize, usize, String)>,
    /// (buffer_line, para_id) — map dòng buffer chính với paragraph_id
    /// chính (cho non-table và col 0 của table).
    pub para_map: Vec<(usize, String)>,
    /// (buffer_line, ilvl) — chỉ cho paragraph là list item.
    pub list_info: Vec<(usize, u32)>,
    /// (buffer_line, col_idx, char_start, char_end, para_id) — cho mỗi
    /// dòng buffer table, track paragraph_id của TỪNG cell trong dòng đó.
    /// char_start/char_end là vùng text của cell (giữa các `│`).
    /// Save logic dùng để map text edit user gõ → đúng paragraph cell.
    pub cell_map: Vec<(usize, u32, usize, usize, String)>,
}

/// Dòng buffer nào mở đầu trang mới: (line, số trang, là tính toán?). Vị trí
/// do `layout` dàn trang; false = ngắt trang chủ động (chắc chắn đúng).
/// Kèm danh sách font tài liệu cần mà máy không có (số trang kém chính xác).
pub fn page_breaks(doc: &Document, r: &Rendered, parts: &crate::layout::Parts) -> (Vec<(usize, u32, bool)>, Vec<String>) {
    let by_start: HashMap<usize, &str> = doc.paragraphs.iter().map(|p| (p.byte_range.0, p.id.as_str())).collect();
    let line_of: HashMap<&str, usize> = r
        .cell_map
        .iter()
        .map(|c| (c.4.as_str(), c.0))
        .chain(r.para_map.iter().map(|(l, p)| (p.as_str(), *l)))
        .collect();
    let (breaks, missing) = crate::layout::paginate(&doc.original_xml, parts);
    let mut out: Vec<(usize, u32, bool)> = Vec::new();
    for b in breaks {
        let Some(&line) = by_start.get(&b.para).and_then(|pid| line_of.get(pid)) else { continue };
        // nhiều trang bắt đầu trong cùng 1 dòng buffer: giữ số cuối
        match out.last_mut() {
            Some(last) if last.0 >= line => *last = (last.0, b.page, !b.explicit),
            _ => out.push((line, b.page, !b.explicit)),
        }
    }
    (out, missing)
}

/// Link theo vùng ký tự: (dòng, cstart, cend, đích). Đích là số dòng (link
/// nội bộ: mục lục, tham chiếu chéo) hoặc URL http/https/mailto.
pub fn links(doc: &Document, r: &Rendered) -> Vec<(usize, usize, usize, String)> {
    let xml = String::from_utf8_lossy(&doc.original_xml);
    // paragraph -> dòng buffer (kể cả ô không đứng đầu dòng bảng)
    let line_of: HashMap<&str, usize> = r
        .para_map
        .iter()
        .map(|(l, pid)| (pid.as_str(), *l))
        .chain(r.cell_map.iter().map(|c| (c.4.as_str(), c.0)))
        .collect();
    // bookmark -> dòng của paragraph chứa nó (hoặc ngay sau nó)
    let mut bookmarks: HashMap<&str, usize> = HashMap::new();
    for (at, _) in xml.match_indices("<w:bookmarkStart ") {
        let tag = &xml[at..at + xml[at..].find('>').unwrap_or(0)];
        let Some(name) = tag.split(" w:name=\"").nth(1).and_then(|s| s.split('"').next()) else { continue };
        let i = doc.paragraphs.partition_point(|p| p.byte_range.1 <= at);
        if let Some(&line) = doc.paragraphs.get(i).and_then(|p| line_of.get(p.id.as_str())) {
            bookmarks.insert(name, line);
        }
    }
    r.link_spans
        .iter()
        .filter_map(|(line, cs, ce, raw)| {
            let target = if let Some(name) = raw.strip_prefix('#') {
                let to = *bookmarks.get(name)?;
                (to != *line).then(|| to.to_string())?
            } else {
                let url = match raw.strip_prefix("rid:") {
                    Some(id) => doc.rels.get(id)?.replace("&amp;", "&"),
                    None => raw.clone(),
                };
                let url: String = url.chars().filter(|c| !c.is_control()).collect();
                ["http://", "https://", "mailto:"].iter().any(|s| url.to_ascii_lowercase().starts_with(s)).then_some(url)?
            };
            Some((*line, *cs, *ce, target))
        })
        .collect()
}

/// Ghi chú theo dòng: (dòng, loại, chữ). "section": khổ giấy của section kết
/// thúc ở dòng đó (chỉ khi có từ 2 section); "comment": nội dung comment.
pub fn notes(doc: &Document, r: &Rendered) -> Vec<(usize, &'static str, String)> {
    let by_id: HashMap<&str, &Paragraph> = doc.paragraphs.iter().map(|p| (p.id.as_str(), p)).collect();
    let lines = r
        .para_map
        .iter()
        .map(|(l, p)| (*l, p.as_str()))
        .chain(r.cell_map.iter().map(|c| (c.0, c.4.as_str())));
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut sections = Vec::new();
    for (line, pid) in lines {
        let Some(p) = by_id.get(pid).filter(|_| seen.insert(pid)) else { continue };
        let raw = String::from_utf8_lossy(&doc.original_xml[p.byte_range.0..p.byte_range.1]);
        if let Some(at) = raw.find("<w:sectPr") {
            sections.push((line, section_label(&raw[at..])));
        }
        for tag in ["<w:commentRangeStart ", "<w:commentReference "] {
            for part in raw.split(tag).skip(1) {
                let id = part.split("w:id=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("");
                if let Some(text) = doc.comments.get(id) {
                    let note = (line, "comment", text.clone());
                    if !out.contains(&note) {
                        out.push(note);
                    }
                }
            }
        }
    }
    // sectPr cuối cùng nằm trực tiếp trong body, sau mọi paragraph
    let tail_from = doc.paragraphs.last().map_or(0, |p| p.byte_range.1);
    let tail = String::from_utf8_lossy(&doc.original_xml[tail_from..]);
    if let Some(at) = tail.find("<w:sectPr").filter(|_| !sections.is_empty()) {
        sections.push((r.text.split('\n').count(), section_label(&tail[at..])));
    }
    for (n, (line, label)) in sections.into_iter().enumerate() {
        out.push((line, "section", format!("End of section {}: {label}", n + 1)));
    }
    out
}

fn section_label(xml: &str) -> String {
    let attr = |tag: &str, name: &str| {
        let e = xml.split(tag).nth(1)?.split('>').next()?;
        e.split(&format!(" {name}=\"")).nth(1)?.split('"').next().map(str::to_string)
    };
    let cm = |name| attr("<w:pgSz", name).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 567.0);
    let mut s = match (cm("w:w"), cm("w:h")) {
        (Some(w), Some(h)) => format!("{w:.1}×{h:.1} cm {}", if w > h { "landscape" } else { "portrait" }),
        _ => "default page".to_string(),
    };
    if let Some(n) = attr("<w:cols", "w:num").filter(|n| n != "1") {
        s.push_str(&format!(", {n} columns"));
    }
    s
}

/// Render content của 1 cell (paragraph trong TableCell) ra string với
/// padding tới `cell_width` chars. Cũng push style_meta cho các runs.
/// Trả về string không bao gồm `│` borders (caller tự thêm).
fn render_cell_content(
    p: &Paragraph,
    ordinal: &str,
    cell_width: usize,
    buffer_line: usize,
    cell_start_char: usize,
    start_col: usize,
    marks: &mut Marks,
) -> String {
    let mut s = String::new();
    // Đoạn thuộc bảng lồng: mỗi cấp thêm "┆ "
    if let ParaContext::TableCell { table_depth, .. } = p.context {
        s.push_str(&"┆ ".repeat(table_depth.saturating_sub(1) as usize));
    }
    // Indent
    let indent_level = p
        .indent_twips
        .map(|t| (t.max(0) / 720) as usize)
        .unwrap_or(0);
    for _ in 0..indent_level {
        s.push_str("  ");
    }
    // List prefix
    if !ordinal.is_empty() {
        s.push_str(ordinal);
        s.push(' ');
    } else if let Some(sty) = p.para_style.as_deref() {
        if sty.starts_with("ListBullet") {
            s.push_str("• ");
        }
    }
    let prefix_chars = s.chars().count();
    let mut char_cursor = prefix_chars;

    for run in &p.runs {
        if run.is_drawing {
            let placeholder = image_placeholder(run);
            let cstart = cell_start_char + char_cursor;
            let cend = cstart + placeholder.chars().count() - 1;
            push_style(marks, run, buffer_line, cstart, cend);
            s.push_str(&placeholder);
            char_cursor += placeholder.chars().count();
            continue;
        }
        let run_len = run.text.chars().count();
        if run_len == 0 {
            continue;
        }
        let cstart = cell_start_char + char_cursor;
        let cend = cstart + run_len - 1;
        push_style(marks, run, buffer_line, cstart, cend);
        s.push_str(&run.text);
        char_cursor += run_len;
    }
    // Pad to cell_width (theo độ rộng hiển thị; style_meta theo số ký tự)
    let pad = cell_width.saturating_sub(end_column(start_col, &s) - start_col);
    for _ in 0..pad {
        s.push(' ');
    }
    s
}


/// Phải khớp `setlocal tabstop` trong plugin.
const TABSTOP: usize = 8;

/// Cột màn hình (0-based) sau khi Vim vẽ `s` bắt đầu từ cột `start`: tab nhảy
/// tới tabstop, ^L/^K = 2, <200b> = 6, U+2028 = 1, CJK/emoji = 2, dấu tổ hợp (NFD) = 0.
pub fn end_column(start: usize, s: &str) -> usize {
    s.chars().fold(start, |col, c| {
        col + match c {
            '\t' => TABSTOP - col % TABSTOP,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' => 6,
            _ => unicode_width::UnicodeWidthChar::width(c).unwrap_or(2),
        }
    })
}

struct Cell {
    paras: Vec<usize>,
    /// Cột lưới [start, end)
    start: usize,
    end: usize,
    v_continue: bool,
}

struct Row {
    row_idx: u32,
    cells: Vec<Cell>,
}

/// Chia 1 table thành dòng/ô và tính độ rộng từng cột lưới.
fn table_layout(doc: &Document, ordinals: &[String], range: std::ops::Range<usize>) -> (Vec<Row>, Vec<usize>) {
    let mut rows: Vec<Row> = Vec::new();
    let mut last_col = 0;
    for i in range {
        let ParaContext::TableCell { row_idx, col_idx, col_span, v_continue, is_first_in_row, is_first_in_cell, .. } =
            doc.paragraphs[i].context
        else {
            continue;
        };
        let new_row = rows.last().is_none_or(|r| r.row_idx != row_idx || (is_first_in_row && is_first_in_cell));
        if new_row {
            rows.push(Row { row_idx, cells: Vec::new() });
        }
        let cells = &mut rows.last_mut().unwrap().cells;
        if new_row || col_idx != last_col {
            let start = cells.last().map_or(0, |c| c.end);
            let end = start + col_span.max(1) as usize;
            cells.push(Cell { paras: Vec::new(), start, end, v_continue });
        }
        last_col = col_idx;
        cells.last_mut().unwrap().paras.push(i);
    }
    let count = rows.iter().filter_map(|r| r.cells.last()).map(|c| c.end).max().unwrap_or(1);
    // Dòng thiếu cột (gridAfter...) -> ô cuối kéo hết bảng.
    for c in rows.iter_mut().filter_map(|r| r.cells.last_mut()) {
        c.end = count;
    }
    // Độ rộng tab phụ thuộc cột bắt đầu -> tính từng cột từ trái sang; mỗi ô
    // được xét ở cột cuối cùng nó chiếm.
    let mut widths: Vec<usize> = Vec::with_capacity(count);
    let mut starts = vec![2]; // sau "│ "
    for col in 0..count {
        // Tối thiểu 4; không giới hạn trên (dòng dài thì scroll/wrap).
        let mut w = 4;
        for cell in rows.iter().flat_map(|r| &r.cells).filter(|c| c.end == col + 1) {
            let from = starts[cell.start];
            for &i in &cell.paras {
                let text = render_cell_content(&doc.paragraphs[i], &ordinals[i], 0, 0, 0, from, &mut Marks::default());
                w = w.max((end_column(from, &text) - from).saturating_sub(starts[col] - from));
            }
        }
        widths.push(w);
        starts.push(starts[col] + w + 3);
    }
    (rows, widths)
}

/// Viền giữa dòng `above` và `below` (None = mép bảng). Dòng viền giữa luôn
/// bắt đầu bằng '├' vì save dựa vào đó để tách dòng.
fn build_border(widths: &[usize], above: Option<&Row>, below: Option<&Row>) -> String {
    let edge = |row: Option<&Row>, at: usize| row.is_some_and(|r| r.cells.iter().any(|c| c.end == at));
    // đoạn viền để trống khi ô bên dưới nối tiếp ô gộp dọc
    let open = |col: usize| {
        above.is_some() && below.is_some_and(|r| r.cells.iter().any(|c| c.v_continue && c.start <= col && col < c.end))
    };
    let mut s = String::from(match (above, below) {
        (None, _) => "┌",
        (_, None) => "└",
        _ => "├",
    });
    for (col, w) in widths.iter().enumerate() {
        s.push_str(&if open(col) { " " } else { "─" }.repeat(w + 2));
        let at = col + 1;
        s.push(if at == widths.len() {
            match (above, below) {
                (None, _) => '┐',
                (_, None) => '┘',
                _ if open(col) => '│',
                _ => '┤',
            }
        } else {
            match (edge(above, at), edge(below, at)) {
                (true, true) if open(col) && open(at) => '│',
                (true, true) if open(col) => '├',
                (true, true) if open(at) => '┤',
                (true, true) => '┼',
                (true, false) => '┴',
                (false, true) => '┬',
                (false, false) if open(col) => ' ',
                (false, false) => '─',
            }
        });
    }
    s
}

pub fn render(
    doc: &Document,
    numbering: &HashMap<(u32, u32), LvlTemplate>,
) -> Rendered {
    let mut out = String::new();
    let mut marks = Marks::default();
    let mut shades = Vec::new();
    let mut para_map = Vec::new();
    let mut list_info: Vec<(usize, u32)> = Vec::new();
    let mut cell_map: Vec<(usize, u32, usize, usize, String)> = Vec::new();
    let mut buffer_line: usize = 1;

    // Pre-compute ordinal (số thứ tự + prefix template) cho mỗi list
    // paragraph. Dùng numbering.xml template (LvlTemplate.render) để emit
    // đúng "•", "-", "1.", "a)", "i.", "1.1.", v.v. theo định nghĩa Word.
    // Counter dict[(list_key, ilvl)] -> số hiện tại (1-based).
    // - list_key = num_id (nếu có) hoặc para_style (vd "ListNumber").
    // - Counter của sub-level RESET khi level cao hơn tăng.
    // - Non-list paragraph không reset counter (list có thể bị ngắt).
    let mut ordinals: Vec<String> = Vec::with_capacity(doc.paragraphs.len());
    let mut counters: std::collections::HashMap<String, Vec<u32>> =
        std::collections::HashMap::new();
    for p in &doc.paragraphs {
        let is_list = p.is_list();
        if !is_list {
            ordinals.push(String::new());
            continue;
        }
        let key = p
            .num_id
            .map(|n| format!("n{n}"))
            .unwrap_or_else(|| format!("s{}", p.para_style.as_deref().unwrap_or("")));
        let ilvl = p.num_ilvl.unwrap_or(0) as i32;
        let counter_vec = counters.entry(key.clone()).or_default();
        while counter_vec.len() < (ilvl as usize + 1) {
            counter_vec.push(0);
        }
        for level in (ilvl as usize + 1)..counter_vec.len() {
            counter_vec[level] = 0;
        }
        counter_vec[ilvl as usize] += 1;
        // Intermediate levels = 0 -> bump lên 1 để render đẹp.
        // Vd khi user Tab từ "1." straight tới ilvl=2 mà không có item
        // ở ilvl=1 trước, counter_vec = [1, 0, 1] -> "1.0.1" trông xấu.
        // Bump các 0 thành 1: counter_vec = [1, 1, 1] -> "1.1.1".
        for level in 0..(ilvl as usize) {
            if counter_vec[level] == 0 {
                counter_vec[level] = 1;
            }
        }
        // Build prefix dùng template từ numbering.xml nếu có.
        let prefix = if let (Some(nid), tpl_opt) = (
            p.num_id,
            p.num_id.and_then(|nid| numbering.get(&(nid, ilvl as u32))),
        ) {
            let _ = nid;
            if let Some(tpl) = tpl_opt {
                tpl.render(counter_vec, ilvl as usize)
            } else {
                // numId có nhưng numbering.xml không có entry — fallback
                // join với dấu '.'
                counter_vec[..=(ilvl as usize)]
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(".")
            }
        } else {
            // Không có numId (style-based numbering từ pStyle) — dùng
            // heuristic theo style name.
            let use_bullet = p
                .para_style
                .as_deref()
                .map(|s| s.starts_with("ListBullet"))
                .unwrap_or(false);
            if use_bullet {
                "•".to_string()
            } else {
                counter_vec[..=(ilvl as usize)]
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(".")
            }
        };
        ordinals.push(prefix);
    }

    let in_table = |p: &Paragraph| matches!(p.context, ParaContext::TableCell { .. });
    let mut i: usize = 0;
    while i < doc.paragraphs.len() {
        let p = &doc.paragraphs[i];
        if !in_table(p) {
            if p.is_list() {
                list_info.push((buffer_line, p.num_ilvl.unwrap_or(0)));
            }
            render_paragraph(p, &ordinals[i], &mut out, &mut buffer_line, &mut marks, &mut para_map);
            i += 1;
            continue;
        }

        let table_of = |p: &Paragraph| match p.context {
            ParaContext::TableCell { table_id, .. } => Some(table_id),
            _ => None,
        };
        let end = i + doc.paragraphs[i..].iter().take_while(|q| table_of(q) == table_of(p)).count();
        let (rows, widths) = table_layout(doc, &ordinals, i..end);
        let start_col = |c: usize| 2 + widths[..c].iter().map(|w| w + 3).sum::<usize>();

        out.push_str(&build_border(&widths, None, rows.first()));
        out.push('\n');
        buffer_line += 1;
        for (r, row) in rows.iter().enumerate() {
            if r > 0 && row.row_idx > 0 {
                out.push_str(&build_border(&widths, rows.get(r - 1), Some(row)));
                out.push('\n');
                buffer_line += 1;
            }
            // Mỗi dòng Word = max(số paragraph trong 1 ô) dòng buffer.
            let slots = row.cells.iter().map(|c| c.paras.len()).max().unwrap_or(1);
            for slot in 0..slots {
                let mut line_str = String::from("│");
                // para_id chính của dòng = ô đầu tiên có paragraph ở slot này.
                let mut line_para_id: Option<String> = None;
                for (col, cell) in row.cells.iter().enumerate() {
                    let cell_width = start_col(cell.end - 1) + widths[cell.end - 1] - start_col(cell.start);
                    line_str.push(' ');
                    let text_start = line_str.chars().count() + 1; // 1-based
                    if let Some(&pi) = cell.paras.get(slot) {
                        let p_cell = &doc.paragraphs[pi];
                        line_para_id.get_or_insert_with(|| p_cell.id.clone());
                        if p_cell.is_list() {
                            list_info.push((buffer_line, p_cell.num_ilvl.unwrap_or(0)));
                        }
                        let content = render_cell_content(
                            p_cell, &ordinals[pi], cell_width, buffer_line, text_start,
                            start_col(cell.start), &mut marks,
                        );
                        line_str.push_str(&content);
                        if let ParaContext::TableCell { fill: Some(fill), .. } = &p_cell.context {
                            // tô cả khoảng đệm 2 bên
                            let end = text_start + content.chars().count();
                            shades.push((buffer_line, text_start - 1, end, fill.clone()));
                        }
                        // Vùng text của ô, tính theo ký tự; col = thứ tự ô trong dòng
                        let text_end = text_start + content.chars().count().max(1) - 1;
                        cell_map.push((buffer_line, col as u32, text_start, text_end, p_cell.id.clone()));
                    } else {
                        line_str.push_str(&" ".repeat(cell_width));
                    }
                    line_str.push_str(" │");
                }
                out.push_str(&line_str);
                out.push('\n');
                if let Some(pid) = line_para_id {
                    para_map.push((buffer_line, pid));
                }
                buffer_line += 1;
            }
        }
        out.push_str(&build_border(&widths, rows.last(), None));
        out.push('\n');
        buffer_line += 1;
        i = end;
    }

    if out.ends_with('\n') {
        out.pop();
    }

    Rendered {
        text: out,
        style_meta: marks.style,
        link_spans: marks.links,
        shades,
        para_map,
        list_info,
        cell_map,
    }
}

/// Render 1 paragraph NGOÀI table (table render theo row ở `render`).
fn render_paragraph(
    p: &Paragraph,
    ordinal: &str,
    out: &mut String,
    buffer_line: &mut usize,
    marks: &mut Marks,
    para_map: &mut Vec<(usize, String)>,
) {
    // Non-table paragraph: original render flow + alignment padding
    let context_prefix = match &p.context {
        ParaContext::Sdt => "┊ ",
        _ => "",
    };
    let indent_level = p
        .indent_twips
        .map(|t| (t.max(0) / 720) as usize)
        .unwrap_or(0);
    let indent_prefix = "  ".repeat(indent_level);
    let numbered_prefix = if !ordinal.is_empty() {
        // Ordinal đã chứa punctuation từ template — chỉ thêm space.
        Some(format!("{ordinal} "))
    } else {
        None
    };
    let style_prefix: &str = if let Some(np) = numbered_prefix.as_deref() {
        np
    } else {
        match p.para_style.as_deref() {
            Some(s) if s == "Heading1" || s == "Title" => "# ",
            Some("Heading2") => "## ",
            Some("Heading3") => "### ",
            Some("Heading4") => "#### ",
            Some("Heading5") => "##### ",
            Some("Heading6") => "###### ",
            Some(s) if s.starts_with("ListBullet") => "• ",
            _ => "",
        }
    };

    // Pre-compute text length để tính alignment padding.
    // Total content chars = context + indent + style_prefix + sum(run text).
    let text_only_chars: usize = p
        .runs
        .iter()
        .map(|r| if r.is_drawing { image_placeholder(r).chars().count() } else { r.text.chars().count() })
        .sum();
    let content_chars = context_prefix.chars().count()
        + indent_prefix.chars().count()
        + style_prefix.chars().count()
        + text_only_chars;

    // Alignment padding: center -> (PAGE_WIDTH - content) / 2 spaces trước.
    // right -> PAGE_WIDTH - content spaces trước. Giả định PAGE_WIDTH = 80
    // (chuẩn terminal). Không áp dụng cho left/both/None.
    const PAGE_WIDTH: usize = 80;
    let align_pad = match p.alignment.as_deref() {
        Some("center") | Some("centre") => {
            if content_chars < PAGE_WIDTH {
                (PAGE_WIDTH - content_chars) / 2
            } else {
                0
            }
        }
        Some("right") => {
            if content_chars < PAGE_WIDTH {
                PAGE_WIDTH - content_chars
            } else {
                0
            }
        }
        _ => 0,
    };
    for _ in 0..align_pad {
        out.push(' ');
    }
    out.push_str(context_prefix);
    out.push_str(&indent_prefix);
    out.push_str(style_prefix);

    let prefix_chars = align_pad
        + context_prefix.chars().count()
        + indent_prefix.chars().count()
        + style_prefix.chars().count();
    let mut char_cursor: usize = prefix_chars;

    for run in &p.runs {
        if run.is_drawing {
            let placeholder = image_placeholder(run);
            let cstart = char_cursor + 1;
            let cend = char_cursor + placeholder.chars().count();
            out.push_str(&placeholder);
            char_cursor += placeholder.chars().count();
            push_style(marks, run, *buffer_line, cstart, cend);
            continue;
        }
        let run_text = &run.text;
        let run_len = run_text.chars().count();
        if run_len == 0 {
            continue;
        }
        let cstart = char_cursor + 1;
        let cend = char_cursor + run_len;
        push_style(marks, run, *buffer_line, cstart, cend);
        out.push_str(run_text);
        char_cursor += run_len;
    }

    para_map.push((*buffer_line, p.id.clone()));
    out.push('\n');
    *buffer_line += 1;
}
