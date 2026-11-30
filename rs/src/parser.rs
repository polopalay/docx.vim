//! Parser DOCX hybrid approach. Quét toàn bộ document.xml linearly, KHÔNG
//! phân biệt top-level vs nested. Track 1 stack context:
//!   - In body? track via `in_body`.
//!   - Trong table? `table_depth` tăng khi gặp <w:tbl>, giảm khi </w:tbl>.
//!   - Trong cell? `in_cell` bool, set khi vào <w:tc>, reset khi </w:tc>.
//!   - Trong row? `in_row` bool tương tự cho <w:tr>.
//!   - Trong sdt? `sdt_depth` tăng/giảm theo <w:sdtContent>.
//!
//! Khi gặp <w:p>, đăng ký Paragraph với context tính từ stack hiện tại.
//! Parser xử lý cả Start (`<w:p>...</w:p>`) lẫn Empty (`<w:p/>`).
//!
//! Mỗi paragraph nội bộ vẫn được parse runs/styles. Recursive khi cần
//! không bị borrow checker vì paragraph được parse tới End <w:p> trước khi
//! tiếp tục main loop — depth của outer parser tự cân bằng qua biến `depth`.

use crate::error::{AppError, AppResult};
use crate::model::*;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

pub fn parse_document(xml_bytes: &[u8]) -> AppResult<Document> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.trim_text(false);

    let mut doc = Document::default();
    doc.original_xml = xml_bytes.to_vec();

    let mut buf = Vec::new();
    let mut in_body = false;
    let mut table_depth: u32 = 0;
    let mut table_id: u32 = 0;
    // Stack track new row events — khi gặp <w:p> đầu tiên trong row mới,
    // set is_first_in_row = true rồi clear flag.
    let mut row_just_started = false;
    // Track vị trí row/col trong table hiện tại. Reset row khi gặp <w:tbl>,
    // tăng khi </w:tr>; reset col khi <w:tr>, tăng khi </w:tc>.
    let mut current_row_idx: u32 = 0;
    let mut current_col_idx: u32 = 0;
    // True khi mới vào cell (<w:tc>), reset sau paragraph đầu tiên của cell.
    let mut cell_just_started = false;
    let mut sdt_depth: u32 = 0;
    // Ô hiện tại của bảng ngoài cùng: độ rộng theo cột lưới và vMerge.
    // Bảng lồng bên trong dùng luôn toạ độ của ô ngoài.
    let mut grid_before: u32 = 0;
    let mut col_span: u32 = 1;
    let mut v_continue = false;
    let mut fill: Option<String> = None;
    let mut next_para_id: usize = 0;

    loop {
        let event_pos_before = reader.buffer_position();
        buf.clear();
        let evt = reader.read_event_into(&mut buf)?;

        // Trích info cần dùng từ event ra biến local trước khi drop event,
        // vì recursive parse_paragraph cần mượn lại `buf`.
        let action: ScanAction = match &evt {
            Event::Start(e) => classify_start(e),
            Event::Empty(e) => classify_empty(e),
            Event::End(e) => classify_end(e),
            Event::Eof => ScanAction::Eof,
            _ => ScanAction::Other,
        };
        drop(evt);

        match action {
            ScanAction::BodyStart => {
                in_body = true;
                doc.body_inner_range.0 = reader.buffer_position();
            }
            ScanAction::BodyEnd => {
                doc.body_inner_range.1 = event_pos_before;
                in_body = false;
            }
            ScanAction::TblStart => {
                table_depth += 1;
                if table_depth == 1 {
                    table_id += 1;
                    current_row_idx = 0;
                    current_col_idx = 0;
                }
            }
            ScanAction::TblEnd => {
                if table_depth > 0 {
                    table_depth -= 1;
                }
            }
            ScanAction::TrStart if table_depth == 1 => {
                row_just_started = true;
                current_col_idx = 0;
                grid_before = 0;
            }
            ScanAction::TrEnd if table_depth == 1 => {
                mark_last_in_row(&mut doc);
                current_row_idx += 1;
            }
            ScanAction::TcStart if table_depth == 1 => {
                cell_just_started = true;
                col_span = 1 + if current_col_idx == 0 { grid_before } else { 0 };
                v_continue = false;
                fill = None;
            }
            ScanAction::TcEnd if table_depth == 1 => {
                current_col_idx += 1;
                cell_just_started = false;
            }
            ScanAction::GridBefore(n) if table_depth == 1 => grid_before = n,
            ScanAction::GridSpan(n) if table_depth == 1 => col_span += n.saturating_sub(1),
            ScanAction::VMerge(cont) if table_depth == 1 => v_continue = cont,
            ScanAction::Shade(hex) if table_depth == 1 => fill = hex,
            ScanAction::TrStart | ScanAction::TrEnd | ScanAction::TcStart | ScanAction::TcEnd
            | ScanAction::GridBefore(_) | ScanAction::GridSpan(_) | ScanAction::VMerge(_)
            | ScanAction::Shade(_) => {}
            ScanAction::SdtStart => {
                sdt_depth += 1;
            }
            ScanAction::SdtEnd => {
                if sdt_depth > 0 {
                    sdt_depth -= 1;
                }
            }
            ScanAction::PStart => {
                if !in_body {
                    continue;
                }
                let ctx = current_context(
                    table_depth, sdt_depth, row_just_started,
                    current_row_idx, current_col_idx, cell_just_started,
                    col_span, v_continue, table_id, &fill,
                );
                if matches!(
                    &ctx,
                    ParaContext::TableCell { is_first_in_row: true, .. }
                ) {
                    row_just_started = false;
                }
                cell_just_started = false; // paragraph này là first_in_cell, sau đó reset
                parse_paragraph_body(
                    &mut reader,
                    &mut buf,
                    event_pos_before,
                    &mut next_para_id,
                    &mut doc,
                    ctx,
                )?;
            }
            ScanAction::PEmpty => {
                if !in_body {
                    continue;
                }
                let ctx = current_context(
                    table_depth, sdt_depth, row_just_started,
                    current_row_idx, current_col_idx, cell_just_started,
                    col_span, v_continue, table_id, &fill,
                );
                if matches!(
                    &ctx,
                    ParaContext::TableCell { is_first_in_row: true, .. }
                ) {
                    row_just_started = false;
                }
                cell_just_started = false;
                let byte_end = reader.buffer_position();
                let para = Paragraph {
                    id: format!("P{}", next_para_id),
                    runs: Vec::new(),
                    para_style: None,
                    alignment: None,
                    indent_twips: None,
                    num_id: None,
                    num_ilvl: None,
                    byte_range: (event_pos_before, byte_end),
                    dirty: false,
                    context: ctx,
                };
                next_para_id += 1;
                doc.paragraphs.push(para);
            }
            ScanAction::Eof => break,
            ScanAction::Other => {}
        }
    }

    Ok(doc)
}

fn current_context(
    table_depth: u32, sdt_depth: u32, row_just_started: bool,
    row_idx: u32, col_idx: u32, cell_just_started: bool,
    col_span: u32, v_continue: bool, table_id: u32,
    fill: &Option<String>,
) -> ParaContext {
    if table_depth > 0 {
        ParaContext::TableCell {
            table_id,
            fill: fill.clone(),
            table_depth,
            is_first_in_row: row_just_started,
            is_last_in_row: false,
            col_idx,
            row_idx,
            is_first_in_cell: cell_just_started,
            col_span,
            v_continue,
        }
    } else if sdt_depth > 0 {
        ParaContext::Sdt
    } else {
        ParaContext::Body
    }
}

/// Đánh dấu paragraph cuối cùng (theo thứ tự gặp) đang ở cùng row level
/// hiện tại là is_last_in_row = true. Vì paragraph đã được push xong, mình
/// chỉnh ngược lại trên paragraph cuối nếu nó ở trong cell.
fn mark_last_in_row(doc: &mut Document) {
    if let Some(last) = doc.paragraphs.last_mut() {
        if let ParaContext::TableCell {
            is_last_in_row, ..
        } = &mut last.context
        {
            *is_last_in_row = true;
        }
    }
}

enum ScanAction {
    BodyStart,
    BodyEnd,
    TblStart,
    TblEnd,
    TrStart,
    TrEnd,
    TcStart,
    TcEnd,
    SdtStart,
    SdtEnd,
    PStart,
    PEmpty,
    GridBefore(u32),
    GridSpan(u32),
    VMerge(bool),
    Shade(Option<String>),
    Eof,
    Other,
}

fn classify_start(e: &BytesStart<'_>) -> ScanAction {
    match local_name(e.name().as_ref()) {
        b"body" | b"hdr" | b"ftr" => ScanAction::BodyStart,
        b"tbl" => ScanAction::TblStart,
        b"tr" => ScanAction::TrStart,
        b"tc" => ScanAction::TcStart,
        b"sdtContent" => ScanAction::SdtStart,
        b"p" => ScanAction::PStart,
        _ => classify_cell_prop(e),
    }
}

fn classify_empty(e: &BytesStart<'_>) -> ScanAction {
    match local_name(e.name().as_ref()) {
        b"p" => ScanAction::PEmpty,
        _ => classify_cell_prop(e),
    }
}

fn classify_cell_prop(e: &BytesStart<'_>) -> ScanAction {
    let val = || attr_val(e, b"w:val");
    let num = || val().and_then(|v| v.parse().ok());
    match local_name(e.name().as_ref()) {
        b"gridBefore" => ScanAction::GridBefore(num().unwrap_or(0)),
        b"gridSpan" => ScanAction::GridSpan(num().unwrap_or(1)),
        b"vMerge" => ScanAction::VMerge(val().as_deref() != Some("restart")),
        // màu nền; trắng/auto coi như không có
        b"shd" => ScanAction::Shade(attr_val(e, b"w:fill").filter(|v| {
            v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()) && !v.eq_ignore_ascii_case("FFFFFF")
        })),
        _ => ScanAction::Other,
    }
}

fn classify_end(e: &quick_xml::events::BytesEnd<'_>) -> ScanAction {
    match local_name(e.name().as_ref()) {
        b"body" | b"hdr" | b"ftr" => ScanAction::BodyEnd,
        b"tbl" => ScanAction::TblEnd,
        b"tr" => ScanAction::TrEnd,
        b"tc" => ScanAction::TcEnd,
        b"sdtContent" => ScanAction::SdtEnd,
        _ => ScanAction::Other,
    }
}

fn local_name(qname: &[u8]) -> &[u8] {
    match qname.iter().position(|&b| b == b':') {
        Some(i) => &qname[i + 1..],
        None => qname,
    }
}

/// Parse 1 paragraph từ <w:p> đến </w:p>. Khi return, reader đã đọc qua
/// thẻ đóng </w:p>.
fn parse_paragraph_body(
    reader: &mut Reader<&[u8]>,
    buf: &mut Vec<u8>,
    byte_start: usize,
    next_id: &mut usize,
    doc: &mut Document,
    context: ParaContext,
) -> AppResult<()> {
    let id = format!("P{}", *next_id);
    *next_id += 1;

    let mut runs: Vec<Run> = Vec::new();
    let mut para_style: Option<String> = None;
    let mut alignment: Option<String> = None;
    let mut indent_twips: Option<i32> = None;
    let mut num_id: Option<u32> = None;
    let mut num_ilvl: Option<u32> = None;
    let mut depth: i32 = 1; // đã consume <w:p> Start

    // State within paragraph:
    let mut in_ppr = false;
    let mut in_rpr = false;
    let mut in_numpr = false;
    let mut current_run: Option<Run> = None;
    let mut in_text = false;
    let mut text_buf = String::new();
    // True nếu run hiện tại chứa drawing/pict (image).
    let mut current_has_drawing = false;
    let mut drawing_depth: i32 = 0;
    // Rel ID extract từ <a:blip r:embed=".."/> hoặc <v:imagedata r:id=".."/>
    // hoặc <o:OLEObject r:id=".."/> trong drawing block. Lưu để map sang
    // file media qua document.xml.rels khi extract.
    let mut current_rel_id: Option<String> = None;
    // Byte position của <w:r> hiện tại trong original XML. Dùng để set
    // byte_range cho run drawing — khi emit paragraph dirty, copy nguyên
    // byte này thay vì tái tạo XML drawing phức tạp.
    let mut current_run_byte_start: Option<usize> = None;
    // <w:ins>/<w:del> đang mở.
    // Link bao quanh: <w:hyperlink> và field (mã lệnh, link sau "separate").
    let mut hyperlinks: Vec<Option<String>> = Vec::new();
    let mut fields: Vec<(String, Option<String>)> = Vec::new();
    let mut in_instr = false;
    let mut ins_depth: u32 = 0;
    let mut del_depth: u32 = 0;
    // Chữ đọc được bên trong khối bị nuốt (textbox đầu tiên, công thức).
    let mut boxed = String::new();
    let mut box_depth: i32 = 0; // drawing_depth tại <w:txbxContent> đang mở
    let mut box_done = false;
    let mut in_box_text = false;
    let mut in_math = false;

    loop {
        buf.clear();
        // Vị trí byte TRƯỚC khi đọc event tiếp theo. Capture trước khi
        // read_event_into() advance buffer_position(). Dùng cho byte_range
        // của run.
        let event_pos_before_inner = reader.buffer_position();
        let evt = reader.read_event_into(buf)?;
        // Bên trong drawing/pict/object (kể cả textbox có <w:p>/<w:r> lồng):
        // chỉ lấy rel_id, không đụng state của paragraph/run ngoài.
        if drawing_depth > 0 {
            match &evt {
                Event::Start(e) | Event::Empty(e) => {
                    let name = e.name();
                    let local = local_name(name.as_ref());
                    if matches!(local, b"blip" | b"imagedata" | b"OLEObject") {
                        if let Some(v) = attr_val(e, b"r:embed").or_else(|| attr_val(e, b"r:id")) {
                            current_rel_id = Some(v);
                        }
                    }
                    if matches!(evt, Event::Start(_)) {
                        drawing_depth += 1;
                        if local == b"txbxContent" && box_depth == 0 && !box_done {
                            box_depth = drawing_depth;
                        }
                        in_box_text = local == b"t" && (box_depth > 0 || in_math);
                    }
                }
                Event::Text(t) if in_box_text => boxed.push_str(&t.unescape()?),
                Event::End(e) => {
                    in_box_text = false;
                    if box_depth > 0 {
                        if drawing_depth == box_depth {
                            box_depth = 0;
                            box_done = true;
                        } else if local_name(e.name().as_ref()) == b"p" {
                            boxed.push('\n');
                        }
                    }
                    drawing_depth -= 1;
                    if drawing_depth == 0 && in_math {
                        // <m:oMath> không nằm trong <w:r>: tự đóng thành 1 khối.
                        in_math = false;
                        runs.push(Run {
                            is_drawing: true,
                            byte_range: current_run_byte_start.take().map(|a| (a, reader.buffer_position())),
                            label: Some(format!("[MATH: {}]", one_line(&boxed))),
                            ..Run::default()
                        });
                        boxed.clear();
                    }
                }
                Event::Eof => return Err(AppError("EOF inside <w:p>".to_string())),
                _ => {}
            }
            continue;
        }
        match evt {
            Event::Start(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                depth += 1;
                match local.as_slice() {
                    b"pPr" => in_ppr = true,
                    // định dạng cũ lưu cho track changes: bỏ qua cả khối
                    b"rPrChange" | b"pPrChange" => {
                        drawing_depth += 1;
                        depth -= 1;
                    }
                    b"hyperlink" => hyperlinks.push(
                        attr_val(&e, b"w:anchor")
                            .map(|a| format!("#{a}"))
                            .or_else(|| attr_val(&e, b"r:id").map(|r| format!("rid:{r}"))),
                    ),
                    b"instrText" => in_instr = true,
                    b"fldChar" => field_char(&e, &mut fields),
                    b"u" if in_rpr => set_underline(&e, &mut current_run),
                    b"strike" | b"dstrike" if in_rpr => set_strike(&e, &mut current_run),
                    b"vertAlign" if in_rpr => set_vert(&e, &mut current_run),
                    b"ins" | b"moveTo" => ins_depth += 1,
                    b"del" | b"moveFrom" => del_depth += 1,
                    b"oMath" if current_run.is_none() => {
                        current_run_byte_start = Some(event_pos_before_inner);
                        in_math = true;
                        boxed.clear();
                        drawing_depth += 1;
                        depth -= 1;
                    }
                    b"pStyle" if in_ppr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            para_style = Some(v);
                        }
                    }
                    b"jc" if in_ppr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            alignment = Some(v);
                        }
                    }
                    b"ind" if in_ppr => {
                        // <w:ind w:left="720"/> -> indent.
                        if let Some(v) = attr_val(&e, b"w:left") {
                            indent_twips = v.parse().ok();
                        } else if let Some(v) = attr_val(&e, b"w:start") {
                            indent_twips = v.parse().ok();
                        }
                    }
                    b"numPr" if in_ppr => {
                        in_numpr = true;
                    }
                    b"numId" if in_numpr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            num_id = v.parse().ok();
                        }
                    }
                    b"ilvl" if in_numpr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            num_ilvl = v.parse().ok();
                        }
                    }
                    b"r" => {
                        current_run = Some(Run {
                            text: String::new(),
                            style: RunStyle::default(),
                            is_drawing: false,
                            rel_id: None,
                            byte_range: None,
                    media_name: None,
                        drawing_xml: None,
                            label: None,
                            link: None,
                            inserted: ins_depth > 0,
                        });
                        boxed.clear();
                        box_done = false;
                        current_run_byte_start = Some(event_pos_before_inner);
                        current_has_drawing = false;
                    }
                    b"rPr" => in_rpr = true,
                    b"b" if in_rpr => set_bold(&e, &mut current_run, true),
                    b"i" if in_rpr => set_italic(&e, &mut current_run, true),
                    b"sz" if in_rpr => set_sz(&e, &mut current_run),
                    b"color" if in_rpr => set_color(&e, &mut current_run),
                    b"highlight" if in_rpr => set_highlight(&e, &mut current_run),
                    b"rFonts" if in_rpr => set_font(&e, &mut current_run),
                    b"t" | b"delText" => in_text = true,
                    b"sym" | b"noBreakHyphen" => {
                        if let Some(run) = current_run.as_mut() {
                            run.text.extend(atom_char(&e));
                        }
                    }
                    b"drawing" | b"pict" | b"object" => {
                        current_has_drawing = true;
                        drawing_depth += 1;
                        depth -= 1; // End tương ứng được nuốt ở nhánh drawing
                    }
                    _ => {}
                }
            }
            Event::Empty(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                match local.as_slice() {
                    b"pStyle" if in_ppr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            para_style = Some(v);
                        }
                    }
                    b"jc" if in_ppr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            alignment = Some(v);
                        }
                    }
                    b"ind" if in_ppr => {
                        if let Some(v) = attr_val(&e, b"w:left") {
                            indent_twips = v.parse().ok();
                        } else if let Some(v) = attr_val(&e, b"w:start") {
                            indent_twips = v.parse().ok();
                        }
                    }
                    b"numId" if in_numpr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            num_id = v.parse().ok();
                        }
                    }
                    b"ilvl" if in_numpr => {
                        if let Some(v) = attr_val(&e, b"w:val") {
                            num_ilvl = v.parse().ok();
                        }
                    }
                    b"b" if in_rpr => set_bold(&e, &mut current_run, true),
                    b"i" if in_rpr => set_italic(&e, &mut current_run, true),
                    b"sz" if in_rpr => set_sz(&e, &mut current_run),
                    b"color" if in_rpr => set_color(&e, &mut current_run),
                    b"highlight" if in_rpr => set_highlight(&e, &mut current_run),
                    b"rFonts" if in_rpr => set_font(&e, &mut current_run),
                    b"u" if in_rpr => set_underline(&e, &mut current_run),
                    b"strike" | b"dstrike" if in_rpr => set_strike(&e, &mut current_run),
                    b"vertAlign" if in_rpr => set_vert(&e, &mut current_run),
                    b"fldChar" => field_char(&e, &mut fields),
                    b"sym" | b"noBreakHyphen" => {
                        if let Some(run) = current_run.as_mut() {
                            run.text.extend(atom_char(&e));
                        }
                    }
                    b"tab" => {
                        if let Some(run) = current_run.as_mut() {
                            run.text.push('\t');
                        }
                    }
                    b"br" => {
                        if let Some(run) = current_run.as_mut() {
                            let c = match attr_val(&e, b"w:type").as_deref() {
                                Some("page") => '\u{000C}',
                                Some("column") => '\u{000B}',
                                _ => '\u{2028}',
                            };
                            run.text.push(c);
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(t) => {
                if in_instr {
                    if let Some(f) = fields.last_mut() {
                        f.0.push_str(&t.unescape()?);
                    }
                }
                if in_text {
                    text_buf.push_str(&t.unescape()?.into_owned());
                }
            }
            Event::End(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                depth -= 1;
                match local.as_slice() {
                    b"pPr" => in_ppr = false,
                    b"rPr" => in_rpr = false,
                    b"numPr" => in_numpr = false,
                    b"instrText" => in_instr = false,
                    b"hyperlink" => {
                        hyperlinks.pop();
                    }
                    b"ins" | b"moveTo" => ins_depth = ins_depth.saturating_sub(1),
                    b"del" | b"moveFrom" => del_depth = del_depth.saturating_sub(1),
                    b"t" | b"delText" => {
                        in_text = false;
                        if let Some(run) = current_run.as_mut() {
                            run.text.push_str(&text_buf);
                            text_buf.clear();
                        }
                    }
                    b"r" => {
                        if let Some(mut run) = current_run.take() {
                            run.is_drawing = current_has_drawing;
                            run.rel_id = current_rel_id.take();
                            // byte_range: emit paragraph dirty vá đúng đoạn này.
                            if let Some(start) = current_run_byte_start {
                                run.byte_range = Some((start, reader.buffer_position()));
                            }
                            current_run_byte_start = None;
                            current_has_drawing = false;
                            if run.is_drawing && !boxed.trim().is_empty() {
                                run.label = Some(format!("[TEXTBOX: {}]", one_line(&boxed)));
                            } else if del_depth > 0 && !run.is_drawing && !run.text.is_empty() {
                                run.label = Some(format!("[-{}-]", one_line(&run.text)));
                                run.is_drawing = true;
                                run.text.clear();
                            }
                            boxed.clear();
                            run.link = fields
                                .iter()
                                .rev()
                                .find_map(|f| f.1.clone())
                                .or_else(|| hyperlinks.iter().rev().find_map(Clone::clone));
                            // Giữ run nếu có text hoặc có style hoặc có drawing
                            if !run.text.is_empty() || !run.style.is_default() || run.is_drawing {
                                runs.push(run);
                            }
                        }
                    }
                    b"p" => {
                        let byte_end = reader.buffer_position();
                        let para = Paragraph {
                            id,
                            runs,
                            para_style,
                            alignment,
                            indent_twips,
                            num_id,
                            num_ilvl,
                            byte_range: (byte_start, byte_end),
                            dirty: false,
                            context,
                        };
                        doc.paragraphs.push(para);
                        return Ok(());
                    }
                    _ => {}
                }
                if depth <= 0 {
                    return Err(AppError(
                        "Unbalanced XML: closing tag beyond paragraph".to_string(),
                    ));
                }
            }
            Event::Eof => {
                return Err(AppError("EOF inside <w:p>".to_string()));
            }
            _ => {}
        }
    }
}

/// <w:fldChar>: mã lệnh nằm giữa begin và separate, kết quả hiển thị nằm
/// giữa separate và end.
/// ponytail: field trải nhiều đoạn chỉ có link ở đoạn chứa mã lệnh.
fn field_char(e: &BytesStart<'_>, fields: &mut Vec<(String, Option<String>)>) {
    match attr_val(e, b"w:fldCharType").as_deref() {
        Some("begin") => fields.push((String::new(), None)),
        Some("separate") => {
            if let Some(f) = fields.last_mut() {
                f.1 = field_link(&f.0);
            }
        }
        Some("end") => {
            fields.pop();
        }
        _ => {}
    }
}

/// Đích của lệnh PAGEREF / REF / HYPERLINK.
pub fn field_link(code: &str) -> Option<String> {
    let code = code.replace('"', " ");
    let mut words = code.split_whitespace();
    match words.next()? {
        "PAGEREF" | "REF" => words.next().map(|w| format!("#{w}")),
        "HYPERLINK" => match words.next()? {
            "\\l" => words.next().map(|w| format!("#{w}")),
            w if !w.starts_with('\\') => Some(w.to_string()),
            _ => None,
        },
        _ => None,
    }
}

fn set_underline(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        r.style.underline = attr_val(e, b"w:val").filter(|v| v != "none");
    }
}

fn set_strike(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        r.style.strike = attr_val(e, b"w:val").map(|v| !is_false(&v)).unwrap_or(true);
    }
}

fn set_vert(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        r.style.vert = attr_val(e, b"w:val").filter(|v| v != "baseline");
    }
}

/// Gộp chữ nhiều dòng thành 1 dòng; '│' dành riêng cho viền bảng.
fn one_line(s: &str) -> String {
    s.trim()
        .replace('\n', " / ")
        .chars()
        .map(|c| match c {
            '│' => '|',
            c if c.is_control() || c == '\u{2028}' => ' ',
            c => c,
        })
        .collect()
}

/// Các ký tự mà <w:sym> được hiển thị thành.
pub const SYM_CHARS: &str = "✓✗☐☒☑•●▪❖➢→←¤";

/// Ký tự buffer của <w:sym/> hoặc <w:noBreakHyphen/>.
/// ponytail: chỉ map các mã Wingdings/Symbol hay gặp, còn lại hiện ¤; thêm
/// dòng vào bảng khi cần.
pub fn atom_char(e: &BytesStart<'_>) -> Option<char> {
    if local_name(e.name().as_ref()) == b"noBreakHyphen" {
        return Some('\u{2011}');
    }
    let code = attr_val(e, b"w:char").and_then(|v| u32::from_str_radix(&v, 16).ok())? & 0xFF;
    let font = attr_val(e, b"w:font").unwrap_or_default();
    Some(match (font.as_str(), code) {
        ("Wingdings", 0xFC) => '✓',
        ("Wingdings", 0xFB) => '✗',
        ("Wingdings", 0xA8 | 0x6F) | ("Wingdings 2", 0x2A | 0xA3) => '☐',
        ("Wingdings 2", 0x52) => '☑',
        ("Webdings", 0x3D) => '●',
        ("Wingdings", 0xFD) => '☒',
        ("Wingdings", 0xFE) => '☑',
        ("Wingdings", 0x9F | 0x6C) | ("Symbol", 0xB7) => '•',
        ("Wingdings", 0xA7) => '▪',
        ("Wingdings", 0x76) => '❖',
        ("Wingdings", 0xD8) => '➢',
        ("Wingdings", 0xE0) | ("Symbol", 0xAE) => '→',
        ("Wingdings", 0xDF) | ("Symbol", 0xAC) => '←',
        _ => '¤',
    })
}

/// Ký tự buffer tương ứng với 1 element <w:br .../>.
pub fn break_char(xml: &str) -> char {
    if xml.contains("w:type=\"page\"") {
        '\u{000C}'
    } else if xml.contains("w:type=\"column\"") {
        '\u{000B}'
    } else {
        '\u{2028}'
    }
}

fn set_bold(e: &BytesStart<'_>, run: &mut Option<Run>, _default: bool) {
    if let Some(r) = run.as_mut() {
        r.style.bold = attr_val(e, b"w:val").map(|v| !is_false(&v)).unwrap_or(true);
    }
}
fn set_italic(e: &BytesStart<'_>, run: &mut Option<Run>, _default: bool) {
    if let Some(r) = run.as_mut() {
        r.style.italic = attr_val(e, b"w:val").map(|v| !is_false(&v)).unwrap_or(true);
    }
}
fn set_sz(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        if let Some(v) = attr_val(e, b"w:val") {
            r.style.size_half_pt = v.parse().ok();
        }
    }
}
fn set_color(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        if let Some(v) = attr_val(e, b"w:val") {
            if v != "auto" {
                r.style.color_hex = Some(v.to_uppercase());
            }
        }
    }
}
fn set_highlight(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        if let Some(v) = attr_val(e, b"w:val") {
            if v != "none" {
                r.style.highlight = Some(v);
            }
        }
    }
}
fn set_font(e: &BytesStart<'_>, run: &mut Option<Run>) {
    if let Some(r) = run.as_mut() {
        // Ưu tiên ascii (font cho chữ latin), fallback hAnsi (high ANSI).
        let v = attr_val(e, b"w:ascii").or_else(|| attr_val(e, b"w:hAnsi"));
        if let Some(name) = v {
            r.style.font_name = Some(name);
        }
    }
}

fn attr_val(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.as_ref() == key {
            return Some(String::from_utf8_lossy(&attr.value).into_owned());
        }
    }
    None
}

fn is_false(v: &str) -> bool {
    matches!(v, "false" | "0" | "off")
}
