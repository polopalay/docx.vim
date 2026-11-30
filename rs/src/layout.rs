//! Dàn trang mô phỏng Word để biết trang nào bắt đầu ở đâu. CHỈ ĐỌC, không
//! dính gì tới đường lưu file.
//!
//! Đơn vị: point. Mỗi paragraph thành danh sách dòng (chiều cao), bảng thành
//! dòng/ô, rồi xếp lần lượt vào trang.
//!
//! ponytail: không xử lý hình trôi (trừ top-and-bottom), textbox, footnote,
//! kerning, hyphenation; nhiều cột tính gần đúng. Thêm khi sai số cần nhỏ hơn.

use std::collections::HashMap;
use ttf_parser::Face;

// ---------------------------------------------------------------- XML ----

#[derive(Default, Clone)]
pub struct Node {
    pub name: String,
    attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
    /// Byte bắt đầu của thẻ, trùng Paragraph::byte_range.0 của parser.
    pub start: usize,
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or("").to_string()
}

/// XML -> cây (bỏ namespace). Nhánh mc:Fallback bị bỏ để không tính 2 lần.
pub fn dom(xml: &[u8]) -> Node {
    use quick_xml::events::Event;
    let mut reader = quick_xml::reader::Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut stack = vec![Node::default()];
    loop {
        let start = reader.buffer_position();
        buf.clear();
        let Ok(event) = reader.read_event_into(&mut buf) else { break };
        let node = |e: &quick_xml::events::BytesStart<'_>| Node {
            name: local(e.name().as_ref()),
            attrs: e
                .attributes()
                .flatten()
                .map(|a| (local(a.key.as_ref()), String::from_utf8_lossy(&a.value).into_owned()))
                .collect(),
            start,
            ..Node::default()
        };
        match event {
            Event::Start(e) => stack.push(node(&e)),
            Event::Empty(e) => stack.last_mut().unwrap().children.push(node(&e)),
            Event::End(_) if stack.len() > 1 => {
                let n = stack.pop().unwrap();
                if n.name != "Fallback" {
                    stack.last_mut().unwrap().children.push(n);
                }
            }
            Event::Text(t) => {
                let top = stack.last_mut().unwrap();
                if top.name == "t" {
                    top.text.push_str(&t.unescape().unwrap_or_default());
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    stack.swap_remove(0)
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    fn num(&self, name: &str) -> Option<f32> {
        self.attr(name)?.parse().ok()
    }
    /// Giá trị twips -> point.
    fn tw(&self, name: &str) -> Option<f32> {
        self.num(name).map(|v| v / 20.0)
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |n, p| n.child(p))
    }
    /// Phần tử con cháu đầu tiên tên `name`.
    fn find(&self, name: &str) -> Option<&Node> {
        self.children.iter().find_map(|c| if c.name == name { Some(c) } else { c.find(name) })
    }
    /// Thuộc tính bật/tắt kiểu <w:b/> hoặc <w:b w:val="0"/>.
    fn on(&self) -> bool {
        !matches!(self.attr("val"), Some("0" | "false" | "off" | "none"))
    }
}

// ------------------------------------------------------------- Styles ----

#[derive(Clone)]
struct PProps {
    before: f32,
    after: f32,
    line: f32,
    rule: Rule,
    left: f32,
    right: f32,
    /// firstLine (dương) hoặc hanging (âm)
    first: f32,
    keep_next: bool,
    keep_lines: bool,
    break_before: bool,
    widow: bool,
    contextual: bool,
    tabs: Vec<(f32, bool)>,
    /// chiều cao thêm do viền trên/dưới (bề dày + khoảng cách)
    border: (f32, f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    Auto,
    Exact,
    AtLeast,
}

impl Default for PProps {
    fn default() -> Self {
        PProps {
            before: 0.0, after: 0.0, line: 240.0, rule: Rule::Auto, left: 0.0, right: 0.0, first: 0.0,
            keep_next: false, keep_lines: false, break_before: false, widow: true, contextual: false,
            tabs: Vec::new(),
            border: (0.0, 0.0),
        }
    }
}

#[derive(Clone)]
struct RProps {
    size: f32,
    font: String,
    bold: bool,
    italic: bool,
    caps: bool,
    hidden: bool,
}

impl Default for RProps {
    fn default() -> Self {
        RProps { size: 10.0, font: "Times New Roman".into(), bold: false, italic: false, caps: false, hidden: false }
    }
}

fn apply_ppr(p: &mut PProps, ppr: &Node) {
    for c in &ppr.children {
        match c.name.as_str() {
            "spacing" => {
                if let Some(v) = c.tw("before") {
                    p.before = v;
                }
                if let Some(v) = c.tw("after") {
                    p.after = v;
                }
                // "auto spacing" kiểu HTML: Word dùng 14pt
                if c.attr("beforeAutospacing").is_some_and(|v| v == "1" || v == "true") {
                    p.before = 14.0;
                }
                if c.attr("afterAutospacing").is_some_and(|v| v == "1" || v == "true") {
                    p.after = 14.0;
                }
                if let Some(v) = c.num("line") {
                    p.line = v;
                    p.rule = match c.attr("lineRule") {
                        Some("exact") => Rule::Exact,
                        Some("atLeast") => Rule::AtLeast,
                        _ => Rule::Auto,
                    };
                }
            }
            "ind" => {
                if let Some(v) = c.tw("left").or_else(|| c.tw("start")) {
                    p.left = v;
                }
                if let Some(v) = c.tw("right").or_else(|| c.tw("end")) {
                    p.right = v;
                }
                if let Some(v) = c.tw("firstLine") {
                    p.first = v;
                }
                if let Some(v) = c.tw("hanging") {
                    p.first = -v;
                }
            }
            "tabs" => {
                for t in &c.children {
                    let Some(pos) = t.tw("pos") else { continue };
                    p.tabs.retain(|x| (x.0 - pos).abs() > 0.1);
                    let kind = t.attr("val").unwrap_or("left");
                    if kind != "clear" {
                        p.tabs.push((pos, matches!(kind, "right" | "end" | "center" | "decimal")));
                    }
                }
                p.tabs.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            "pBdr" => {
                let side = |name| {
                    c.child(name).filter(|b| b.on() && b.attr("val") != Some("nil")).map_or(0.0, |b| {
                        b.num("sz").unwrap_or(4.0) / 8.0 + b.num("space").unwrap_or(0.0)
                    })
                };
                p.border = (side("top"), side("bottom"));
            }
            "keepNext" => p.keep_next = c.on(),
            "keepLines" => p.keep_lines = c.on(),
            "pageBreakBefore" => p.break_before = c.on(),
            "widowControl" => p.widow = c.on(),
            "contextualSpacing" => p.contextual = c.on(),
            _ => {}
        }
    }
}

fn apply_rpr(r: &mut RProps, rpr: &Node, theme: &(String, String)) {
    for c in &rpr.children {
        match c.name.as_str() {
            "sz" => r.size = c.num("val").map_or(r.size, |v| v / 2.0),
            "rFonts" => {
                if let Some(f) = c.attr("ascii").or_else(|| c.attr("hAnsi")) {
                    r.font = f.to_string();
                }
                if let Some(t) = c.attr("asciiTheme").or_else(|| c.attr("hAnsiTheme")) {
                    r.font = if t.starts_with("major") { theme.0.clone() } else { theme.1.clone() };
                }
            }
            "b" => r.bold = c.on(),
            "i" => r.italic = c.on(),
            "caps" => r.caps = c.on(),
            "vanish" => r.hidden = c.on(),
            _ => {}
        }
    }
}

// -------------------------------------------------------------- Fonts ----

/// Thư mục font theo hệ điều hành; thêm qua biến DOCX_FONT_DIRS (ngăn bằng
/// ':' hoặc ';' trên Windows).
fn font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("DOCX_FONT_DIRS")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
        dirs.push(home.join("Library/Fonts"));
        dirs.push(home.join(".fonts"));
        dirs.push(home.join(".local/share/fonts"));
    }
    if let Some(win) = std::env::var_os("WINDIR").map(std::path::PathBuf::from) {
        dirs.push(win.join("Fonts"));
    }
    for d in [
        "/Library/Fonts", "/System/Library/Fonts", "/System/Library/Fonts/Supplemental",
        "/usr/share/fonts/truetype/msttcorefonts", "/usr/share/fonts/truetype/crosextra",
        "/usr/share/fonts/truetype/liberation", "/usr/share/fonts/truetype/liberation2",
    ] {
        dirs.push(d.into());
    }
    dirs
}

/// Tên file (viết thường, bỏ dấu cách/gạch) -> đường dẫn.
fn font_files() -> HashMap<String, std::path::PathBuf> {
    let mut out = HashMap::new();
    for dir in font_dirs() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf")) {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
                out.entry(stem.replace([' ', '-', '_'], "")).or_insert(path);
            }
        }
    }
    out
}

struct Font {
    face: Option<Face<'static>>,
    /// hệ số bề ngang khi phải mượn font khác
    scale: f32,
    /// chiều cao 1 dòng đơn / cỡ chữ
    line: f32,
}

#[derive(Default)]
struct Fonts {
    files: HashMap<String, std::path::PathBuf>,
    loaded: HashMap<(String, bool, bool), Font>,
    widths: HashMap<(String, bool, bool, char), f32>,
    /// font tài liệu cần mà máy không có
    missing: std::collections::BTreeSet<String>,
}

impl Fonts {
    fn open(&self, family: &str, bold: bool, italic: bool) -> Option<Face<'static>> {
        let base = family.to_lowercase().replace([' ', '-', '_'], "");
        // tên file kiểu Windows
        let short = match base.as_str() {
            "timesnewroman" => "times",
            "couriernew" => "cour",
            "cambria" => "cambria",
            other => other,
        };
        let suffixes: &[&str] = match (bold, italic) {
            (false, false) => &["", "regular"],
            (true, false) => &["bold", "bd", "b"],
            (false, true) => &["italic", "i"],
            (true, true) => &["bolditalic", "bi", "z"],
        };
        let path = [base.as_str(), short]
            .iter()
            .flat_map(|b| suffixes.iter().map(move |s| format!("{b}{s}")))
            .find_map(|k| self.files.get(&k))
            .or_else(|| self.files.get(&base))?;
        // ponytail: giữ font trong RAM tới khi tiến trình thoát
        let data: &'static [u8] = Box::leak(std::fs::read(path).ok()?.into_boxed_slice());
        Face::parse(data, 0).ok()
    }

    fn font(&mut self, family: &str, bold: bool, italic: bool) -> &Font {
        let key = (family.to_string(), bold, italic);
        if !self.loaded.contains_key(&key) {
            // font thay thế cùng số đo, rồi font gần giống + hệ số
            let compatible: &[&str] = match family {
                "Calibri" | "Calibri Light" => &["Carlito"],
                "Cambria" => &["Caladea"],
                "Times New Roman" => &["Liberation Serif"],
                "Arial" => &["Liberation Sans"],
                _ => &[],
            };
            let exact = std::iter::once(family)
                .chain(compatible.iter().copied())
                .find_map(|f| self.open(f, bold, italic));
            // (font mượn, hệ số bề ngang, chiều cao dòng) theo số đo font gốc
            let (stand_in, scale, line) = match family {
                "Calibri" | "Calibri Light" => ("Arial", 0.87, Some(1.2207)),
                "Cambria" | "Cambria Math" => ("Times New Roman", 1.08, Some(1.1724)),
                "Consolas" => ("Courier New", 0.92, Some(1.1709)),
                _ => ("Times New Roman", 1.0, None),
            };
            let found = exact.is_some();
            if !found {
                self.missing.insert(family.to_string());
            }
            let face = exact
                .or_else(|| self.open(stand_in, bold, italic))
                .or_else(|| self.open("Liberation Serif", bold, italic));
            // Như Windows GDI: win ascent + descent + external leading
            // (phần lineGap của hhea chưa nằm trong win metrics).
            let measured = face.as_ref().map(|f| {
                let upem = f.units_per_em() as f32;
                let hhea = f.tables().hhea;
                let typographic = (hhea.ascender as f32 - hhea.descender as f32) / upem;
                let gap = hhea.line_gap as f32 / upem;
                match f.tables().os2 {
                    Some(os2) => {
                        let win = (os2.windows_ascender() as f32 - os2.windows_descender() as f32) / upem;
                        win + (gap - (win - typographic)).max(0.0)
                    }
                    None => typographic + gap,
                }
            });
            let line = if found { measured } else { line.or(measured) }.unwrap_or(1.15);
            self.loaded.insert(key.clone(), Font { face, scale: if found { 1.0 } else { scale }, line });
        }
        &self.loaded[&key]
    }

    /// Bề ngang 1 ký tự tính theo em.
    fn advance(&mut self, r: &RProps, c: char) -> f32 {
        let key = (r.font.clone(), r.bold, r.italic, c);
        if let Some(w) = self.widths.get(&key) {
            return *w;
        }
        let glyph = |f: &Font| {
            let face = f.face.as_ref()?;
            let w = face.glyph_hor_advance(face.glyph_index(c)?)?;
            Some(w as f32 / face.units_per_em() as f32 * f.scale)
        };
        let w = glyph(self.font(&r.font, r.bold, r.italic))
            .or_else(|| glyph(self.font("Arial Unicode", false, false)))
            .unwrap_or(if c as u32 >= 0x2E80 { 1.0 } else { 0.5 });
        self.widths.insert(key, w);
        w
    }
}

// ------------------------------------------------------------- Blocks ----

/// 1 dòng đã dàn.
#[derive(Clone)]
struct Line {
    h: f32,
    /// byte của paragraph chứa dòng
    para: usize,
    /// sau dòng này có ngắt trang chủ động
    brk: bool,
}

struct Para {
    lines: Vec<Line>,
    before: f32,
    after: f32,
    keep_next: bool,
    keep_lines: bool,
    widow: bool,
    break_before: bool,
    contextual: bool,
    style: String,
}

struct Cell {
    lines: Vec<Line>,
    /// vMerge: Some(true) = ô mở đầu, Some(false) = ô nối tiếp
    merge: Option<bool>,
    column: usize,
}

struct Row {
    cells: Vec<Cell>,
    /// chiều cao tối thiểu (trHeight) và có cố định không
    min: f32,
    exact: bool,
    cant_split: bool,
    header: bool,
    /// lề trên + dưới của ô và viền
    pad: f32,
    first: usize,
}

enum Block {
    Para(Para),
    Table(Vec<Row>),
}

/// Các phần của gói docx cần cho dàn trang.
#[derive(Default)]
pub struct Parts {
    pub styles: Vec<u8>,
    pub numbering: Vec<u8>,
    pub theme: Vec<u8>,
    pub settings: Vec<u8>,
    /// rel_id -> XML của header/footer
    pub headers: HashMap<String, Vec<u8>>,
}

struct Ctx {
    styles: HashMap<String, Node>,
    default_para: String,
    default_table: String,
    base_p: PProps,
    base_r: RProps,
    /// (major, minor)
    theme: (String, String),
    /// (numId, ilvl) -> pPr của cấp list
    levels: HashMap<(String, String), Node>,
    default_tab: f32,
    /// bước lưới dòng (docGrid type=lines), 0 = không dùng
    grid: f32,
    fonts: Fonts,
}

impl Ctx {
    fn new(parts: &Parts) -> Ctx {
        let theme_dom = dom(&parts.theme);
        let face = |which: &str| {
            theme_dom
                .find(which)
                .and_then(|n| n.child("latin"))
                .and_then(|n| n.attr("typeface"))
                .unwrap_or("Calibri")
                .to_string()
        };
        let theme = (face("majorFont"), face("minorFont"));
        let mut ctx = Ctx {
            styles: HashMap::new(),
            default_para: String::new(),
            default_table: String::new(),
            base_p: PProps::default(),
            base_r: RProps::default(),
            theme,
            levels: HashMap::new(),
            default_tab: dom(&parts.settings).find("defaultTabStop").and_then(|n| n.tw("val")).unwrap_or(36.0),
            grid: 0.0,
            fonts: Fonts { files: font_files(), ..Fonts::default() },
        };
        let mut styles = dom(&parts.styles);
        if let Some(root) = styles.children.pop() {
            for s in root.children {
                if s.name == "docDefaults" {
                    if let Some(p) = s.at(&["pPrDefault", "pPr"]) {
                        apply_ppr(&mut ctx.base_p, p);
                    }
                    if let Some(r) = s.at(&["rPrDefault", "rPr"]) {
                        apply_rpr(&mut ctx.base_r, r, &ctx.theme);
                    }
                } else if let Some(id) = s.attr("styleId").map(str::to_string) {
                    if s.attr("default").is_some_and(|v| v == "1" || v == "true") {
                        match s.attr("type") {
                            Some("paragraph") => ctx.default_para = id.clone(),
                            Some("table") => ctx.default_table = id.clone(),
                            _ => {}
                        }
                    }
                    ctx.styles.insert(id, s);
                }
            }
        }
        let numbering = dom(&parts.numbering);
        if let Some(root) = numbering.children.last() {
            let abstracts: HashMap<&str, &Node> = root
                .children
                .iter()
                .filter(|n| n.name == "abstractNum")
                .filter_map(|n| Some((n.attr("abstractNumId")?, n)))
                .collect();
            for num in root.children.iter().filter(|n| n.name == "num") {
                let (Some(id), Some(a)) = (
                    num.attr("numId"),
                    num.child("abstractNumId").and_then(|n| n.attr("val")).and_then(|v| abstracts.get(v)),
                ) else {
                    continue;
                };
                for lvl in a.children.iter().filter(|n| n.name == "lvl") {
                    if let (Some(i), Some(ppr)) = (lvl.attr("ilvl"), lvl.child("pPr")) {
                        let mut copy = Node { name: "pPr".into(), ..Node::default() };
                        copy.children = ppr.children.iter().filter(|c| c.name == "ind" || c.name == "tabs").cloned().collect();
                        ctx.levels.insert((id.to_string(), i.to_string()), copy);
                    }
                }
            }
        }
        ctx
    }

    /// Chuỗi style từ gốc basedOn tới `id`.
    fn chain<'a>(styles: &'a HashMap<String, Node>, id: &str) -> Vec<&'a Node> {
        let mut out = Vec::new();
        let mut next = styles.get(id);
        while let Some(s) = next.filter(|_| out.len() < 12) {
            out.push(s);
            next = s.child("basedOn").and_then(|b| b.attr("val")).and_then(|b| styles.get(b));
        }
        out.reverse();
        out
    }

    /// Thuộc tính paragraph + chữ mặc định của paragraph, theo thứ tự ưu tiên:
    /// mặc định < style bảng < style paragraph < list < định dạng trực tiếp.
    fn paragraph_props(&self, p: &Node, table_style: Option<&str>) -> (PProps, RProps, String) {
        let ppr = p.child("pPr");
        let id = ppr
            .and_then(|n| n.child("pStyle"))
            .and_then(|n| n.attr("val"))
            .unwrap_or(&self.default_para)
            .to_string();
        let (mut pp, mut rp) = (self.base_p.clone(), self.base_r.clone());
        let table = table_style.map(|t| Self::chain(&self.styles, t)).unwrap_or_default();
        let own = Self::chain(&self.styles, &id);
        let mut num = None;
        for s in table.iter().chain(&own) {
            if let Some(n) = s.child("pPr") {
                apply_ppr(&mut pp, n);
                num = n.child("numPr").map(num_ref).or(num);
            }
            if let Some(n) = s.child("rPr") {
                apply_rpr(&mut rp, n, &self.theme);
            }
        }
        let direct = ppr.and_then(|n| n.child("numPr")).map(num_ref);
        if let Some((id2, lvl)) = direct.map(|(i, l)| (i.or_else(|| num.as_ref().and_then(|n| n.0.clone())), l)).or(num.clone()) {
            if let Some(level) = id2.and_then(|i| self.levels.get(&(i, lvl))) {
                apply_ppr(&mut pp, level);
            }
        }
        if let Some(n) = ppr {
            apply_ppr(&mut pp, n);
        }
        (pp, rp, id)
    }

    fn line_height(&mut self, r: &RProps) -> f32 {
        r.size * self.fonts.font(&r.font, r.bold, r.italic).line
    }

    /// Dàn 1 paragraph vào bề ngang `width`.
    fn paragraph(&mut self, p: &Node, width: f32, table_style: Option<&str>) -> Para {
        let (pp, base, style) = self.paragraph_props(p, table_style);
        let mut items = Vec::new();
        self.items(p, &base, &mut items);
        let mut mark = base.clone();
        if let Some(r) = p.at(&["pPr", "rPr"]) {
            apply_rpr(&mut mark, r, &self.theme);
        }
        let mark_height = self.line_height(&mark);
        let usable = (width - pp.left - pp.right).max(10.0);

        // (chiều cao chữ, ngắt trang sau dòng) của từng dòng
        let mut raw: Vec<(f32, bool)> = Vec::new();
        let mut x = pp.first;
        let mut h = 0f32;
        // từ đang gom: bề ngang, cao
        let mut word: Vec<(f32, f32)> = Vec::new();
        // dòng hiện tại đã có nội dung
        let mut used = false;
        macro_rules! end_line {
            ($brk:expr) => {{
                raw.push((if h > 0.0 { h } else { mark_height }, $brk));
                x = 0.0;
                h = 0.0;
            }};
        }
        macro_rules! flush_word {
            () => {{
                let w: f32 = word.iter().map(|c| c.0).sum();
                if used && x + w > usable + 0.5 {
                    end_line!(false);
                    used = false;
                }
                for (cw, ch) in word.drain(..) {
                    // từ dài hơn cả dòng: cắt theo ký tự
                    if used && x + cw > usable + 0.5 {
                        end_line!(false);
                    }
                    x += cw;
                    h = h.max(ch);
                    used = true;
                }
            }};
        }
        let mut after_tab_right = false;
        for item in items {
            match item {
                Item::Char(w, ch, space) => {
                    if space {
                        flush_word!();
                        x += w; // khoảng trắng cuối dòng không đẩy xuống dòng
                        h = h.max(ch);
                        used = true;
                    } else {
                        word.push((w, ch));
                        if after_tab_right {
                            // chữ sau tab phải nằm bên trái điểm tab
                            x -= w.min(x);
                        }
                    }
                }
                Item::Tab(ch) => {
                    flush_word!();
                    after_tab_right = false;
                    let at = x + pp.left;
                    let custom = pp.tabs.iter().find(|t| t.0 > at + 0.5).copied();
                    // hanging indent tạo sẵn 1 điểm dừng ở lề trái
                    let hang = (pp.first < 0.0 && x < -0.5).then_some(0.0);
                    let next = match (hang, custom) {
                        (Some(z), Some(t)) if t.0 - pp.left < z => t.0 - pp.left,
                        (Some(z), _) => z,
                        (None, Some(t)) => {
                            after_tab_right = t.1;
                            t.0 - pp.left
                        }
                        (None, None) => ((at / self.default_tab).floor() + 1.0) * self.default_tab - pp.left,
                    };
                    if used && next > usable + 0.5 && !after_tab_right {
                        end_line!(false);
                    } else {
                        x = next.min(usable);
                    }
                    h = h.max(ch);
                    used = true;
                }
                Item::Image(w, ih) => {
                    flush_word!();
                    if used && x + w > usable + 0.5 {
                        end_line!(false);
                    }
                    x += w;
                    h = h.max(ih);
                    used = true;
                }
                Item::Break(page) => {
                    flush_word!();
                    after_tab_right = false;
                    end_line!(page);
                    used = false;
                }
            }
        }
        flush_word!();
        // đoạn kết thúc ngay sau ngắt trang: không thêm dòng trống
        if used || raw.last().is_none_or(|l| !l.1) {
            raw.push((if h > 0.0 { h } else { mark_height }, false));
        }
        let mut lines: Vec<Line> = raw
            .into_iter()
            .map(|(natural, brk)| {
                let h = match pp.rule {
                    Rule::Exact => pp.line / 20.0,
                    Rule::AtLeast => natural.max(pp.line / 20.0),
                    Rule::Auto if self.grid > 0.0 => (natural / self.grid).ceil().max(1.0) * self.grid * pp.line / 240.0,
                    // dòng chứa ảnh: hệ số dãn dòng chỉ cộng thêm theo cỡ chữ
                    Rule::Auto if natural > mark_height * 2.0 => natural + mark_height * (pp.line / 240.0 - 1.0),
                    Rule::Auto => natural * pp.line / 240.0,
                };
                Line { h, para: p.start, brk }
            })
            .collect();
        // ponytail: các đoạn liền nhau cùng viền thật ra chung 1 khung
        if let Some(first) = lines.first_mut() {
            first.h += pp.border.0;
        }
        if let Some(last) = lines.last_mut() {
            last.h += pp.border.1;
        }
        Para {
            lines,
            before: pp.before,
            after: pp.after,
            keep_next: pp.keep_next,
            keep_lines: pp.keep_lines,
            widow: pp.widow,
            break_before: pp.break_before,
            contextual: pp.contextual,
            style,
        }
    }

    /// Nội dung của paragraph theo thứ tự hiển thị.
    fn items(&mut self, node: &Node, base: &RProps, out: &mut Vec<Item>) {
        for c in &node.children {
            match c.name.as_str() {
                "pPr" | "del" | "moveFrom" => {}
                "r" => self.run(c, base, out),
                "oMath" | "oMathPara" => {
                    let h = self.line_height(base);
                    out.push(Item::Image(h * 4.0, h * 1.3));
                }
                _ => self.items(c, base, out),
            }
        }
    }

    fn run(&mut self, r: &Node, base: &RProps, out: &mut Vec<Item>) {
        let mut rp = base.clone();
        if let Some(rpr) = r.child("rPr") {
            if let Some(id) = rpr.child("rStyle").and_then(|n| n.attr("val")) {
                for s in Self::chain(&self.styles, id) {
                    if let Some(n) = s.child("rPr") {
                        apply_rpr(&mut rp, n, &self.theme);
                    }
                }
            }
            apply_rpr(&mut rp, rpr, &self.theme);
        }
        if rp.hidden {
            return;
        }
        let height = self.line_height(&rp);
        // chỉ số trên/dưới: chữ nhỏ hơn
        let small = r.at(&["rPr", "vertAlign"]).is_some_and(|v| v.attr("val") != Some("baseline"));
        let size = if small { rp.size * 0.65 } else { rp.size };
        let spacing = r.at(&["rPr", "spacing"]).and_then(|n| n.tw("val")).unwrap_or(0.0);
        for c in &r.children {
            match c.name.as_str() {
                "t" => {
                    for ch in c.text.chars() {
                        let ch = if rp.caps { ch.to_uppercase().next().unwrap_or(ch) } else { ch };
                        let w = self.fonts.advance(&rp, ch) * size + spacing;
                        out.push(Item::Char(w, height, ch == ' '));
                        if ch == '-' {
                            out.push(Item::Char(0.0, height, true));
                        }
                    }
                }
                "sym" | "noBreakHyphen" => out.push(Item::Char(size * 0.6, height, false)),
                "tab" | "ptab" => out.push(Item::Tab(height)),
                "br" => out.push(Item::Break(c.attr("type") == Some("page"))),
                "cr" => out.push(Item::Break(false)),
                "drawing" => {
                    // ảnh inline, hoặc ảnh trôi kiểu "trên và dưới"
                    let holder = c.child("inline").or_else(|| c.child("anchor").filter(|a| a.child("wrapTopAndBottom").is_some()));
                    if let Some(extent) = holder.and_then(|h| h.child("extent")) {
                        let emu = |n| extent.num(n).unwrap_or(0.0) / 12700.0;
                        out.push(Item::Image(emu("cx"), emu("cy")));
                    }
                }
                "pict" | "object" => {
                    let Some(style) = c.find("shape").and_then(|s| s.attr("style")) else { continue };
                    if style.contains("position:absolute") {
                        continue;
                    }
                    let pt = |key: &str| {
                        style.split(';').find_map(|kv| {
                            let (k, v) = kv.split_once(':')?;
                            if k.trim() != key {
                                return None;
                            }
                            let v = v.trim();
                            let (num, factor) = if let Some(n) = v.strip_suffix("in") {
                                (n, 72.0)
                            } else {
                                (v.trim_end_matches("pt"), 1.0)
                            };
                            num.parse::<f32>().ok().map(|n| n * factor)
                        })
                    };
                    out.push(Item::Image(pt("width").unwrap_or(0.0), pt("height").unwrap_or(0.0)));
                }
                _ => {}
            }
        }
    }

    /// Các khối con trực tiếp (đi xuyên sdt, customXml, ins...).
    fn blocks(&mut self, node: &Node, width: f32, table_style: Option<&str>, out: &mut Vec<Block>) {
        for c in &node.children {
            match c.name.as_str() {
                "p" => out.push(Block::Para(self.paragraph(c, width, table_style))),
                "tbl" => out.push(Block::Table(self.table(c, width))),
                "sectPr" | "tcPr" | "del" => {}
                _ => self.blocks(c, width, table_style, out),
            }
        }
    }

    fn table(&mut self, tbl: &Node, width: f32) -> Vec<Row> {
        let props = tbl.child("tblPr");
        let style = props
            .and_then(|p| p.child("tblStyle"))
            .and_then(|s| s.attr("val"))
            .unwrap_or(&self.default_table)
            .to_string();
        // lề ô và viền: style (kể cả style mặc định) rồi tới tblPr
        let mut margin = [5.4f32, 5.4, 0.0, 0.0]; // trái, phải, trên, dưới
        let mut border = 0f32;
        let mut cell_spacing = 0f32;
        {
            let mut sources: Vec<&Node> = Self::chain(&self.styles, &self.default_table);
            sources.extend(Self::chain(&self.styles, &style));
            let layers = sources.iter().filter_map(|s| s.child("tblPr")).chain(props);
            for layer in layers {
                if let Some(m) = layer.child("tblCellMar") {
                    for (i, names) in [["left", "start"], ["right", "end"], ["top", "top"], ["bottom", "bottom"]].iter().enumerate() {
                        if let Some(v) = names.iter().find_map(|n| m.child(n)).and_then(|n| n.tw("w")) {
                            margin[i] = v;
                        }
                    }
                }
                if let Some(v) = layer.child("tblCellSpacing").and_then(|n| n.tw("w")) {
                    cell_spacing = v;
                }
                if let Some(b) = layer.at(&["tblBorders", "insideH"]) {
                    border = if b.on() && b.attr("val") != Some("nil") { b.num("sz").unwrap_or(4.0) / 8.0 } else { 0.0 };
                }
            }
        }
        let grid: Vec<f32> = tbl
            .child("tblGrid")
            .map(|g| g.children.iter().filter(|c| c.name == "gridCol").map(|c| c.tw("w").unwrap_or(0.0)).collect())
            .unwrap_or_default();
        let mut trs = Vec::new();
        collect(tbl, "tr", &mut trs);
        let mut rows = Vec::new();
        for tr in trs {
            let trpr = tr.child("trPr");
            if trpr.is_some_and(|p| p.child("del").is_some()) {
                continue;
            }
            let height = trpr.and_then(|p| p.child("trHeight"));
            let flag = |n: &str| trpr.and_then(|p| p.child(n)).is_some_and(Node::on);
            let mut column = trpr.and_then(|p| p.child("gridBefore")).and_then(|n| n.num("val")).unwrap_or(0.0) as usize;
            let mut tcs = Vec::new();
            collect(tr, "tc", &mut tcs);
            let count = tcs.len().max(1);
            let mut cells = Vec::new();
            let mut first = None;
            for tc in tcs {
                let tcpr = tc.child("tcPr");
                let span = tcpr.and_then(|p| p.child("gridSpan")).and_then(|n| n.num("val")).unwrap_or(1.0) as usize;
                let from_grid: f32 = grid.iter().skip(column).take(span).sum();
                let own = tcpr.and_then(|p| p.child("tcW")).filter(|w| w.attr("type") == Some("dxa")).and_then(|w| w.tw("w"));
                let w = if from_grid > 0.0 { from_grid } else { own.unwrap_or(width / count as f32) };
                let merge = tcpr.and_then(|p| p.child("vMerge")).map(|v| v.attr("val") == Some("restart"));
                let inner = (w - margin[0] - margin[1]).max(5.0);
                let mut blocks = Vec::new();
                self.blocks(tc, inner, Some(&style), &mut blocks);
                let lines = flatten(blocks);
                first = first.or_else(|| lines.first().map(|l| l.para));
                cells.push(Cell { lines, merge, column });
                column += span.max(1);
            }
            rows.push(Row {
                cells,
                min: height.and_then(|h| h.tw("val")).unwrap_or(0.0),
                exact: height.is_some_and(|h| h.attr("hRule") == Some("exact")),
                cant_split: flag("cantSplit"),
                header: flag("tblHeader"),
                // có khoảng cách ô thì mỗi ô vẽ viền riêng cả trên lẫn dưới
                pad: margin[2] + margin[3] + if cell_spacing > 0.0 { 2.0 * (cell_spacing + border) } else { border },
                first: first.unwrap_or(tr.start),
            });
        }
        spread_merged(&mut rows);
        rows
    }
}

fn num_ref(numpr: &Node) -> (Option<String>, String) {
    let val = |n| numpr.child(n).and_then(|c| c.attr("val")).map(str::to_string);
    (val("numId"), val("ilvl").unwrap_or_else(|| "0".into()))
}

/// Con trực tiếp tên `name`, đi xuyên sdt/customXml.
fn collect<'a>(node: &'a Node, name: &str, out: &mut Vec<&'a Node>) {
    for c in &node.children {
        if c.name == name {
            out.push(c);
        } else if matches!(c.name.as_str(), "sdt" | "sdtContent" | "customXml" | "ins") {
            collect(c, name, out);
        }
    }
}

/// Khối trong ô -> danh sách dòng (khoảng cách đoạn cộng vào dòng đầu/cuối).
fn flatten(blocks: Vec<Block>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut prev: Option<(f32, String, bool)> = None;
    for block in blocks {
        match block {
            Block::Para(mut p) => {
                let gap = match &prev {
                    Some((after, style, contextual)) => spacing_gap(*after, p.before, *contextual && p.contextual && *style == p.style),
                    None => p.before,
                };
                if let Some(first) = p.lines.first_mut() {
                    first.h += gap;
                }
                prev = Some((p.after, p.style.clone(), p.contextual));
                out.append(&mut p.lines);
            }
            Block::Table(rows) => {
                // ponytail: bảng lồng coi mỗi dòng là 1 khối không tách
                for r in rows {
                    out.push(Line { h: r.height(), para: r.first, brk: false });
                }
                prev = None;
            }
        }
    }
    if let (Some((after, ..)), Some(last)) = (prev, out.last_mut()) {
        last.h += after;
    }
    out
}

/// Khoảng cách giữa 2 đoạn liền nhau.
fn spacing_gap(after: f32, before: f32, contextual_same: bool) -> f32 {
    if contextual_same {
        0.0
    } else {
        after.max(before)
    }
}

fn total(lines: &[Line]) -> f32 {
    lines.iter().map(|l| l.h).sum()
}

impl Row {
    fn height(&self) -> f32 {
        let content = self.cells.iter().filter(|c| c.merge.is_none()).map(|c| total(&c.lines)).fold(0.0, f32::max);
        if self.exact {
            self.min
        } else {
            (content + self.pad).max(self.min)
        }
    }
}

/// Nội dung ô gộp dọc trải trên các dòng nó chiếm; thiếu thì dòng cuối cao thêm.
fn spread_merged(rows: &mut [Row]) {
    for r in 0..rows.len() {
        for c in 0..rows[r].cells.len() {
            if rows[r].cells[c].merge != Some(true) {
                continue;
            }
            let column = rows[r].cells[c].column;
            let mut end = r + 1;
            while end < rows.len() && rows[end].cells.iter().any(|x| x.column == column && x.merge == Some(false)) {
                end += 1;
            }
            let have: f32 = rows[r..end].iter().map(Row::height).sum();
            let need = total(&rows[r].cells[c].lines) + rows[r].pad;
            if need > have {
                let last = &mut rows[end - 1];
                let h = last.height();
                last.min = h + need - have;
            }
        }
    }
}

enum Item {
    /// bề ngang, chiều cao dòng, là khoảng trắng
    Char(f32, f32, bool),
    Tab(f32),
    Image(f32, f32),
    /// true = ngắt trang
    Break(bool),
}

// --------------------------------------------------------------- Flow ----

pub struct PageBreak {
    /// byte của paragraph đầu tiên (hoặc đoạn bị cắt) trên trang mới
    pub para: usize,
    pub page: u32,
    /// do ngắt trang/section chủ động
    pub explicit: bool,
}

#[derive(Default)]
struct Flow {
    page: u32,
    y: f32,
    height: f32,
    breaks: Vec<PageBreak>,
    /// khoảng cách sau của đoạn trước: (after, style, contextual)
    prev: Option<(f32, String, bool)>,
    /// ngắt chủ động chờ khối tiếp theo
    pending: bool,
}

impl Flow {
    fn new_page(&mut self, para: usize, explicit: bool) {
        self.page += 1;
        self.y = 0.0;
        self.prev = None;
        self.breaks.push(PageBreak { para, page: self.page, explicit });
    }

    fn paragraph(&mut self, p: &Para, follow: f32) {
        let Some(first) = p.lines.first().map(|l| l.para) else { return };
        let explicit = std::mem::take(&mut self.pending) || p.break_before;
        if explicit && (self.y > 0.0 || self.page > 1 || p.break_before) && self.y > 0.0 {
            self.new_page(first, true);
        }
        let gap = match &self.prev {
            Some((after, style, c)) => spacing_gap(*after, p.before, *c && p.contextual && *style == p.style) ,
            // đầu trang: bỏ khoảng cách trước, trừ khi ngắt chủ động
            None if self.page == 1 || explicit => p.before,
            None => 0.0,
        };
        let all = total(&p.lines);
        // keepNext: cần chỗ cho cả đoạn này lẫn phần đầu của khối sau
        if p.keep_next && self.y > 0.0 {
            let need = gap + all + follow;
            if self.y + need > self.height && need <= self.height {
                self.new_page(first, false);
            }
        }
        if self.y > 0.0 {
            self.y += gap;
        } else if self.prev.is_none() {
            self.y += if self.page == 1 || explicit { p.before } else { 0.0 };
        }
        let mut rest = &p.lines[..];
        while !rest.is_empty() {
            // đoạn tới ngắt trang chủ động
            let segment = rest.iter().position(|l| l.brk).map_or(rest.len(), |i| i + 1);
            let seg = &rest[..segment];
            let mut fit = 0;
            let mut used = 0.0;
            while fit < seg.len() && self.y + used + seg[fit].h <= self.height + 0.5 {
                used += seg[fit].h;
                fit += 1;
            }
            if fit < seg.len() {
                if p.keep_lines && total(seg) <= self.height && self.y > 0.0 {
                    fit = 0;
                } else if p.widow {
                    if seg.len() - fit < 2 {
                        fit = seg.len().saturating_sub(2);
                    }
                    if fit < 2 {
                        fit = 0;
                    }
                }
                if fit == 0 && self.y <= 0.5 {
                    // cao hơn cả trang: cứ đặt
                    fit = 1;
                    while fit < seg.len() && total(&seg[..=fit]) <= self.height {
                        fit += 1;
                    }
                } else {
                    self.y += total(&seg[..fit]);
                    let para = seg[fit].para;
                    self.new_page(para, false);
                    rest = &rest[fit..];
                    continue;
                }
            }
            self.y += total(&seg[..fit]);
            let broke = fit == segment && seg[fit - 1].brk;
            rest = &rest[fit..];
            if broke {
                if rest.is_empty() {
                    self.pending = true;
                } else {
                    self.new_page(rest[0].para, true);
                }
            } else if !rest.is_empty() {
                self.new_page(rest[0].para, false);
            }
        }
        self.prev = Some((p.after, p.style.clone(), p.contextual));
    }

    fn table(&mut self, rows: &[Row]) {
        let Some(first) = rows.first() else { return };
        if std::mem::take(&mut self.pending) && self.y > 0.0 {
            self.new_page(first.first, true);
        }
        if let Some((after, ..)) = self.prev.take() {
            self.y += after;
        }
        let header: f32 = rows.iter().take_while(|r| r.header).map(Row::height).sum();
        let headers = rows.iter().take_while(|r| r.header).count();
        for (n, row) in rows.iter().enumerate() {
            let h = row.height();
            if self.y + h <= self.height + 0.5 {
                self.y += h;
                continue;
            }
            let repeat = if n >= headers { header } else { 0.0 };
            // ô gộp dọc không tách theo dòng chữ
            if row.cant_split || row.exact || row.header {
                if self.y > repeat + 0.5 {
                    self.new_page(row.first, false);
                    self.y = repeat;
                }
                self.y += h;
                continue;
            }
            let mut left: Vec<&[Line]> = row.cells.iter().filter(|c| c.merge.is_none()).map(|c| &c.lines[..]).collect();
            let mut min = row.min;
            loop {
                let avail = self.height - self.y - row.pad;
                let rest = left.iter().map(|l| total(l)).fold(0.0, f32::max);
                if rest.max(min - row.pad) <= avail + 0.5 {
                    self.y += rest.max(min - row.pad) + row.pad;
                    break;
                }
                let fits: Vec<usize> = left
                    .iter()
                    .map(|l| {
                        let mut used = 0.0;
                        l.iter().take_while(|x| {
                            used += x.h;
                            used <= avail + 0.5
                        }).count()
                    })
                    .collect();
                let can = left.iter().zip(&fits).all(|(l, &f)| l.is_empty() || f > 0) && fits.iter().any(|&f| f > 0);
                let at_top = self.y <= repeat + 0.5;
                if can {
                    for (l, f) in left.iter_mut().zip(&fits) {
                        *l = &l[*f..];
                    }
                    min = (min - avail).max(0.0);
                } else if at_top {
                    self.y += rest + row.pad;
                    break;
                }
                let next = left.iter().find_map(|l| l.first().map(|x| x.para));
                let Some(para) = (if can { next } else { Some(row.first) }) else {
                    self.y = self.height;
                    break;
                };
                self.new_page(para, false);
                self.y = repeat;
            }
        }
    }
}

/// Chiều cao tối thiểu phải đi cùng đoạn keepNext đứng trước.
fn follow_height(blocks: &[Block]) -> f32 {
    let mut sum = 0.0;
    for b in blocks {
        match b {
            Block::Para(p) if p.keep_next => sum += p.before + total(&p.lines),
            Block::Para(p) => {
                let n = if p.widow { 2 } else { 1 };
                return sum + p.before + total(&p.lines[..n.min(p.lines.len())]);
            }
            Block::Table(rows) => return sum + rows.first().map_or(0.0, Row::height),
        }
    }
    sum
}

/// Dàn cả tài liệu. Trả về các điểm sang trang và danh sách font còn thiếu.
pub fn paginate(document_xml: &[u8], parts: &Parts) -> (Vec<PageBreak>, Vec<String>) {
    let root = dom(document_xml);
    let Some(body) = root.find("body") else { return Default::default() };
    let mut ctx = Ctx::new(parts);

    // chia section: sectPr trong pPr kết thúc 1 section, cái cuối nằm ở body
    let mut sections: Vec<(Vec<&Node>, Option<&Node>)> = Vec::new();
    let mut current = Vec::new();
    for child in &body.children {
        if child.name == "sectPr" {
            continue;
        }
        current.push(child);
        if let Some(s) = child.at(&["pPr", "sectPr"]) {
            sections.push((std::mem::take(&mut current), Some(s)));
        }
    }
    sections.push((current, body.child("sectPr")));

    let mut flow = Flow { page: 1, ..Flow::default() };
    let mut refs: HashMap<(&str, &str), String> = HashMap::new();
    for (index, (nodes, sect)) in sections.into_iter().enumerate() {
        let empty = Node::default();
        let sect = sect.unwrap_or(&empty);
        let size = sect.child("pgSz");
        let mar = sect.child("pgMar");
        let get = |n: Option<&Node>, a: &str, d: f32| n.and_then(|n| n.tw(a)).unwrap_or(d);
        let (pw, ph) = (get(size, "w", 612.0), get(size, "h", 792.0));
        let width = pw - get(mar, "left", 72.0) - get(mar, "right", 72.0) - get(mar, "gutter", 0.0);
        let (top, bottom) = (get(mar, "top", 72.0), get(mar, "bottom", 72.0));
        ctx.grid = sect
            .child("docGrid")
            .filter(|g| matches!(g.attr("type"), Some("lines" | "linesAndChars" | "snapToChars")))
            .and_then(|g| g.tw("linePitch"))
            .unwrap_or(0.0);
        // header/footer mặc định (kế thừa từ section trước) cao quá thì đẩy thân
        for r in sect.children.iter().filter(|c| c.name.ends_with("Reference")) {
            if r.attr("type") == Some("default") {
                if let Some(id) = r.attr("id") {
                    let kind = if r.name == "headerReference" { "header" } else { "footer" };
                    refs.insert((kind, "default"), id.to_string());
                }
            }
        }
        let mut part_height = |kind: &'static str| {
            let Some(xml) = refs.get(&(kind, "default")).and_then(|id| parts.headers.get(id)) else { return 0.0 };
            let root = dom(xml);
            let mut blocks = Vec::new();
            ctx.blocks(&root, width, None, &mut blocks);
            total(&flatten(blocks))
        };
        let header = part_height("header");
        let footer = part_height("footer");
        // lề âm = cố định, không đẩy
        let body_top = if top < 0.0 { -top } else { top.max(get(mar, "header", 36.0) + header) };
        let body_bottom = if bottom < 0.0 { -bottom } else { bottom.max(get(mar, "footer", 36.0) + footer) };
        let columns = sect.child("cols").and_then(|c| c.num("num")).unwrap_or(1.0).max(1.0);
        flow.height = (ph - body_top - body_bottom).max(50.0) * columns;
        let width = width / columns;

        let kind = sect.child("type").and_then(|t| t.attr("val")).unwrap_or("nextPage");
        if index > 0 && kind != "continuous" {
            flow.pending = true;
        }
        let mut blocks = Vec::new();
        for n in nodes {
            match n.name.as_str() {
                "p" => blocks.push(Block::Para(ctx.paragraph(n, width, None))),
                "tbl" => blocks.push(Block::Table(ctx.table(n, width))),
                _ => ctx.blocks(n, width, None, &mut blocks),
            }
        }
        // trang lẻ/chẵn: chèn thêm trang trắng nếu cần
        let parity = match kind {
            "oddPage" => Some(1),
            "evenPage" => Some(0),
            _ => None,
        };
        if index > 0 && parity.is_some_and(|p| (flow.page + 1) % 2 != p) {
            flow.page += 1;
        }
        for (i, block) in blocks.iter().enumerate() {
            match block {
                Block::Para(p) => flow.paragraph(p, if p.keep_next { follow_height(&blocks[i + 1..]) } else { 0.0 }),
                Block::Table(rows) => flow.table(rows),
            }
        }
    }
    (flow.breaks, ctx.fonts.missing.into_iter().collect())
}
