//! cargo test --release : mở -> sửa buffer -> lưu, kiểm tra không mất dữ liệu.
use std::io::{Read, Write};
use std::process::Command;

fn run(args: &[&str]) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_docx")).args(args).output().unwrap();
    let mut s = String::from_utf8(o.stdout).unwrap();
    s.push_str(&String::from_utf8_lossy(&o.stderr));
    (o.status.success(), s)
}

struct Doc(String);

impl Doc {
    fn new(name: &str, body: &str) -> Doc {
        let path = format!("{}/{name}.docx", env!("CARGO_TARGET_TMPDIR"));
        let xml = format!("<w:document xmlns:w=\"w\" xmlns:r=\"r\"><w:body>{body}<w:sectPr/></w:body></w:document>");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        z.start_file("word/document.xml", zip::write::FileOptions::default()).unwrap();
        z.write_all(xml.as_bytes()).unwrap();
        z.finish().unwrap();
        Doc(path)
    }
    fn xml(&self) -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(&self.0).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name("word/document.xml").unwrap().read_to_string(&mut s).unwrap();
        s
    }
    fn open(&self) -> String {
        run(&["open", &self.0]).1
    }
    fn buffer(&self) -> String {
        self.open().split("\n@@STYLE@@").next().unwrap().to_string()
    }
    fn save(&self, buf: &str) -> (bool, String) {
        let tmp = format!("{}.txt", self.0);
        std::fs::write(&tmp, format!("{buf}\n")).unwrap();
        run(&["save", &self.0, &tmp])
    }
    fn edit(&self, from: &str, to: &str) {
        let b = self.buffer();
        assert!(b.contains(from), "{from:?} not in {b:?}");
        let (ok, out) = self.save(&b.replace(from, to));
        assert!(ok, "{out}");
    }
}

fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

const RICH: &str = "<w:p><w:pPr><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:b/><w:u w:val=\"single\"/></w:rPr><w:t>Title here</w:t></w:r></w:p>\
<w:p><w:r><w:t>before</w:t><w:br w:type=\"page\"/><w:t>after</w:t></w:r></w:p>\
<w:p><w:hyperlink r:id=\"r1\"><w:r><w:t>link</w:t></w:r></w:hyperlink><w:r><w:footnoteReference w:id=\"1\"/></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\"> tail</w:t><w:tab/><w:t>end</w:t></w:r></w:p>";

#[test]
fn no_edit_is_byte_identical() {
    let d = Doc::new("noedit", RICH);
    let before = d.xml();
    assert!(d.save(&d.buffer()).0);
    assert_eq!(before, d.xml());
}

#[test]
fn edit_keeps_everything_else() {
    let d = Doc::new("edit", RICH);
    let before = d.xml();
    d.edit("after", "AFTER"); // thay thế ngay sau <w:br>: không dời qua element khác
    assert_eq!(before.replace(">after<", ">AFTER<"), d.xml());
    let before = d.xml();
    d.edit("Title here", "Title now here");
    assert_eq!(before.replace(">Title here<", ">Title now here<"), d.xml());
    let before = d.xml();
    d.edit("link tail\tend", "link tail\tEND");
    assert_eq!(before.replace(">end<", ">END<"), d.xml());
}

#[test]
fn style_command_keeps_other_properties() {
    let d = Doc::new("style", RICH);
    assert!(run(&["setstyle", &d.0, "P0", "toggleitalic", ""]).0);
    assert!(run(&["setstyle", &d.0, "P0", "align", "center"]).0);
    let x = d.xml();
    assert!(x.contains("<w:rPr><w:b/><w:i/><w:u w:val=\"single\"/></w:rPr>"), "{x}");
    assert!(x.contains("<w:spacing w:after=\"0\"/><w:jc w:val=\"center\"/>"), "{x}");
}

#[test]
fn image_paragraph_text_is_editable() {
    let d = Doc::new("image", "<w:p><w:r><w:t>see </w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>boxed</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:p><w:p><w:r><w:t>next</w:t></w:r></w:p>");
    d.edit("see ", "look ");
    let x = d.xml();
    assert!(x.contains("look ") && x.contains("<w:t>boxed</w:t></w:r></w:p></w:txbxContent></w:drawing>"), "{x}");
    assert!(!d.save(&d.buffer().replace("[TEXTBOX: boxed]", "")).0);
}

#[test]
fn replaced_and_new_lines() {
    let d = Doc::new("lines", &[p("alpha"), p("beta"), p("gamma")].concat());
    let (ok, o) = d.save("alpha\ncompletely different\nbrand new\ngamma");
    assert!(ok, "{o}");
    assert_eq!(d.buffer(), "alpha\ncompletely different\nbrand new\ngamma");
}

#[test]
fn table_edits_and_unsupported_lines() {
    let cell = |t: &str| format!("<w:tc>{}</w:tc>", p(t));
    let body = format!("{}<w:tbl><w:tr>{}{}</w:tr></w:tbl>{}", p("top"), cell("left"), cell("right"), p("bottom"));
    let d = Doc::new("table", &body);
    d.edit("right", "RIGHT");
    assert!(d.xml().contains(">RIGHT<") && d.xml().contains(">left<"));
    // dòng mới ngay sau bảng không được biến mất
    let b = d.buffer().replace("┘", "┘\nafter table");
    let (ok, o) = d.save(&b);
    assert!(ok, "{o}");
    assert!(d.xml().contains("after table"));
    // dòng chỉ có số trong bảng cũng không được mất âm thầm
    let before = d.xml();
    assert!(!d.save(&d.buffer().replace("\n└", "\n│ 150.000 │ 2024 │\n│ 7 │ 8 │\n└")).0);
    assert_eq!(before, d.xml());
    // gõ thêm dòng trong bảng: từ chối thay vì mất chữ
    let before = d.xml();
    let b = d.buffer().replace("\n└", "\n│ zzz  │      │\n│ qqq  │      │\n└");
    assert!(!d.save(&b).0);
    assert_eq!(before, d.xml());
}

#[test]
fn replacing_first_word_of_a_run_keeps_its_style() {
    let d = Doc::new("runs", "<w:p><w:r><w:t xml:space=\"preserve\">a </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r></w:p>");
    d.edit("a bold", "a BOLD");
    assert!(d.xml().contains("<w:b/></w:rPr><w:t>BOLD</w:t>"), "{}", d.xml());
}

#[test]
fn page_breaks_reported() {
    let d = Doc::new("pages", &format!("{}<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>two</w:t></w:r></w:p>", p("one")));
    assert!(d.open().contains("@@PAGEBREAK@@\n2\t2\t0\n@@PAGEBREAKEND@@"), "{}", d.open());
}

/// Trang cao đúng 10 dòng 12pt (line exact 240), không phụ thuộc font.
fn ten_line_pages(name: &str, body: &str) -> Vec<(usize, u32)> {
    let sect = "<w:sectPr><w:pgSz w:w=\"12000\" w:h=\"2400\"/><w:pgMar w:top=\"0\" w:bottom=\"0\" w:left=\"0\" w:right=\"0\" w:header=\"0\" w:footer=\"0\"/></w:sectPr>";
    let d = Doc::new(name, &format!("{body}{sect}"));
    add_entry(&d, "word/styles.xml", "<w:styles xmlns:w=\"w\"><w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"exact\"/></w:pPr></w:pPrDefault></w:docDefaults></w:styles>");
    let o = d.open();
    let block = o.split("@@PAGEBREAK@@\n").nth(1).unwrap().split("@@PAGEBREAKEND@@").next().unwrap();
    block.lines().map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f[0].parse().unwrap(), f[1].parse().unwrap()) }).collect()
}

fn lines(n: usize) -> String {
    (0..n).map(|i| p(&format!("l{i}"))).collect()
}

#[test]
fn layout_fills_pages_and_keeps_with_next() {
    assert_eq!(ten_line_pages("fill", &lines(25)), [(11, 2), (21, 3)]);
    let keep = "<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:t>head</w:t></w:r></w:p>";
    assert_eq!(ten_line_pages("keep", &format!("{}{keep}{}", lines(9), p("next"))), [(10, 2)]);
}

#[test]
fn layout_widow_control_moves_short_paragraph() {
    // đoạn 3 dòng (2 ngắt dòng mềm) khi chỉ còn 2 dòng trống: sang trang cả đoạn
    let three = "<w:p><w:r><w:t>a</w:t><w:br/><w:t>b</w:t><w:br/><w:t>c</w:t></w:r></w:p>";
    assert_eq!(ten_line_pages("widow", &format!("{}{three}", lines(8))), [(9, 2)]);
}

#[test]
fn layout_table_rows_repeat_header_and_do_not_split() {
    let row = |props: &str, text: &str| format!("<w:tr><w:trPr>{props}</w:trPr>{}</w:tr>", tc(&text.split(' ').map(p).collect::<String>(), ""));
    let rows: String = (0..10).map(|_| row("<w:cantSplit/>", "x y")).collect();
    let table = format!("<w:tbl><w:tblPr/>{}{rows}</w:tbl>", row("<w:tblHeader/>", "title"));
    // mỗi trang: tiêu đề (1 dòng 12pt) + 4 dòng x 2 = 9/10. Không lặp tiêu đề
    // thì trang 2 chứa 5 dòng và vị trí ngắt trang 3 sẽ khác.
    // buffer: ┌, tiêu đề, rồi mỗi dòng Word = ├ + 2 dòng
    assert_eq!(ten_line_pages("rows_flow", &table), [(16, 2), (28, 3)]);
}

#[test]
fn deleting_lettered_list_item_saves() {
    let item = |t: &str| format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>{t}</w:t></w:r></w:p>");
    let d = Doc::new("letters", &[item("one"), item("two"), item("three")].concat());
    let numbering = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1)"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;
    let f = std::fs::OpenOptions::new().read(true).write(true).open(&d.0).unwrap();
    let mut z = zip::ZipWriter::new_append(f).unwrap();
    z.start_file("word/numbering.xml", zip::write::FileOptions::default()).unwrap();
    z.write_all(numbering.as_bytes()).unwrap();
    z.finish().unwrap();
    assert_eq!(d.buffer(), "a) one\nb) two\nc) three");
    let (ok, o) = d.save("a) one\nc) three");
    assert!(ok, "{o}");
    assert_eq!(d.buffer(), "a) one\nb) three");
}

#[test]
fn refuses_empty_buffer_and_row_removal() {
    let cell = |t: &str| format!("<w:tc>{}</w:tc>", p(t));
    let row = |a: &str, b: &str| format!("<w:tr>{}{}</w:tr>", cell(a), cell(b));
    let body = format!("{}<w:tbl>{}{}{}</w:tbl>", p("top"), row("a1", "b1"), row("a2", "b2"), row("a3", "b3"));
    let d = Doc::new("rows", &body);
    let before = d.xml();
    let lines: Vec<String> = d.buffer().lines().map(str::to_string).collect();
    let at = lines.iter().position(|l| l.contains("a2")).unwrap();
    for remove in [1, 2] {
        let mut l = lines.clone();
        l.drain(at..at + remove);
        assert!(!d.save(&l.join("\n")).0);
    }
    assert!(!d.save("").0);
    assert!(!d.save("top").0); // xoá cả bảng
    assert_eq!(before, d.xml());
    d.edit("a2", "A2");
    assert!(d.xml().contains(">A2<") && d.xml().contains(">a3<"));
}

#[test]
fn numbered_item_containing_its_number() {
    let d = Doc::new("num", "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>1</w:t></w:r></w:p>");
    let b = d.buffer();
    assert!(d.save(&format!("{b}0")).0);
    assert!(d.xml().contains("<w:t>10</w:t>"), "{}", d.xml());
}

#[test]
fn moved_paragraph_keeps_its_xml() {
    let rich = "<w:p><w:pPr><w:pStyle w:val=\"Heading2\"/></w:pPr><w:hyperlink r:id=\"r1\"><w:r><w:t>link here</w:t></w:r></w:hyperlink><w:r><w:drawing/></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r></w:p>";
    let d = Doc::new("move", &[rich.to_string(), p("second one"), p("third one here")].concat());
    let b = d.buffer();
    let mut l: Vec<&str> = b.lines().collect();
    let first = l.remove(0);
    l.push(first);
    let (ok, o) = d.save(&l.join("\n"));
    assert!(ok, "{o}");
    assert!(d.xml().contains(&format!("{}{rich}", p("third one here"))), "{}", d.xml());
    // di chuyển + sửa cùng lúc: từ chối thay vì mất link
    let before = d.xml();
    let b = d.buffer();
    let mut l: Vec<String> = b.lines().map(str::to_string).collect();
    let last = l.pop().unwrap();
    l.insert(0, last.replace("link here", "link there"));
    assert!(!d.save(&l.join("\n")).0);
    assert_eq!(before, d.xml());
}

#[test]
fn refuses_removing_a_table_cell() {
    let cell = |t: &str| format!("<w:tc>{}</w:tc>", p(t));
    let d = Doc::new("cells", &format!("<w:tbl><w:tr>{}{}{}</w:tr></w:tbl>", cell("aa"), cell("bb"), cell("cc")));
    let before = d.xml();
    let b = d.buffer().replace("│ bb   ", "");
    assert_ne!(b, d.buffer());
    assert!(!d.save(&b).0);
    assert_eq!(before, d.xml());
}

#[test]
fn refuses_silently_misplacing_a_line_across_a_table() {
    let table = format!("<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>", p("cell"));
    for (name, body, from, to) in [("above", format!("{table}{}{}", p("one"), p("two")), 4, 0), ("below", format!("{}{table}", p("one")), 0, 3)] {
        let d = Doc::new(name, &body);
        let before = d.xml();
        let b = d.buffer();
        let mut l: Vec<&str> = b.lines().collect();
        let x = l.remove(from);
        l.insert(to, x);
        assert!(!d.save(&l.join("\n")).0, "{name}");
        assert_eq!(before, d.xml());
    }
}

#[test]
fn table_with_tabs_and_breaks_stays_aligned() {
    let cell = |t: &str| format!("<w:tc><w:p><w:r>{t}</w:r></w:p></w:tc>");
    let t = |s: &str| format!("<w:t>{s}</w:t>");
    let row = |a: String, b: String| format!("<w:tr>{}{}</w:tr>", cell(&a), cell(&b));
    let d = Doc::new("tabs", &format!(
        "<w:tbl>{}{}</w:tbl>",
        row(format!("<w:tab/>{}", t("abc")), format!("<w:tab/><w:tab/>{}", t("x"))),
        row(t("abcdefghijklmn"), format!("{}<w:br/>{}", t("a"), t("b"))),
    ));
    // độ rộng như Vim vẽ với tabstop=8
    let width = |l: &str| l.chars().fold(0, |c, ch| c + match ch { '\t' => 8 - c % 8, _ => 1 });
    let b = d.buffer();
    let w: Vec<usize> = b.lines().map(width).collect();
    assert!(w.iter().all(|&x| x == w[0]), "{w:?}\n{b}");
}

#[test]
fn num_id_zero_is_not_a_list() {
    let d = Doc::new("num0", "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"0\"/></w:numPr></w:pPr><w:r><w:t>plain</w:t></w:r></w:p>");
    assert_eq!(d.buffer(), "plain");
}

fn tc(content: &str, props: &str) -> String {
    format!("<w:tc><w:tcPr>{props}</w:tcPr>{content}</w:tc>")
}

#[test]
fn merged_cells_keep_columns() {
    let row = |c: &[String]| format!("<w:tr>{}</w:tr>", c.concat());
    let d = Doc::new("merged", &format!(
        "<w:tbl>{}{}{}</w:tbl>",
        row(&[tc(&p("wide"), "<w:gridSpan w:val=\"2\"/><w:vMerge w:val=\"restart\"/>"), tc(&p("cc"), "")]),
        row(&[tc("<w:p/>", "<w:gridSpan w:val=\"2\"/><w:vMerge/>"), tc(&p("dd"), "")]),
        row(&[tc(&p("a1"), ""), tc(&p("b1"), ""), tc(&p("c1"), "")]),
    ));
    assert_eq!(d.buffer(), "\
┌─────────────┬──────┐
│ wide        │ cc   │
├             ├──────┤
│             │ dd   │
├──────┬──────┼──────┤
│ a1   │ b1   │ c1   │
└──────┴──────┴──────┘");
    d.edit("cc ", "CC ");
    d.edit("b1 ", "B1 ");
    let x = d.xml();
    assert!(x.contains(">CC<") && x.contains(">B1<") && x.contains("<w:vMerge/>"), "{x}");
}

#[test]
fn nested_table_stays_in_its_cell() {
    let inner = format!("<w:tbl><w:tr>{}{}</w:tr></w:tbl>", tc(&p("in1"), ""), tc("<w:p/>", ""));
    let outer = format!("<w:tbl><w:tr>{}{}</w:tr></w:tbl>",
        tc(&format!("{}{inner}{}", p("outer1"), p("after")), ""), tc(&p("outer2"), ""));
    let d = Doc::new("nested", &outer);
    let b = d.buffer();
    let lines: Vec<&str> = b.lines().collect();
    assert_eq!(lines.len(), 6, "{b}");
    assert!(lines[1].contains("outer1") && lines[1].contains("outer2") && lines[2].contains("┆ in1"), "{b}");
    d.edit("┆ in1", "┆ IN1");
    d.edit("after ", "AFTER ");
    d.edit("outer2", "OUTER2");
    let x = d.xml();
    assert!(x.contains(">IN1<") && x.contains(">AFTER<") && x.contains(">OUTER2<") && !x.contains('┆'), "{x}");
    // gõ vào đoạn rỗng của bảng lồng không kéo theo dấu ┆
    let b = d.buffer();
    let empty = b.lines().nth(3).unwrap().to_string();
    assert!(d.save(&b.replace(&empty, &empty.replacen("┆     ", "┆ new ", 1))).0);
    assert!(d.xml().contains(">new<") && !d.xml().contains('┆'), "{}", d.xml());
}

#[test]
fn symbols_and_hyphen_survive_edits() {
    let d = Doc::new("sym", "<w:p><w:r><w:t>ok </w:t><w:sym w:font=\"Wingdings\" w:char=\"F0FC\"/><w:t xml:space=\"preserve\"> e</w:t><w:noBreakHyphen/><w:t>mail</w:t></w:r></w:p>");
    assert_eq!(d.buffer(), "ok ✓ e\u{2011}mail");
    d.edit("mail", "post");
    let x = d.xml();
    assert!(x.contains("<w:sym w:font=\"Wingdings\" w:char=\"F0FC\"/>") && x.contains("<w:noBreakHyphen/>"), "{x}");
    // sửa 2 phía của ký hiệu cùng lúc: từ chối
    assert!(!d.save("OK ✓ e\u{2011}POST").0);
    assert_eq!(x, d.xml());
}

#[test]
fn readonly_blocks_are_shown_and_kept() {
    let math = "<m:oMath><m:r><m:t>x+1</m:t></m:r></m:oMath>";
    let boxed = "<w:r><mc:AlternateContent><mc:Choice><w:drawing><w:txbxContent><w:p><w:r><w:t>in box</w:t></w:r></w:p></w:txbxContent></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>in box</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r>";
    let del = "<w:del w:id=\"1\"><w:r><w:delText>gone</w:delText></w:r></w:del>";
    let d = Doc::new("blocks", &format!(
        "<w:p><w:r><w:t>head</w:t></w:r>{math}{boxed}{del}<w:ins w:id=\"2\"><w:r><w:t>new</w:t></w:r></w:ins></w:p>"
    ));
    assert_eq!(d.buffer(), "head[MATH: x+1][TEXTBOX: in box][-gone-]new");
    assert!(d.open().contains("008000"));
    d.edit("head", "HEAD");
    let x = d.xml();
    assert!(x.contains(math) && x.contains(boxed) && x.contains(del), "{x}");
    for (from, to) in [("x+1", "x+2"), ("in box", "out"), ("[-gone-]", "")] {
        assert!(!d.save(&d.buffer().replace(from, to)).0, "{from}");
        assert_eq!(x, d.xml());
    }
}

#[test]
fn cell_with_trailing_space_keeps_run_styles() {
    let para = "<w:p><w:r><w:t>Performance</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\"> Management </w:t></w:r></w:p>";
    let d = Doc::new("trail", &format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", tc(para, "")));
    d.edit("Performance", "Qerformance");
    let x = d.xml();
    assert!(x.contains("<w:t>Qerformance</w:t>") && x.contains("<w:b/></w:rPr><w:t xml:space=\"preserve\"> Management </w:t>"), "{x}");
}

#[test]
fn internal_links_point_to_bookmarked_line() {
    let toc = "<w:p><w:hyperlink w:anchor=\"_Toc1\"><w:r><w:t>1. Intro</w:t></w:r></w:hyperlink></w:p>";
    let field = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> PAGE</w:instrText></w:r><w:r><w:instrText>REF _Toc2 \\h </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>see</w:t></w:r></w:p>";
    // bookmark trong đoạn, và bookmark nằm giữa 2 đoạn trỏ vào ô thứ 2 của bảng
    let head = "<w:p><w:bookmarkStart w:id=\"1\" w:name=\"_Toc1\"/><w:r><w:t>Intro</w:t></w:r></w:p>";
    let table = format!("<w:tbl><w:tr>{}{}</w:tr></w:tbl>", tc(&p("a"), ""),
        tc("<w:bookmarkStart w:id=\"2\" w:name=\"_Toc2\"/><w:p><w:r><w:t>b</w:t></w:r></w:p>", ""));
    let d = Doc::new("links", &format!("{toc}{field}{head}{table}"));
    let o = d.open();
    let links = o.split("@@LINKS@@\n").nth(1).unwrap().split("@@LINKSEND@@").next().unwrap();
    let pairs: Vec<(&str, &str)> = links.lines().map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f[0], f[3]) }).collect();
    assert_eq!(pairs, [("1", "3"), ("2", "5")], "{o}");
}

#[test]
fn touching_tables_are_edited_separately() {
    let t = |a: &str| format!("<w:tbl><w:tr>{}</w:tr><w:tr>{}</w:tr></w:tbl>", tc(&p(a), ""), tc(&p("row two"), ""));
    let d = Doc::new("touch", &[t("first"), t("second")].concat());
    assert_eq!(d.buffer().matches('┌').count(), 2, "{}", d.buffer());
    d.edit("second", "SECOND");
    let x = d.xml();
    assert!(x.split("</w:tbl>").nth(1).unwrap().contains("SECOND") && x.contains("first"), "{x}");
}

#[test]
fn underline_strike_vert_toggle() {
    let d = Doc::new("deco", "<w:p><w:r><w:rPr><w:u w:val=\"double\"/><w:dstrike/><w:rPrChange><w:rPr><w:b/></w:rPr></w:rPrChange></w:rPr><w:t>deco</w:t></w:r></w:p>");
    let o = d.open();
    // định dạng cũ trong rPrChange không được tính; cờ u+s
    assert!(o.contains("1\t1\t4\t0\t0\t-\t-\t-\t-\tus"), "{o}");
    for (cmd, want, gone) in [("toggleunderline", "", "<w:u "), ("togglestrike", "", "strike"), ("togglesuper", "<w:vertAlign w:val=\"superscript\"/>", "baseline")] {
        assert!(run(&["setstyle", &d.0, "P0", cmd, ""]).0, "{cmd}");
        let x = d.xml();
        assert!(x.contains(want) && !x.contains(gone) && x.contains("<w:rPrChange><w:rPr><w:b/></w:rPr></w:rPrChange>"), "{cmd}: {x}");
    }
}

#[test]
fn external_links_only_web_and_mail() {
    let field = |url: &str, t: &str| format!("<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> HYPERLINK \"{url}\" </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>{t}</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:t> tail</w:t></w:r></w:p>");
    let d = Doc::new("urls", &[field("https://example.com/a?x=1&amp;y=2", "site"), field("file:///etc/passwd", "bad")].concat());
    let o = d.open();
    let links = o.split("@@LINKS@@\n").nth(1).unwrap().split("@@LINKSEND@@").next().unwrap();
    assert_eq!(links, "1\t1\t4\thttps://example.com/a?x=1&y=2\n", "{o}");
}

/// Thêm entry vào file zip của Doc.
fn add_entry(d: &Doc, name: &str, content: &str) {
    let f = std::fs::OpenOptions::new().read(true).write(true).open(&d.0).unwrap();
    let mut z = zip::ZipWriter::new_append(f).unwrap();
    z.start_file(name, zip::write::FileOptions::default()).unwrap();
    z.write_all(content.as_bytes()).unwrap();
    z.finish().unwrap();
}

fn entry(d: &Doc, name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::fs::File::open(&d.0).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn header_part_is_edited_without_touching_body() {
    let d = Doc::new("header", &p("body text"));
    add_entry(&d, "word/header1.xml", &format!("<w:hdr xmlns:w=\"w\">{}</w:hdr>", p("head text")));
    let body = d.xml();
    let part = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_docx")).args(args).env("DOCX_PART", "word/header1.xml").output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned())
    };
    assert!(part(&["open", &d.0]).1.starts_with("head text\n"));
    let tmp = format!("{}.hdr", d.0);
    std::fs::write(&tmp, "new head\n").unwrap();
    assert!(part(&["save", &d.0, &tmp]).0);
    assert!(entry(&d, "word/header1.xml").contains("new head"));
    assert!(!part(&["listdel", &d.0, "P0"]).0);
    assert_eq!(body, d.xml());
}

#[test]
fn update_fields_setting_toggles_in_schema_order() {
    let d = Doc::new("fields", &p("x"));
    let settings = "<w:settings xmlns:w=\"w\"><w:zoom w:percent=\"100\"/><w:compat/></w:settings>";
    add_entry(&d, "word/settings.xml", settings);
    assert!(run(&["updatefields", &d.0, "on"]).0);
    assert!(entry(&d, "word/settings.xml").contains("<w:zoom w:percent=\"100\"/><w:updateFields w:val=\"true\"/><w:compat/>"));
    assert!(run(&["updatefields", &d.0, "off"]).0);
    assert_eq!(entry(&d, "word/settings.xml"), settings);
}

#[test]
fn shading_sections_and_comments_are_reported() {
    let sect = "<w:p><w:pPr><w:sectPr><w:pgSz w:w=\"16838\" w:h=\"11906\"/></w:sectPr></w:pPr><w:commentRangeStart w:id=\"7\"/><w:r><w:t>one</w:t></w:r></w:p>";
    let table = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", tc(&p("hi"), "<w:shd w:val=\"clear\" w:fill=\"FFCC00\"/>"));
    let d = Doc::new("notes", &format!("{sect}{table}{}", p("end")));
    add_entry(&d, "word/comments.xml", "<w:comments xmlns:w=\"w\"><w:comment w:id=\"7\" w:author=\"An\"><w:p><w:r><w:t>check &amp; fix</w:t></w:r></w:p></w:comment></w:comments>");
    let o = d.open();
    assert!(o.contains("@@SHADE@@\n3\t2\t7\tFFCC00\n"), "{o}");
    assert!(o.contains("1\tcomment\tAn: check & fix\n") && o.contains("1\tsection\tEnd of section 1: 29.7×21.0 cm landscape"), "{o}");
}

#[test]
fn accept_and_reject_changes() {
    let body = "<w:p><w:r><w:t>keep </w:t></w:r><w:ins w:id=\"1\"><w:r><w:t>new</w:t></w:r></w:ins><w:del w:id=\"2\"><w:r><w:delText xml:space=\"preserve\">old</w:delText></w:r></w:del></w:p>\
<w:p><w:pPr><w:rPr><w:ins w:id=\"3\"/></w:rPr></w:pPr><w:ins w:id=\"4\"><w:r><w:t>added line</w:t></w:r></w:ins></w:p><w:p><w:r><w:t>end</w:t></w:r></w:p>";
    for (what, buffer) in [("accept", "keep new\nadded line\nend"), ("reject", "keep old\nend")] {
        let d = Doc::new(what, body);
        assert!(run(&["changes", &d.0, what]).0);
        assert_eq!(d.buffer(), buffer, "{}", d.xml());
        assert!(!d.xml().contains("w:ins") && !d.xml().contains("w:del"), "{}", d.xml());
    }
    // chấp nhận đổi định dạng: giữ định dạng mới, bỏ bản cũ
    let d = Doc::new("fmt", "<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id=\"1\"><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>a</w:t></w:r></w:p>");
    assert!(run(&["changes", &d.0, "accept"]).0);
    assert!(d.xml().contains("<w:rPr><w:b/></w:rPr>"), "{}", d.xml());
    // gộp đoạn / đổi định dạng: từ chối, file giữ nguyên
    for bad in [
        "<w:p><w:pPr><w:rPr><w:del w:id=\"1\"/></w:rPr></w:pPr><w:r><w:t>a</w:t></w:r></w:p><w:p/>",
        "<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id=\"1\"><w:rPr/></w:rPrChange></w:rPr><w:t>a</w:t></w:r></w:p>",
    ] {
        let d = Doc::new("refuse", bad);
        let before = d.xml();
        let what = if bad.contains("rPrChange") { "reject" } else { "accept" };
        assert!(!run(&["changes", &d.0, what]).0);
        assert_eq!(before, d.xml());
    }
}

#[test]
fn accepting_a_deleted_row_removes_it() {
    let row = |mark: &str, t: &str| format!("<w:tr><w:trPr>{mark}</w:trPr>{}</w:tr>", tc(&p(t), ""));
    let table = |a: String, b: String| format!("<w:tbl>{a}{b}</w:tbl>{}", p("end"));
    let d = Doc::new("rows_del", &table(row("", "stay"), row("<w:del w:id=\"1\"/>", "gone")));
    assert!(run(&["changes", &d.0, "accept"]).0);
    assert!(d.xml().contains("stay") && !d.xml().contains("gone"), "{}", d.xml());
    let d = Doc::new("table_del", &table(row("<w:del w:id=\"1\"/>", "a"), row("<w:del w:id=\"2\"/>", "b")));
    assert!(run(&["changes", &d.0, "accept"]).0);
    assert_eq!(d.buffer(), "end", "{}", d.xml());
    assert!(!d.xml().contains("w:tbl"), "{}", d.xml());
}

#[test]
fn deletefile_refuses_media_used_by_any_part() {
    let d = Doc::new("media", &p("x"));
    let rels = |img: &str| format!("<Relationships><Relationship Id=\"r1\" Target=\"media/{img}\"/></Relationships>");
    add_entry(&d, "word/header1.xml", &format!("<w:hdr xmlns:w=\"w\">{}</w:hdr>", p("h")));
    add_entry(&d, "word/_rels/header1.xml.rels", &rels("head.png"));
    add_entry(&d, "word/_rels/document.xml.rels", &rels("body.png"));
    add_entry(&d, "word/media/head.png", "h");
    add_entry(&d, "word/media/body.png", "b");
    for part in ["", "word/header1.xml"] {
        for img in ["head.png", "body.png"] {
            let o = Command::new(env!("CARGO_BIN_EXE_docx")).args(["deletefile", &d.0, img]).env("DOCX_PART", part).output().unwrap();
            assert!(!o.status.success(), "{part} {img}");
        }
    }
    assert_eq!(entry(&d, "word/media/head.png"), "h");
}

#[test]
fn table_rows_add_and_delete() {
    let row = |a: &str, am: &str, b: &str| format!("<w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}</w:tr>",
        tc(&if a.is_empty() { "<w:p/>".to_string() } else { p(a) }, am), tc(b, ""));
    let styled = "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>bee</w:t></w:r></w:p>";
    let d = Doc::new("rowops", &format!("<w:tbl>{}{}</w:tbl>{}",
        row("tall", "<w:tcW w:w=\"900\"/><w:vMerge w:val=\"restart\"/>", styled),
        row("", "<w:vMerge/>", &p("two")), p("end")));
    // thêm giữa vùng gộp: ô nối tiếp vùng gộp, giữ định dạng, không chép chữ
    assert!(run(&["rowadd", &d.0, "P0", "below"]).0);
    let x = d.xml();
    assert_eq!(x.matches("<w:tr>").count(), 3, "{x}");
    assert!(x.contains("<w:tcPr><w:tcW w:w=\"900\"/><w:vMerge/></w:tcPr><w:p></w:p></w:tc><w:tc><w:tcPr></w:tcPr><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr></w:r></w:p>"), "{x}");
    // chèn giữa 2 dòng tiêu đề: dòng mới cũng phải là tiêu đề
    assert_eq!(x.matches("<w:tblHeader/>").count(), 3, "{x}");
    // xoá dòng mở đầu ô gộp: dòng kế thành đầu vùng và nhận nội dung
    assert!(run(&["rowdel", &d.0, "P0"]).0);
    let x = d.xml();
    assert!(x.contains("tall") && !x.contains("bee"), "{x}");
    assert_eq!(x.matches("w:val=\"restart\"").count(), 1, "{x}");
    assert!(d.buffer().contains("tall"), "{}", d.buffer());
    // ngoài bảng, và dòng cuối cùng của bảng: từ chối
    assert!(!run(&["rowadd", &d.0, "P4", "below"]).0, "{}", d.buffer());
    assert!(run(&["rowdel", &d.0, "P0"]).0);
    let before = d.xml();
    assert!(!run(&["rowdel", &d.0, "P0"]).0);
    assert_eq!(before, d.xml());
}

#[test]
fn warns_when_track_changes_is_on() {
    for (setting, warned) in [("<w:trackRevisions/>", true), ("<w:trackRevisions w:val=\"false\"/>", false), ("", false)] {
        let d = Doc::new("tracking", &p("x"));
        add_entry(&d, "word/settings.xml", &format!("<w:settings xmlns:w=\"w\">{setting}</w:settings>"));
        assert_eq!(d.open().contains("\ttrack\t"), warned, "{setting}");
    }
}

#[test]
fn row_delete_keeps_heir_text_and_uses_outer_row() {
    let row = |c: String| format!("<w:tr>{c}</w:tr>");
    let merged = format!("<w:tbl>{}{}</w:tbl>",
        row(tc(&p("top"), "<w:vMerge w:val=\"restart\"/>")), row(tc(&p("hidden"), "<w:vMerge/>")));
    let d = Doc::new("heir", &merged);
    assert!(run(&["rowdel", &d.0, "P0"]).0);
    let x = d.xml();
    assert!(x.contains(">top<") && x.contains(">hidden<"), "{x}");
    // con trỏ trong bảng lồng: xoá dòng ngoài đang nhìn thấy
    let inner = format!("<w:tbl>{}{}</w:tbl>", row(tc(&p("in1"), "")), row(tc(&p("in2"), "")));
    let outer = format!("<w:tbl>{}{}</w:tbl>", row(tc(&format!("{inner}{}", p("a")), "")), row(tc(&p("keep"), "")));
    let d = Doc::new("outer_row", &outer);
    assert!(run(&["rowdel", &d.0, "P0"]).0);
    let x = d.xml();
    assert!(!x.contains("in2") && x.contains("keep") && x.matches("<w:tbl>").count() == 1, "{x}");
}
