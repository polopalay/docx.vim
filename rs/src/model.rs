//! Mô hình dữ liệu trong RAM cho 1 file DOCX, thiết kế hybrid: flatten mọi
//! paragraph (kể cả trong table cell, sdt, nested) thành list phẳng theo
//! thứ tự xuất hiện trong document.xml.
//!
//! Mỗi paragraph có `context` để render biết phải in prefix gì (├ cho cell,
//! không prefix cho top-level). Số dòng buffer = số paragraph + 1 dòng
//! separator/row cho mỗi table boundary -> luôn khớp với XML, save không
//! bao giờ báo line count mismatch.
//!
//! Minimal-diff save: paragraph chưa sửa copy nguyên byte gốc qua
//! byte_range; paragraph dirty mới re-emit XML.

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub text: String,
    pub style: RunStyle,
    /// True nếu run chứa <w:drawing> hoặc <w:pict> (image/shape inline).
    /// Run đó sẽ được render thành placeholder [IMAGE] để user thấy có
    /// ảnh; khi save không dirty thì copy nguyên byte gốc giữ ảnh.
    pub is_drawing: bool,
    /// Relationship ID của embedded media (image hoặc OLE object). Lấy từ
    /// attribute `r:embed` (cho image trong <a:blip>) hoặc `r:id` (cho
    /// <w:object>/<v:imagedata>). Map qua document.xml.rels để tìm file
    /// thực trong word/media/. None nếu run không có drawing.
    pub rel_id: Option<String>,
    /// Byte range của run trong original XML (chỉ set cho drawing run).
    /// Khi emit paragraph dirty, mình copy nguyên byte này thay vì tự
    /// tái tạo XML <w:drawing> phức tạp. None cho text run thông thường.
    pub byte_range: Option<(usize, usize)>,
    /// Tên file ảnh/object thực (vd "image1.png"), resolve từ rel_id qua
    /// document.xml.rels SAU KHI parse xong (parser không có quyền đọc
    /// zip rels). None nếu chưa resolve hoặc không phải drawing run.
    /// Dùng để render placeholder "[IMAGE: image1.png]" thay vì "[IMAGE]".
    pub media_name: Option<String>,
    /// XML <w:r>...<w:drawing>...</w:r> tự sinh cho ảnh MỚI chèn (qua lệnh
    /// insertimage). Khác với ảnh gốc dùng byte_range để copy từ
    /// original_xml, ảnh mới chưa có trong original_xml nên cần emit từ
    /// chuỗi này. emit_run ưu tiên byte_range trước, rồi tới drawing_xml.
    /// None cho run thường và ảnh gốc.
    pub drawing_xml: Option<String>,
    /// Chữ hiển thị của khối chỉ-đọc (textbox, công thức, đoạn đã xoá khi
    /// track changes). Các run này có is_drawing=true: giữ nguyên byte.
    pub label: Option<String>,
    /// Nằm trong <w:ins>/<w:moveTo>: chỉ tô màu khi hiển thị.
    pub inserted: bool,
    /// Đích của link bao quanh run: "#bookmark", "rid:rId5" hoặc URL.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunStyle {
    pub bold: bool,
    pub italic: bool,
    pub size_half_pt: Option<u32>,
    pub color_hex: Option<String>,
    /// Màu highlight (<w:highlight>) — value là tên màu chuẩn (yellow,
    /// green, ...) chứ không phải hex. None = không highlight.
    pub highlight: Option<String>,
    /// Tên font chữ (vd "Times New Roman", "Roboto", "Arial"). DOCX lưu
    /// trong <w:rFonts w:ascii="..." w:hAnsi="..."/>. Mình lấy ascii là
    /// chính (font cho ký tự latin), fallback hAnsi.
    pub font_name: Option<String>,
    /// <w:u w:val="..."> (single, double, wave...). None = không gạch chân.
    pub underline: Option<String>,
    pub strike: bool,
    /// <w:vertAlign>: "superscript" | "subscript".
    pub vert: Option<String>,
}

impl RunStyle {
    pub fn is_default(&self) -> bool {
        !self.bold
            && !self.italic
            && self.size_half_pt.is_none()
            && self.color_hex.is_none()
            && self.highlight.is_none()
            && self.font_name.is_none()
            && self.underline.is_none()
            && !self.strike
            && self.vert.is_none()
    }
}

/// Context structural của paragraph — render dùng để biết phải in prefix gì.
#[derive(Debug, Clone)]
pub enum ParaContext {
    Body,
    /// Paragraph nằm trong cell của table. `table_depth` để render prefix
    /// theo độ sâu nesting (hiện chưa dùng — dự trữ cho nested table sau).
    /// `is_first_in_row` true cho paragraph đầu tiên của row mới -> render
    /// thêm dòng separator phía trên (├──┤).
    /// `col_idx`/`row_idx`: 0-based vị trí cell trong table. `is_first_in_cell`
    /// true cho paragraph đầu tiên của 1 cell (paragraph thứ 2+ trong cùng
    /// cell render mà không có prefix col header).
    TableCell {
        /// Thứ tự bảng ngoài cùng: tách 2 bảng dính liền nhau.
        table_id: u32,
        /// Màu nền ô (hex).
        fill: Option<String>,
        #[allow(dead_code)]
        table_depth: u32,
        is_first_in_row: bool,
        is_last_in_row: bool,
        col_idx: u32,
        #[allow(dead_code)]
        row_idx: u32,
        is_first_in_cell: bool,
        /// Số cột lưới ô chiếm (gridSpan, cộng gridBefore ở ô đầu dòng).
        col_span: u32,
        /// Phần nối tiếp của ô gộp dọc (vMerge).
        v_continue: bool,
    },
    Sdt,
}

#[derive(Debug, Clone)]
pub struct Paragraph {
    pub id: String,
    pub runs: Vec<Run>,
    pub para_style: Option<String>,
    pub alignment: Option<String>,
    /// Indent của paragraph theo đơn vị TWIPS (1/20 point). DOCX lưu trong
    /// <w:ind w:left="720"/>. 720 twips = 0.5 inch = ~1 cấp indent.
    /// None = mặc định (0). Tăng/giảm qua :DocxIndent.
    pub indent_twips: Option<i32>,
    /// Numbering reference (numId) cho list paragraph. None = không phải
    /// list item. Khi user đổi prefix list, mình GIỮ NGUYÊN <w:numPr> gốc
    /// — Word sẽ tự dùng numbering.xml để render đúng prefix.
    pub num_id: Option<u32>,
    /// Indent level trong list (ilvl). 0 = level top (vd "1."), 1 = sub
    /// (vd "1.1"), 2 = sub-sub (vd "1.1.1"). Chỉ có ý nghĩa khi num_id
    /// is Some. Tăng Tab -> +1 (max 8 theo schema DOCX).
    pub num_ilvl: Option<u32>,
    pub byte_range: (usize, usize),
    pub dirty: bool,
    pub context: ParaContext,
}

#[derive(Debug, Default)]
pub struct Document {
    pub paragraphs: Vec<Paragraph>,
    /// Boundary của body — phần XML trước <w:body> mở và sau </w:body> đóng
    /// được giữ nguyên byte khi save.
    pub body_inner_range: (usize, usize),
    pub original_xml: Vec<u8>,
    /// rel_id -> target trong document.xml.rels (điền sau khi parse).
    pub rels: std::collections::HashMap<String, String>,
    /// id comment -> "tác giả: nội dung".
    pub comments: std::collections::HashMap<String, String>,
    /// Byte ranges của paragraph bị xóa qua save (text editing). Khi
    /// rebuild XML, mọi range trong đây sẽ bị SKIP (không copy byte gốc).
    /// Field này tạm thời, được set trong apply_buffer_to_document.
    pub deleted_ranges: Vec<(usize, usize, String)>,
    /// Paragraph mới user insert qua Insert mode (gõ Enter trong buffer
    /// thay vì dùng `o`). Mỗi entry: (anchor_paragraph_id, position, xml).
    /// position = "after" (mặc định) hoặc "before". rebuild_document_xml
    /// chèn xml NGAY TRƯỚC hoặc NGAY SAU paragraph có id anchor_paragraph_id.
    pub pending_inserts: Vec<(String, InsertPosition, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPosition {
    Before,
    After,
}

impl Paragraph {
    /// List item: numbering inline hoặc theo style "List*".
    pub fn is_list(&self) -> bool {
        // numId=0 là Word tắt đánh số cho đoạn này.
        self.num_id != Some(0)
            && (self.num_id.is_some()
                || self.num_ilvl.is_some()
                || self.para_style.as_deref().is_some_and(|s| s.starts_with("List")))
    }
}
