" ============================================================================
" GUARD & KHAI BÁO BIẾN GỐC
" ============================================================================
" Ngăn plugin load lại nhiều lần
if exists('g:loaded_docxPlugin')
    finish
endif
let g:loaded_docxPlugin = 1
" Xác định đường dẫn gốc của plugin. Hỗ trợ 2 cách bố trí:
"   (a) Chuẩn Vim plugin: docxPlugin.vim nằm ở <plugin>/plugin/docxPlugin.vim
"       -> s:plugin_root lùi 1 cấp ra <plugin>/, rs/ là sibling.
"   (b) Flat: docxPlugin.vim nằm thẳng trong <plugin>/, rs/ cùng cấp.
" Cách dò: thử cả 2 vị trí Cargo.toml, lấy cái tồn tại; nếu không có nào,
" mặc định theo (a) để báo lỗi rõ ràng cho user khi build.
let s:script_dir = fnamemodify(expand('<sfile>:p:h'), ':p:h')
let s:parent_dir = fnamemodify(s:script_dir, ':h')
if filereadable(s:parent_dir . '/rs/Cargo.toml')
    " Trường hợp (a): nằm trong plugin/<file>.vim
    let s:rs_root = s:parent_dir . '/rs'
elseif filereadable(s:script_dir . '/rs/Cargo.toml')
    " Trường hợp (b): flat layout
    let s:rs_root = s:script_dir . '/rs'
else
    " Không tìm thấy — vẫn set theo (a) để báo lỗi rõ khi user gõ :DocxBuild
    let s:rs_root = s:parent_dir . '/rs'
endif
" Xác định đường dẫn tới binary docx đã build (release)
if has('win32') || has('win64')
    let s:docx_bin = s:rs_root . '/target/release/docx.exe'
else
    let s:docx_bin = s:rs_root . '/target/release/docx'
endif
" ============================================================================
" INIT - AUTOCMD MỞ FILE / FILETYPE / OVERRIDE ZIP
" ============================================================================
" Khi mở *.docx -> gọi DocxOpen() thay vì để Vim mở binary
augroup DocxViewer
    autocmd!
    autocmd BufReadCmd *.docx call DocxOpen()
    " File .docx MỚI (chưa tồn tại trên disk): Vim fire BufNewFile thay vì
    " BufReadCmd. Tạo template DOCX trống rồi mở như bình thường.
    autocmd BufNewFile *.docx call DocxNew()
augroup END
" Đảm bảo DocxOpen() được ưu tiên hơn cơ chế zip.vim của Vim (docx = zip)
function! s:EnsureDocxOverridesZip() abort
    if exists('#zip#BufReadCmd#*.docx')
        autocmd! zip BufReadCmd *.docx
    endif
    if exists('#zip#BufWriteCmd#*.docx')
        autocmd! zip BufWriteCmd *.docx
    endif
endfunction
augroup DocxViewerInit
    autocmd!
    autocmd VimEnter,SourcePost * call s:EnsureDocxOverridesZip()
augroup END
" Tự động gán filetype=docx cho mọi file .docx
augroup DocxFiletype
    autocmd!
    autocmd BufRead,BufNewFile *.docx setfiletype docx
augroup END
" ----------------------------------------------------------------------------
" Đảm bảo binary docx đã build, nếu chưa thì build
" ----------------------------------------------------------------------------
function! s:EnsureBuilt() abort
    " Build lại cả khi source mới hơn binary (sau khi cập nhật plugin).
    let l:src = glob(s:rs_root . '/src/*.rs', 0, 1) + [s:rs_root . '/Cargo.toml']
    if filereadable(s:docx_bin)
                \ && getftime(s:docx_bin) >= max(map(l:src, 'getftime(v:val)'))
        return 1
    endif
    echo 'Building docx...'
    if executable('cargo') == 0
        echoerr 'cargo not found in PATH'
        return filereadable(s:docx_bin)
    endif
    let l:cmd =
                \ 'cargo build --release --manifest-path '
                \ . shellescape(s:rs_root . '/Cargo.toml')
    let l:out = systemlist(l:cmd)
    if v:shell_error
        echoerr join(l:out, "\n")
        return 0
    endif
    return filereadable(s:docx_bin)
endfunction
" ============================================================================
" HIGHLIGHT - tô màu theo style metadata từ binary
" ============================================================================
" ----------------------------------------------------------------------------
" DocxSetupHighlight(): setup syntax highlight cho buffer DOCX
" ----------------------------------------------------------------------------
function! DocxSetupHighlight()
    " Định nghĩa highlight group cho border bảng và link
    highlight DocxBorder guifg=#9ca0b0 ctermfg=245
    highlight DocxLink   guifg=#0000ff ctermfg=12 gui=underline cterm=underline
    highlight DocxHeading gui=bold cterm=bold
    highlight DocxBullet guifg=#0070C0 ctermfg=32
    highlight default DocxPage guifg=#7080a0 ctermfg=103
    " Giữ định nghĩa để tránh lỗi nếu code cũ còn tham chiếu.
    highlight default DocxHoverPopup  guibg=#2d2d3a guifg=#e0e0e0 ctermbg=237 ctermfg=255
    highlight default DocxHoverBorder guifg=#7080a0 ctermfg=103
    " :syntax là buffer-local (matchadd cũ dính theo window, lan sang buffer khác)
    call s:DocxSyntax()
    " --- Style thực từ DOCX + đường ngăn trang ---
    call s:DocxApplyCellStyles()
    call s:DocxApplyPageBreaks()
endfunction
function! s:DocxSyntax() abort
    syntax clear
    syntax match DocxBorder /[+|┌┐└┘├┤┬┴┼─│┊]\|-\+/
    syntax match DocxHeading /^#\+ .*$/
    syntax match DocxBullet /^• /
    syntax match DocxLink /\v%(https?|ftp):\/\/[[:alnum:]\/._~:?#[\]@!$&'()*+,;=%-]+/
endfunction
augroup DocxSyntaxGroup
    autocmd!
    autocmd Syntax docx call s:DocxSyntax()
augroup END
" ----------------------------------------------------------------------------
" Highlight theo toạ độ: extmark (Neovim) / text property (Vim), buffer-local
" và không làm redraw chậm khi có hàng chục nghìn vùng như matchaddpos().
" ----------------------------------------------------------------------------
if has('nvim')
    let s:ns = nvim_create_namespace('docx_vim')
endif
function! s:DocxClearMarks() abort
    if has('nvim')
        call nvim_buf_clear_namespace(0, s:ns, 0, -1)
    elseif has('textprop')
        call prop_clear(1, line('$'))
    endif
endfunction
function! s:DocxMark(group, line, col, len, ...) abort
    " đối số thêm = độ ưu tiên (nền ô thấp hơn style chữ)
    let l:priority = a:0 ? a:1 : 200
    if has('nvim')
        call nvim_buf_set_extmark(0, s:ns, a:line - 1, a:col - 1,
                    \ {'end_col': a:col - 1 + a:len, 'hl_group': a:group, 'priority': l:priority})
    elseif has('textprop')
        if empty(prop_type_get(a:group))
            call prop_type_add(a:group, {'highlight': a:group, 'priority': l:priority})
        endif
        call prop_add(a:line, a:col, {'type': a:group, 'length': a:len})
    endif
endfunction
" Màu nền ô bảng; chữ đen/trắng theo độ sáng của nền.
function! s:DocxApplyShades() abort
    for l:item in get(b:, 'docx_shades', [])
        let [l:line, l:cs, l:ce] = [str2nr(l:item[0]), str2nr(l:item[1]), str2nr(l:item[2])]
        let l:hex = l:item[3]
        let l:text = getline(l:line)
        let l:from = byteidxcomp(l:text, l:cs - 1)
        let l:to = byteidxcomp(l:text, l:ce)
        if l:line > line('$') || l:from < 0 || l:to <= l:from
            continue
        endif
        let l:light = str2nr(l:hex[0:1], 16) * 3 + str2nr(l:hex[2:3], 16) * 6 + str2nr(l:hex[4:5], 16)
        let l:fg = l:light > 1280 ? '000000' : 'FFFFFF'
        let l:group = 'DocxShade_' . l:hex
        execute printf('highlight %s guibg=#%s guifg=#%s ctermbg=%d ctermfg=%d', l:group, l:hex, l:fg,
                    \ s:DocxHexToCterm(l:hex), s:DocxHexToCterm(l:fg))
        call s:DocxMark(l:group, l:line, l:from + 1, l:to - l:from, 100)
    endfor
endfunction
" ----------------------------------------------------------------------------
" Đường ngăn trang: dòng ảo phía trên dòng mở đầu trang, KHÔNG nằm trong
" buffer nên không ảnh hưởng khi lưu. "~" = ngắt trang ước lượng.
" ----------------------------------------------------------------------------
function! s:DocxApplyPageBreaks() abort
    " cuối mỗi section: dòng ảo phía dưới
    for l:note in get(b:, 'docx_notes', [])
        let l:line = str2nr(l:note[0])
        if l:note[1] !=# 'section' || l:line > line('$')
            continue
        endif
        let l:text = '── § ' . l:note[2] . ' ──'
        if has('nvim')
            call nvim_buf_set_extmark(0, s:ns, l:line - 1, 0, {'virt_lines': [[[l:text, 'DocxPage']]]})
        elseif has('patch-9.0.0438')
            if empty(prop_type_get('DocxPage'))
                call prop_type_add('DocxPage', {'highlight': 'DocxPage'})
            endif
            call prop_add(l:line, 0, {'type': 'DocxPage', 'text': l:text, 'text_align': 'below'})
        endif
    endfor
    for [l:line, l:page, l:estimated] in get(b:, 'docx_page_breaks', [])
        if l:line > line('$')
            continue
        endif
        let l:bar = repeat(l:estimated ? '┄' : '═', 34)
        let l:text = l:bar . ' Page ' . (l:estimated ? '~' : '') . l:page . ' ' . l:bar
        if has('nvim')
            call nvim_buf_set_extmark(0, s:ns, l:line - 1, 0,
                        \ {'virt_lines': [[[l:text, 'DocxPage']]], 'virt_lines_above': v:true})
        elseif has('patch-9.0.0438')
            if empty(prop_type_get('DocxPage'))
                call prop_type_add('DocxPage', {'highlight': 'DocxPage'})
            endif
            call prop_add(l:line, 0, {'type': 'DocxPage', 'text': l:text, 'text_align': 'above'})
        endif
    endfor
endfunction
" ----------------------------------------------------------------------------
" s:DocxHighlightGroupName(): sinh tên highlight group duy nhất, ổn định
" theo tổ hợp (bold, italic, size_pt, color_hex).
" ----------------------------------------------------------------------------
function! s:DocxHighlightGroupName(bold, italic, size_pt, color_hex, hl, flags) abort
    let l:flags = substitute(substitute(a:flags, '\^', 'P', ''), '-', '', '')
    let l:key = a:bold . a:italic . '_' . a:size_pt . '_' . a:color_hex . '_' . a:hl . '_' . l:flags
    let l:key = substitute(l:key, '[^A-Za-z0-9_]', '_', 'g')
    return 'DocxRunStyle_' . l:key
endfunction
" ----------------------------------------------------------------------------
" Bộ màu Word highlight chuẩn -> hex RGB cho `guibg`. Dùng để vẽ background
" trong Vim cho run có <w:highlight>.
" ----------------------------------------------------------------------------
let s:docx_highlight_hex = {
            \ 'yellow':      'FFFF00',
            \ 'green':       '00FF00',
            \ 'cyan':        '00FFFF',
            \ 'magenta':     'FF00FF',
            \ 'blue':        '0000FF',
            \ 'red':         'FF0000',
            \ 'darkBlue':    '000080',
            \ 'darkCyan':    '008080',
            \ 'darkGreen':   '008000',
            \ 'darkMagenta': '800080',
            \ 'darkRed':     '800000',
            \ 'darkYellow':  '808000',
            \ 'darkGray':    '808080',
            \ 'lightGray':   'C0C0C0',
            \ 'black':       '000000',
            \ 'white':       'FFFFFF',
            \ }
function! s:DocxDefineHighlight(group, bold, italic, color_hex, hl, flags) abort
    let l:attrs = []
    if a:bold
        call add(l:attrs, 'bold')
    endif
    if a:italic
        call add(l:attrs, 'italic')
    endif
    " chỉ số trên/dưới terminal không vẽ được: xem trên statusline
    if a:flags =~# 'u'
        call add(l:attrs, 'underline')
    endif
    if a:flags =~# 's'
        call add(l:attrs, 'strikethrough')
    endif
    let l:gui_attr = empty(l:attrs) ? 'NONE' : join(l:attrs, ',')
    " term=, cterm=, gui= cùng giá trị để cover mọi loại terminal (tty,
    " xterm-256, gVim, Neovim GUI). Một số terminal chỉ honor term= cho
    " bold, không read cterm=.
    let l:cmd = 'highlight ' . a:group
                \ . ' term=' . l:gui_attr
                \ . ' cterm=' . l:gui_attr
                \ . ' gui=' . l:gui_attr
    if a:color_hex !=# '-'
        let l:cmd .= ' guifg=#' . a:color_hex
        let l:cmd .= ' ctermfg=' . s:DocxHexToCterm(a:color_hex)
    endif
    if a:hl !=# '-'
        let l:bg_hex = get(s:docx_highlight_hex, a:hl, '')
        if !empty(l:bg_hex)
            let l:cmd .= ' guibg=#' . l:bg_hex
            let l:cmd .= ' ctermbg=' . s:DocxHexToCterm(l:bg_hex)
        endif
    endif
    execute l:cmd
endfunction
" ----------------------------------------------------------------------------
" s:DocxHexToCterm(): quy đổi gần đúng "RRGGBB" -> mã màu xterm-256 cho
" terminal không hỗ trợ guifg trực tiếp.
" ----------------------------------------------------------------------------
function! s:DocxHexToCterm(hex) abort
    let l:r = str2nr(a:hex[0:1], 16)
    let l:g = str2nr(a:hex[2:3], 16)
    let l:b = str2nr(a:hex[4:5], 16)
    let l:r6 = (l:r * 5 + 127) / 255
    let l:g6 = (l:g * 5 + 127) / 255
    let l:b6 = (l:b * 5 + 127) / 255
    return 16 + (36 * l:r6) + (6 * l:g6) + l:b6
endfunction
" Cache các highlight group đã định nghĩa trong session, tránh gọi lại
" :highlight nhiều lần không cần thiết cho cùng 1 tổ hợp style.
let s:docx_hl_defined = {}
" ----------------------------------------------------------------------------
" s:DocxApplyCellStyles(): đọc b:docx_style_meta, tạo highlight group tương
" ứng và gọi matchaddpos() để tô đúng vùng buffer.
"
" b:docx_style_meta = list of [line, char_start, char_end, bold, italic,
" size_pt, color_hex]. char_start/char_end là 1-based char index (giống
" Excel plugin), cần convert qua byteidx() trước khi gọi matchaddpos().
" ----------------------------------------------------------------------------
function! s:DocxApplyCellStyles() abort
    call s:DocxClearMarks()
    call s:DocxApplyShades()
    if !exists('b:docx_style_meta') || empty(b:docx_style_meta)
        return
    endif
    for l:item in b:docx_style_meta
        let [l:line, l:char_start, l:char_end, l:bold, l:italic, l:size_pt, l:color_hex, l:font, l:hl, l:flags] = l:item
        if l:line < 1 || l:line > line('$')
            continue
        endif
        let l:text = getline(l:line)
        let l:byte_start = byteidxcomp(l:text, l:char_start - 1)
        let l:byte_end = byteidxcomp(l:text, l:char_end)
        if l:byte_start < 0 || l:byte_end < 0
            continue
        endif
        let l:byte_len = l:byte_end - l:byte_start
        if l:byte_len <= 0
            continue
        endif
        let l:group = s:DocxHighlightGroupName(l:bold, l:italic, l:size_pt, l:color_hex, l:hl, l:flags)
        if !get(s:docx_hl_defined, l:group, 0)
            call s:DocxDefineHighlight(l:group, l:bold, l:italic, l:color_hex, l:hl, l:flags)
            let s:docx_hl_defined[l:group] = 1
        endif
        call s:DocxMark(l:group, l:line, l:byte_start + 1, l:byte_len)
    endfor
endfunction
" ============================================================================
" PARAGRAPH LOOKUP - tìm paragraph_id theo cursor / visual selection
" ============================================================================
" ----------------------------------------------------------------------------
" s:DocxParaIdAtLine(line): trả về paragraph_id (vd "P3") của line, hoặc ''
" nếu line không phải dòng paragraph (dòng border bảng, dòng ngoài table).
"
" b:docx_para_map = list of [line, para_id]. DOCX dùng 1 paragraph = 1 line
" buffer (đơn vị duy nhất), nên không cần check char range như cell map.
" ----------------------------------------------------------------------------
function! s:DocxParaIdAtLine(line) abort
    " Dòng border/marker không có entry -> paragraph gần nhất phía trên.
    let l:map = get(b:, 'docx_para_by_line', {})
    let l:line = a:line
    while l:line > 0
        if has_key(l:map, l:line)
            return l:map[l:line]
        endif
        let l:line -= 1
    endwhile
    return ''
endfunction
" ----------------------------------------------------------------------------
" s:DocxParaIdAtCursor(): trả về paragraph_id tại dòng cursor hiện tại.
" ----------------------------------------------------------------------------
function! s:DocxParaIdAtCursor() abort
    return s:DocxParaIdAtLine(line('.'))
endfunction
" ----------------------------------------------------------------------------
" s:DocxParaIdsInRange(line1, line2): trả về list paragraph_id (không trùng)
" cho mọi line trong [line1, line2]. Bỏ qua các dòng không có paragraph
" (border của table).
" ----------------------------------------------------------------------------
function! s:DocxParaIdsInRange(line1, line2) abort
    let l:ids = []
    let l:seen = {}
    if !exists('b:docx_para_map')
        return l:ids
    endif
    for l:item in b:docx_para_map
        let [l:line, l:pid] = l:item
        if l:line < a:line1 || l:line > a:line2
            continue
        endif
        if !has_key(l:seen, l:pid)
            let l:seen[l:pid] = 1
            call add(l:ids, l:pid)
        endif
    endfor
    return l:ids
endfunction
" ----------------------------------------------------------------------------
" s:DocxResolveTargetParas(line1, line2): trả về danh sách paragraph_id cần
" áp style. Tương tự s:ExcelResolveTargetCells trong excelPlugin.vim:
"   - Nếu line1 != line2: explicit range -> dùng range đó.
"   - Nếu line1 == line2 nhưng marks '<'/'>' định nghĩa 1 vùng VÀ cursor
"     vẫn nằm trong vùng đó (Visual mode mới vừa Esc): dùng marks.
"   - Còn lại: Normal mode tại cursor -> 1 paragraph.
" ----------------------------------------------------------------------------
function! s:DocxResolveTargetParas(line1, line2) abort
    " Explicit range: ưu tiên hơn marks (vd :5,10DocxBold).
    if a:line1 != a:line2
        let l:ids = s:DocxParaIdsInRange(a:line1, a:line2)
        if empty(l:ids)
            echoerr 'Selection does not cover any paragraph'
            return []
        endif
        return l:ids
    endif

    " line1 == line2: có thể Visual mode mà '<,'> bị mất khi gõ command, hoặc
    " thật sự Normal mode. Check marks:
    let l:lt_line = line("'<")
    let l:gt_line = line("'>")
    let l:has_marks = l:lt_line > 0 && l:gt_line > 0
    let l:marks_define_range = l:has_marks
                \ && (l:lt_line != l:gt_line || virtcol("'<") != virtcol("'>"))
    let l:marks_relevant = l:marks_define_range
                \ && l:lt_line <= a:line1 && a:line1 <= l:gt_line

    if l:marks_relevant
        let l:ids = s:DocxParaIdsInRange(l:lt_line, l:gt_line)
        if empty(l:ids)
            echoerr 'Selection does not cover any paragraph'
            return []
        endif
        return l:ids
    endif

    " Normal mode: cursor tại 1 paragraph.
    let l:pid = s:DocxParaIdAtCursor()
    if empty(l:pid)
        echoerr 'Cursor is not on a paragraph (border line or outside content?)'
        return []
    endif
    return [l:pid]
endfunction
" ============================================================================
" METADATA PARSING - tách @@STYLE@@ / @@PARAMAP@@ khỏi output binary
" ============================================================================
" ----------------------------------------------------------------------------
" s:DocxParseMeta(): tách khối @@STYLE@@...@@END@@ và @@PARAMAP@@...
" @@PARAMAPEND@@ khỏi output thô của binary docx.
" Trả về [content_lines, style_list, paramap_list].
" ----------------------------------------------------------------------------
function! s:DocxParseMeta(output) abort
    let l:marker_idx = index(a:output, '@@STYLE@@')
    if l:marker_idx == -1
        return [a:output, [], [], []]
    endif
    let l:content_lines = a:output[0 : l:marker_idx - 1]
    let l:after_marker = a:output[l:marker_idx + 1 :]
    let l:end_idx_rel = index(l:after_marker, '@@END@@')
    if l:end_idx_rel == -1
        let l:style_lines = l:after_marker
        let l:after_style_end = []
    else
        let l:style_lines = l:after_marker[0 : l:end_idx_rel - 1]
        let l:after_style_end = l:after_marker[l:end_idx_rel + 1 :]
    endif

    let l:styles = []
    for l:raw in l:style_lines
        if empty(l:raw)
            continue
        endif
        let l:parts = split(l:raw, "\t")
        " Format mới (9 trường): line, cs, ce, bold, italic, size_pt, color,
        " font, highlight. Hỗ trợ backward compat 7/8 trường.
        let l:flags = len(l:parts) == 10 ? remove(l:parts, 9) : '-'
        if len(l:parts) == 7
            let l:font = '-'
            let l:hl = '-'
        elseif len(l:parts) == 8
            let l:font = l:parts[7]
            let l:hl = '-'
        elseif len(l:parts) == 9
            let l:font = l:parts[7]
            let l:hl = l:parts[8]
        else
            continue
        endif
        let l:size_pt = l:parts[5] ==# '-' ? '-' : l:parts[5]
        call add(l:styles, [
                \ str2nr(l:parts[0]),
                \ str2nr(l:parts[1]),
                \ str2nr(l:parts[2]),
                \ str2nr(l:parts[3]),
                \ str2nr(l:parts[4]),
                \ l:size_pt,
                \ l:parts[6],
                \ l:font,
                \ l:hl,
                \ l:flags,
                \ ])
    endfor

    " --- Parse khối @@PARAMAP@@ ---
    let l:paramap = []
    let l:listinfo = []
    let l:pm_idx = index(l:after_style_end, '@@PARAMAP@@')
    if l:pm_idx != -1
        let l:after_pm = l:after_style_end[l:pm_idx + 1 :]
        let l:pm_end_rel = index(l:after_pm, '@@PARAMAPEND@@')
        let l:pm_lines = l:pm_end_rel == -1
                    \ ? l:after_pm
                    \ : l:after_pm[0 : l:pm_end_rel - 1]
        for l:raw in l:pm_lines
            if empty(l:raw)
                continue
            endif
            let l:parts = split(l:raw, "\t")
            if len(l:parts) != 2
                continue
            endif
            call add(l:paramap, [str2nr(l:parts[0]), l:parts[1]])
        endfor

        " Parse @@LISTINFO@@ (xuất hiện sau @@PARAMAPEND@@).
        let l:after_pm_end = l:pm_end_rel == -1
                    \ ? []
                    \ : l:after_pm[l:pm_end_rel + 1 :]
        let l:li_idx = index(l:after_pm_end, '@@LISTINFO@@')
        if l:li_idx != -1
            let l:after_li = l:after_pm_end[l:li_idx + 1 :]
            let l:li_end_rel = index(l:after_li, '@@LISTINFOEND@@')
            let l:li_lines = l:li_end_rel == -1
                        \ ? l:after_li
                        \ : l:after_li[0 : l:li_end_rel - 1]
            for l:raw in l:li_lines
                if empty(l:raw)
                    continue
                endif
                let l:parts = split(l:raw, "\t")
                if len(l:parts) != 2
                    continue
                endif
                call add(l:listinfo, [str2nr(l:parts[0]), str2nr(l:parts[1])])
            endfor
        endif

        " @@CELLMAP@@ block: parse được nhưng Vim chưa dùng (save logic
        " xử lý bên Rust). Skip để không gây lỗi.
    endif

    " Bỏ dòng trống cuối content (Rust println! thêm 1 trailing newline)
    while !empty(l:content_lines) && l:content_lines[-1] ==# ''
        call remove(l:content_lines, -1)
    endwhile
    return [l:content_lines, l:styles, l:paramap, l:listinfo]
endfunction
" Khối @@PAGEBREAK@@: [line, số trang, ước lượng?]
function! s:DocxParsePageBreaks(output) abort
    let l:a = index(a:output, '@@PAGEBREAK@@')
    let l:b = index(a:output, '@@PAGEBREAKEND@@')
    if l:a == -1 || l:b <= l:a + 1
        return []
    endif
    return map(a:output[l:a + 1 : l:b - 1], 'map(split(v:val, "\t"), "str2nr(v:val)")')
endfunction
" Khối @@LINKS@@: {dòng: [[cột đầu, cột cuối, đích], ...]}; đích là số dòng hoặc URL
function! s:DocxParseLinks(output) abort
    let l:links = {}
    let l:a = index(a:output, '@@LINKS@@')
    let l:b = index(a:output, '@@LINKSEND@@')
    if l:a == -1 || l:b <= l:a + 1
        return l:links
    endif
    for l:raw in a:output[l:a + 1 : l:b - 1]
        let [l:line, l:cs, l:ce, l:target] = split(l:raw, "\t")
        if !has_key(l:links, l:line)
            let l:links[l:line] = []
        endif
        call add(l:links[l:line], [str2nr(l:cs), str2nr(l:ce),
                    \ l:target =~# '^\d\+$' ? str2nr(l:target) : l:target])
    endfor
    return l:links
endfunction
" Các dòng giữa @@NAME@@ và @@NAMEEND@@, tách theo tab.
function! s:DocxBlock(output, name) abort
    let l:a = index(a:output, '@@' . a:name . '@@')
    let l:b = index(a:output, '@@' . a:name . 'END@@')
    if l:a == -1 || l:b <= l:a + 1
        return []
    endif
    return map(a:output[l:a + 1 : l:b - 1], 'split(v:val, "\t")')
endfunction
" Nội dung dòng nguồn/đích lúc nạp: để tìm lại sau khi thêm/xoá dòng chưa lưu.
function! s:DocxRememberLinks() abort
    let b:docx_link_tick = b:changedtick
    let b:docx_link_text = {}
    for [l:line, l:links] in items(b:docx_links)
        for l:n in [str2nr(l:line)] + filter(map(copy(l:links), 'v:val[2]'), 'type(v:val) == v:t_number')
            let b:docx_link_text[l:n] = getline(l:n)
        endfor
    endfor
endfunction
" Dòng hiện có nội dung `text`, gần vị trí cũ nhất; 0 nếu không còn.
function! s:DocxFindLine(text, near) abort
    let l:hits = filter(range(1, line('$')), {_, n -> getline(n) ==# a:text})
    call sort(l:hits, {a, b -> abs(a - a:near) - abs(b - a:near)})
    return get(l:hits, 0, 0)
endfunction
" Link tại con trỏ: số dòng đích, URL, hoặc ''. Không đứng trên link thì lấy
" link nội bộ đầu tiên của dòng (mục lục); URL chỉ lấy khi đứng đúng trên nó,
" trừ khi gọi với đối số 1 (gx).
function! DocxLinkAtCursor(...) abort
    let l:source = line('.')
    if b:changedtick != get(b:, 'docx_link_tick', b:changedtick)
        let l:same = filter(keys(get(b:, 'docx_links', {})),
                    \ {_, n -> get(b:docx_link_text, n, '') ==# getline('.')})
        call sort(l:same, {a, b -> abs(a - l:source) - abs(b - l:source)})
        let l:source = get(l:same, 0, 0)
    endif
    let l:links = get(get(b:, 'docx_links', {}), l:source, [])
    if empty(l:links)
        return ''
    endif
    let l:col = strchars(strpart(getline('.'), 0, col('.') - 1)) + 1
    let l:here = filter(copy(l:links), 'v:val[0] <= l:col && l:col <= v:val[1]')
    if empty(l:here)
        let l:any = a:0 ? a:1 : 0
        let l:here = filter(copy(l:links), {_, v -> l:any || type(v[2]) == v:t_number})
    endif
    return empty(l:here) ? '' : l:here[0][2]
endfunction
" URL do tài liệu cung cấp: chỉ http/https/mailto và phải xác nhận.
function! s:DocxOpenUrl(url) abort
    if a:url !~? '^\%(https\?://\|mailto:\)[^[:space:]"]*$'
        echo 'Refused to open: ' . a:url
    elseif confirm('Open ' . a:url . ' ?', "&Yes\n&No", 2) == 1
        call system(s:DocxSystemOpenCmd() . ' ' . shellescape(a:url))
    endif
endfunction
" Nhảy theo link nội bộ (mục lục, tham chiếu chéo) ở con trỏ. Trong bảng ưu
" tiên ô đang đứng, không thì link đầu tiên của dòng. Ctrl-O quay lại.
" Trả về 0 nếu dòng không có link.
function! DocxFollowLink(...) abort
    let l:target = DocxLinkAtCursor(a:0 && a:1)
    if type(l:target) == v:t_string
        if empty(l:target)
            return 0
        endif
        call s:DocxOpenUrl(l:target)
        return 1
    endif
    if b:changedtick != get(b:, 'docx_link_tick', b:changedtick)
        let l:target = s:DocxFindLine(get(b:docx_link_text, l:target, ''), l:target)
        if l:target == 0
            echo 'Link target was edited; :w to refresh links'
            return 1
        endif
    endif
    " G ghi vào jumplist (cursor() thì không)
    execute 'normal! ' . l:target . 'G^'
    return 1
endfunction
" ============================================================================
" BINARY CALLER
" ============================================================================
" ----------------------------------------------------------------------------
" s:DocxCmd(): gọi binary docx với 1 subcommand + args, trả về output list.
" ----------------------------------------------------------------------------
function! s:DocxCmd(mode, ...) abort
    let l:cmd =
                \ shellescape(s:docx_bin)
                \ . ' '
                \ . a:mode
                \ . ' '
                \ . shellescape(b:docx_file)
    for arg in a:000
        let l:cmd .= ' ' . shellescape(arg)
    endfor
    " File bị chương trình khác sửa sau lần nạp cuối -> không ghi đè (:w! để ép).
    " ponytail: so mtime giây + size; đổi sang hash nếu cần chính xác hơn.
    if !exists('b:docx_stamps')
        let b:docx_stamps = {}
    endif
    let l:file = b:docx_file
    let l:writes = index(['open', 'listzip', 'extract', 'extractentry', 'parts'], a:mode) < 0
    if l:writes && has_key(b:docx_stamps, l:file)
                \ && b:docx_stamps[l:file] != [getftime(l:file), getfsize(l:file)]
        return systemlist('echo ' . shellescape('NOT saved: file changed on disk (:e! to reload, :w! to overwrite)') . ' && exit 1')
    endif
    if !empty(get(b:, 'docx_part', ''))
                \ && a:mode =~# '^\%(insert\|upload\|replaceimage\|resizeimage\|deletefile\|create\)'
        return systemlist('echo ' . shellescape('Not available in a header/footer buffer; run it in the document') . ' && exit 1')
    endif
    let l:before = [getftime(l:file), getfsize(l:file)]
    " header/footer: binary làm việc trên part này thay cho document.xml
    let $DOCX_PART = get(b:, 'docx_part', '')
    let l:out = systemlist(l:cmd)
    let $DOCX_PART = ''
    if l:writes && !v:shell_error
        call s:DocxSyncStamps(l:file, l:before)
    endif
    " Sau khi nạp (open) hoặc tự ghi: đây là bản mà buffer đang dựa vào.
    if !v:shell_error && (a:mode ==# 'open' || (l:writes && has_key(b:docx_stamps, l:file)) || a:mode ==# 'create')
        let b:docx_stamps[l:file] = [getftime(l:file), getfsize(l:file)]
    endif
    return l:out
endfunction
" Cùng 1 file mở ở buffer khác phần (body/header): phần của nó không đổi nên
" cập nhật mốc thời gian, nếu trước đó nó đang khớp với file.
function! s:DocxSyncStamps(file, before) abort
    for l:buf in getbufinfo()
        let l:stamps = get(l:buf.variables, 'docx_stamps', {})
        if l:buf.bufnr != bufnr('%') && get(l:stamps, a:file, []) == a:before
                    \ && get(l:buf.variables, 'docx_part', '') !=# get(b:, 'docx_part', '')
            let l:stamps[a:file] = [getftime(a:file), getfsize(a:file)]
        endif
    endfor
endfunction
" ----------------------------------------------------------------------------
" s:DocxLoadIntoBuffer(): gọi binary 'open', parse metadata, nạp vào buffer
" và lưu lại b:docx_style_meta / b:docx_para_map cho highlight + para lookup.
" ----------------------------------------------------------------------------
function! s:DocxLoadIntoBuffer(raw_output) abort
    " Không có metadata (binary cũ/lỗi) -> KHÔNG đụng buffer, tránh lần :w sau
    " ghi đè file bằng nội dung rỗng/sai.
    if index(a:raw_output, '@@STYLE@@') == -1
        echoerr 'Unexpected output from docx binary (run :DocxBuild): ' . join(a:raw_output[:5], ' ')
        return 0
    endif
    let [l:content_lines, l:styles, l:paramap, l:listinfo] = s:DocxParseMeta(a:raw_output)
    let b:docx_style_meta = l:styles
    let b:docx_para_map = l:paramap
    let b:docx_list_info = l:listinfo
    let b:docx_page_breaks = s:DocxParsePageBreaks(a:raw_output)
    let b:docx_links = s:DocxParseLinks(a:raw_output)
    let b:docx_shades = s:DocxBlock(a:raw_output, 'SHADE')
    let b:docx_notes = s:DocxBlock(a:raw_output, 'NOTES')
    let b:docx_cells = s:DocxBlock(a:raw_output, 'CELLMAP')
    " báo 1 lần khi số trang kém chính xác do thiếu font
    for l:note in b:docx_notes
        if l:note[1] ==# 'fonts' && !get(b:, 'docx_font_warned', 0)
            let b:docx_font_warned = 1
            echomsg l:note[2]
        endif
    endfor
    let b:docx_para_by_line = {}
    for [l:line, l:pid] in l:paramap
        let b:docx_para_by_line[l:line] = l:pid
    endfor
    let b:docx_style_by_line = {}
    for l:item in l:styles
        if !has_key(b:docx_style_by_line, l:item[0])
            let b:docx_style_by_line[l:item[0]] = []
        endif
        call add(b:docx_style_by_line[l:item[0]], l:item)
    endfor
    " Cập nhật tại chỗ: giữ nguyên con trỏ và vị trí cuộn.
    setlocal modifiable
    let l:view = winsaveview()
    " Lần nạp đầu không vào undo, kẻo `u` đưa về buffer rỗng rồi :w.
    let l:undolevels = &l:undolevels
    if line('$') == 1 && empty(getline(1))
        setlocal undolevels=-1
    endif
    if getline(1, '$') !=# l:content_lines
        call setline(1, l:content_lines)
        if line('$') > max([len(l:content_lines), 1])
            silent call deletebufline('%', max([len(l:content_lines), 1]) + 1, '$')
        endif
    endif
    let &l:undolevels = l:undolevels
    call winrestview(l:view)
    call s:DocxRememberLinks()
    call DocxSetupHighlight()
    call s:DocxUpdateStatusPara()
    call DocxHoverInfo()
    return 1
endfunction
" File bật Track Changes: nhắc sau khi mở và sau mỗi lần lưu.
function! s:DocxWarnTracking() abort
    for l:note in get(b:, 'docx_notes', [])
        if l:note[1] ==# 'track'
            echohl WarningMsg | echomsg l:note[2] | echohl None
        endif
    endfor
endfunction
" ----------------------------------------------------------------------------
" s:DocxUpdateStatusPara(): cập nhật b:docx_status_para với paragraph_id tại
" cursor, dùng cho statusline. Cache để statusline không tính lại mỗi redraw.
" ----------------------------------------------------------------------------
function! s:DocxUpdateStatusPara() abort
    let b:docx_status_para = s:DocxParaIdAtCursor()
endfunction
" ----------------------------------------------------------------------------
" DocxStatusLine(): hàm gọi từ 'statusline' để hiển thị paragraph_id tại
" cursor. Format: "P3 — file.docx". Thông tin KHÔNG nằm trong buffer text,
" an toàn cho yank/copy.
" ----------------------------------------------------------------------------
function! DocxStatusLine() abort
    if !exists('b:docx_file')
        return ''
    endif
    let l:pid = get(b:, 'docx_status_para', '')
    return empty(l:pid) ? '(border/outside)' : l:pid
endfunction

" ----------------------------------------------------------------------------
" Kiểm tra đã có Excel plugin hay chưa
" ----------------------------------------------------------------------------
function! s:DocxHasXlsxPlugin() abort
    return exists('*ExcelOpen') ||
          \ exists(':ExcelOpen') == 2 ||
          \ exists('g:loaded_excelPlugin')
endfunction

" ----------------------------------------------------------------------------
" Kiểm tra file Excel
" ----------------------------------------------------------------------------
function! s:DocxIsExcelFile(path) abort
    return a:path =~? '\.\(xlsx\|xlsm\|xls\)$'
endfunction
" ----------------------------------------------------------------------------
" Kiểm tra file DOCX (mở bằng tab Vim khác — plugin tự render qua BufReadCmd)
" ----------------------------------------------------------------------------
function! s:DocxIsDocxFile(path) abort
    return a:path =~? '\.docx$'
endfunction
" ----------------------------------------------------------------------------
" Kiểm tra file văn bản/code nên mở thẳng bằng Vim. Bao gồm văn bản thuần
" (txt/md/csv...), file cấu hình (json/yaml/toml/ini...), và source code
" (py/js/rs/c/go/...). Cũng nhận 1 số file KHÔNG có extension theo tên quen
" thuộc (Makefile, Dockerfile, LICENSE, README...).
" ----------------------------------------------------------------------------
function! s:DocxIsVimTextFile(path) abort
    let l:ext_pat = '\.\(' .
                \ 'csv\|tsv\|txt\|md\|markdown\|log\|rst\|adoc\|org\|tex\|' .
                \ 'json\|yaml\|yml\|toml\|ini\|cfg\|conf\|env\|properties\|' .
                \ 'xml\|html\|htm\|css\|scss\|less\|' .
                \ 'js\|jsx\|ts\|tsx\|mjs\|cjs\|' .
                \ 'py\|rb\|rs\|go\|c\|h\|cpp\|cc\|cxx\|hpp\|hh\|' .
                \ 'java\|kt\|kts\|swift\|mm\|php\|pl\|pm\|' .
                \ 'sh\|bash\|zsh\|fish\|vim\|lua\|sql\|r\|jl\|' .
                \ 'dart\|scala\|clj\|ex\|exs\|erl\|hs\|ml\|mli\|fs\|vb\|cs\|' .
                \ 'gradle\|bat\|ps1\|ipynb\|diff\|patch' .
                \ '\)$'
    if a:path =~? l:ext_pat
        return 1
    endif
    " File không extension nhưng tên quen thuộc -> vẫn là text.
    let l:base = fnamemodify(a:path, ':t')
    return l:base =~? '^\(Makefile\|Dockerfile\|LICENSE\|README\|CHANGELOG\|\.gitignore\|\.env\|\.bashrc\|\.vimrc\)$'
endfunction
" ----------------------------------------------------------------------------
" DocxGoto(ref): nhảy con trỏ đến paragraph có id `ref` (vd "P3").
" ----------------------------------------------------------------------------
function! DocxGoto(ref) abort
    if !exists('b:docx_para_map')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:target = toupper(trim(a:ref))
    for l:item in b:docx_para_map
        if l:item[1] ==# l:target
            call cursor(l:item[0], 1)
            return
        endif
    endfor
    echoerr 'Paragraph not found: ' . a:ref
endfunction
" ----------------------------------------------------------------------------
" DocxGotoComplete(): Tab completion cho :DocxGoto, liệt kê toàn bộ paragraph id khả dụng (P0, P1, ...).
" ----------------------------------------------------------------------------
function! DocxGotoComplete(A, L, P) abort
    if !exists('b:docx_para_map')
        return []
    endif
    let l:ids = []
    let l:seen = {}
    for l:item in b:docx_para_map
        let l:pid = l:item[1]
        if !has_key(l:seen, l:pid)
            let l:seen[l:pid] = 1
            call add(l:ids, l:pid)
        endif
    endfor
    return filter(l:ids, 'v:val =~? "^" . a:A')
endfunction
" ============================================================================
" HEADER / FOOTER / FIELDS
" ============================================================================
function! s:DocxParts() abort
    if !exists('b:docx_file')
        return []
    endif
    let l:out = s:DocxCmd('parts')
    return v:shell_error ? [] : map(l:out, 'split(v:val, "\t", 1)')
endfunction
function! DocxPartComplete(A, L, P) abort
    return filter(map(s:DocxParts(), 'fnamemodify(v:val[0], ":t:r")'), 'v:val =~? "^" . a:A')
endfunction
" :DocxHeader          liệt kê header/footer
" :DocxHeader header1  mở để xem/sửa trong cửa sổ mới (:w để lưu)
function! DocxHeader(name) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    if empty(a:name)
        let l:parts = s:DocxParts()
        for [l:part, l:use, l:text] in l:parts
            echo printf('%-10s %-30s %s', fnamemodify(l:part, ':t:r'), l:use, l:text)
        endfor
        if empty(l:parts)
            echo 'No header/footer in this document'
        endif
        return
    endif
    if index(DocxPartComplete('', '', 0), a:name) < 0
        echoerr 'No such header/footer: ' . a:name
        return
    endif
    " tên buffer không được kết thúc bằng .docx (khớp autocmd *.docx)
    execute 'split ' . fnameescape('docxpart://' . b:docx_file . '::' . a:name)
endfunction
function! s:DocxOpenPart() abort
    let l:m = matchlist(expand('<amatch>'), '^docxpart://\(.*\)::\(\%(header\|footer\)\d*\)$')
    if empty(l:m) || !s:EnsureBuilt()
        return
    endif
    let b:docx_part = 'word/' . l:m[2] . '.xml'
    let b:docx_file = l:m[1]
    let b:docx_buffer = 1
    let l:output = s:DocxCmd('open')
    if v:shell_error
        echoerr join(l:output, "\n")
        return
    endif
    if !s:DocxLoadIntoBuffer(l:output)
        return
    endif
    call s:DocxSetupBufferOptions()
    " :w luôn ghi vào part, không coi tên buffer là file đích
    autocmd! DocxBuffer BufWriteCmd <buffer>
    autocmd DocxBuffer BufWriteCmd <buffer> call DocxSave()
    set nomodified
endfunction
augroup DocxParts
    autocmd!
    autocmd BufReadCmd docxpart://* call s:DocxOpenPart()
augroup END
function! DocxChangesComplete(A, L, P) abort
    return filter(['accept', 'reject'], 'v:val =~? "^" . a:A')
endfunction
" Chấp nhận / từ chối TOÀN BỘ track changes của phần đang mở.
function! DocxChanges(what) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    if &modified
        echoerr 'Save the buffer first (:w)'
        return
    endif
    if confirm(a:what . ' ALL tracked changes and write the file?', "&Yes\n&No", 2) != 1
        return
    endif
    let l:out = s:DocxCmd('changes', a:what)
    if v:shell_error
        echoerr join(l:out, "\n")
        return
    endif
    if s:DocxLoadIntoBuffer(l:out)
        set nomodified
        echo 'Tracked changes: ' . a:what . 'ed'
    endif
endfunction
" Yêu cầu Word cập nhật mục lục/số trang khi mở file (Word sẽ hỏi 1 lần).
function! DocxUpdateFields(arg) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:on = a:arg ==# 'off' ? 'off' : 'on'
    let l:out = s:DocxCmd('updatefields', l:on)
    if v:shell_error
        echoerr join(l:out, "\n")
        return
    endif
    echo 'Update fields on open: ' . l:on
endfunction
" ============================================================================
" CORE FUNCTIONS - OPEN / SAVE
" ============================================================================
" ----------------------------------------------------------------------------
" DocxBuild(): build binary docx
" ----------------------------------------------------------------------------
function! DocxBuild() abort
    if executable('cargo') == 0
        echoerr 'cargo not found in PATH'
        return
    endif
    echo 'Building rs...'
    let l:cmd =
                \ 'cargo build --release --manifest-path '
                \ . shellescape(s:rs_root . '/Cargo.toml')
    let l:out = systemlist(l:cmd)
    if v:shell_error
        echoerr join(l:out, "\n")
        return
    endif
    echo 'Build success: ' . s:docx_bin
endfunction
" ----------------------------------------------------------------------------
" DocxNew(): tạo file .docx MỚI (chưa tồn tại) — gọi binary `create` để
" sinh template DOCX trống, rồi mở như bình thường. Dùng cho BufNewFile.
" ----------------------------------------------------------------------------
function! DocxNew() abort
    if exists('b:docx_buffer')
        return
    endif
    call s:DocxLock()
    if !s:EnsureBuilt()
        echoerr 'Build failed'
        return
    endif
    let l:file = expand('<amatch>')
    if empty(l:file)
        let l:file = expand('%:p')
    endif
    let b:docx_file = fnamemodify(l:file, ':p')
    " Tạo template DOCX trống tại path qua binary `create`. Binary cũng
    " emit luôn output 'open' (text + metadata) để load thẳng vào buffer.
    let l:output = s:DocxCmd('create')
    if v:shell_error
        echoerr join(l:output, "\n")
        return
    endif
    if !s:DocxLoadIntoBuffer(l:output)
        return
    endif
    let b:docx_buffer = 1
    call s:DocxSetupBufferOptions()
    set nomodified
endfunction
" ----------------------------------------------------------------------------
" s:DocxSetupBufferOptions(): thiết lập options + autocmd + mapping cho
" buffer DOCX. Tách riêng để DocxOpen() và DocxNew() cùng dùng.
" ----------------------------------------------------------------------------
function! s:DocxSetupBufferOptions() abort
    " Thiết lập buffer giống Excel plugin:
    " - buftype=acwrite: ghi qua BufWriteCmd
    " - bufhidden=hide: ẩn khi đóng tab
    " - noswapfile: không tạo swap (buffer "ảo")
    " - filetype=docx: cho highlight/ftplugin riêng
    setlocal buftype=acwrite modifiable noreadonly
    setlocal bufhidden=hide
    setlocal noswapfile
    setlocal wrap linebreak
    setlocal filetype=docx
    " Bảng được căn theo tab = 8 (TABSTOP trong render.rs); đặt sau filetype
    setlocal tabstop=8 nolist
    if exists('+vartabstop')
        setlocal vartabstop=
    endif
    " Statusline: hiển thị paragraph_id + thông tin style tại cursor +
    " tên file. Thông tin KHÔNG nằm trong buffer text -> yank/copy an toàn.
    setlocal statusline=%{DocxStatusLine()}\ —\ %{DocxHoverStatusLine()}\ —\ %f%=%l,%c\ \ %P
    augroup DocxBuffer
        autocmd! * <buffer>
        autocmd BufWriteCmd <buffer> call DocxSave(expand('<amatch>'))
        autocmd CursorMoved,CursorMovedI <buffer> call s:DocxUpdateStatusPara()
        " Cập nhật thông tin style trên statusline khi cursor di chuyển
        " (thay cho popup hover cũ trên CursorHold — hiển thị ngay, không
        " che nội dung buffer). Chỉ dùng CursorMoved (Normal mode), KHÔNG
        " dùng CursorMovedI: tránh tính lại + redrawstatus mỗi keystroke
        " khi đang gõ (gây nháy/chậm trên file lớn).
        autocmd CursorMoved <buffer> call DocxHoverInfo()
    augroup END
    " Mapping Tab / Shift-Tab cho indent (local-to-buffer):
    nnoremap <silent> <buffer> <Tab>   :call DocxSmartTab('+1', line('.'), line('.'))<CR>
    nnoremap <silent> <buffer> <S-Tab> :call DocxSmartTab('-1', line('.'), line('.'))<CR>
    xnoremap <silent> <buffer> <Tab>   :<C-u>call DocxSmartTab('+1', line("'<"), line("'>"))<CR>
    xnoremap <silent> <buffer> <S-Tab> :<C-u>call DocxSmartTab('-1', line("'<"), line("'>"))<CR>
    " `o` Normal mode: chèn paragraph mới ngay SAU dòng hiện tại + vào
    " Insert mode. Kế thừa pStyle/numPr/indent/alignment + style run đầu
    " (bold/italic/font/color) của paragraph nguồn.
    nnoremap <silent> <buffer> o :call DocxListAdd()<CR>
    " `O` (Shift-O) Normal mode: chèn paragraph mới ngay TRƯỚC dòng hiện
    " tại. Kế thừa cùng cách như `o`.
    nnoremap <silent> <buffer> O :call DocxListAddBefore()<CR>
    " `gx` Normal mode: nếu cursor trên paragraph chứa [IMAGE] / OLE
    " object → extract media ra /tmp/ và mở bằng app mặc định OS.
    nnoremap <silent> <buffer> gx :call DocxOpenMedia()<CR>
    " <CR>: nhảy theo link mục lục/tham chiếu chéo; dòng khác giữ <CR> gốc
    nnoremap <silent> <buffer> <CR> :<C-u>if !DocxFollowLink() <Bar> exe 'normal! ' . v:count1 . "\<lt>CR>" <Bar> endif<CR>
    " Visual mode gx: mở HÀNG LOẠT mọi media/đính kèm/OLE trong vùng chọn
    " theo thứ tự từ trên xuống.
    xnoremap <silent> <buffer> gx :<C-u>call DocxOpenMediaRange(line("'<"), line("'>"))<CR>
    " Insert mode <CR> trên dòng table (bắt đầu bằng `│`): CHẶN raw
    " newline. Gõ Enter giữa text trong cell sẽ tách dòng buffer thành 2
    " dòng KHÔNG có border `│...│` -> save logic coi dòng mới là "ngoài
    " table" -> bảng bị vỡ ngay khi hiển thị (trước cả khi save). Thay
    " vào đó: thoát Insert, chèn 1 paragraph mới đúng cách trong cùng cell
    " qua DocxListAdd() (xử lý qua binary, giữ border nguyên vẹn).
    " Dùng <expr> để quyết định runtime: dòng table -> route DocxListAdd,
    " dòng thường -> <CR> mặc định.
    inoremap <buffer> <expr> <CR> <SID>DocxSmartCR()
endfunction
" ----------------------------------------------------------------------------
" s:DocxSmartCR(): trả về keys thay cho <CR> gốc khi gõ Enter trong Insert
" mode trên buffer DOCX. Trên dòng table -> chèn paragraph mới trong cell
" qua DocxListAdd() (text bên PHẢI con trỏ KHÔNG được tách sang dòng mới —
" giống hành vi `o`, không phải Enter true split — trade-off chấp nhận
" được để tránh vỡ format bảng). Dòng thường -> <CR> bình thường.
"
" Lưu ý: trả về chuỗi keys (không tự gọi hàm trong lúc evaluate) để tương
" thích với hạn chế của <expr> mapping (không được sửa buffer trực tiếp
" trong khi đang evaluate expression).
" ----------------------------------------------------------------------------
function! s:DocxSmartCR() abort
    if getline('.') =~# '^│'
        " Trên dòng table: thoát Insert -> SAVE buffer hiện tại xuống file
        " (để text user vừa gõ trong cell không bị mất, vì DocxListAdd
        " thao tác trên file gốc qua binary chứ không trên buffer chưa
        " save) -> chèn paragraph mới trong cell.
        return "\<Esc>:call DocxSmartEnterInTable()\<CR>"
    endif
    return "\<CR>"
endfunction
" ----------------------------------------------------------------------------
" DocxSmartEnterInTable(): xử lý Enter trong cell bảng — save buffer (nếu
" có thay đổi) rồi chèn paragraph mới. Tách riêng để gọi sau khi <Esc>
" về Normal mode (không thể save+reload buffer an toàn ngay trong <expr>).
" ----------------------------------------------------------------------------
function! DocxSmartEnterInTable() abort
    " Save text user đang gõ trong cell trước (DocxSave reload buffer +
    " set nomodified). Chỉ save khi buffer thực sự bị sửa, tránh round-trip
    " thừa khi cell rỗng.
    if &modified
        call DocxSave()
        " Nếu save FAIL, buffer vẫn còn 'modified' -> dừng, không chèn
        " paragraph mới (tránh thao tác tiếp trên trạng thái không chắc
        " chắn). DocxSave đã echoerr lý do.
        if &modified
            return
        endif
    endif
    call DocxListAdd()
endfunction
" ----------------------------------------------------------------------------
" DocxOpen(): đọc file .docx qua binary, hiển thị nội dung text trong buffer
" ----------------------------------------------------------------------------
" Khoá buffer trước khi nạp: nếu mở lỗi, :w không thể ghi đè file bằng
" buffer rỗng. s:DocxSetupBufferOptions() mở khoá khi nạp thành công.
function! s:DocxLock() abort
    setlocal buftype=nofile noswapfile nomodifiable
    augroup DocxBuffer
        autocmd! * <buffer>
    augroup END
endfunction
function! DocxOpen()
    call s:DocxLock()
    " Không chặn gọi lại: :e / :e! phải nạp lại nội dung, nếu không buffer
    " rỗng và :w sẽ xoá trắng file.
    if !s:EnsureBuilt()
        echoerr 'Build failed'
        return
    endif
    let b:docx_buffer = 1
    let l:file = expand('<amatch>')
    if empty(l:file)
        let l:file = expand('%:p')
    endif
    let b:docx_file = fnamemodify(l:file, ':p')
    if !executable(s:docx_bin) && !filereadable(s:docx_bin)
        echoerr 'docx binary not found: ' . s:docx_bin
        unlet! b:docx_buffer
        return
    endif
    let l:output = s:DocxCmd('open')
    if v:shell_error
        " File tồn tại nhưng KHÔNG phải DOCX zip hợp lệ (vd file rỗng do
        " `vim newfile.docx` tạo, hoặc plain text với đuôi .docx). Thử
        " tạo lại template DOCX trống rồi mở.
        let l:joined = join(l:output, ' ')
        " CHỈ tạo mới khi file rỗng; file hỏng/mã hoá không được ghi đè.
        " -1 = chưa tồn tại (:e new.docx), 0 = rỗng
        if index([0, -1], getfsize(b:docx_file)) >= 0
            let l:recreate = s:DocxCmd('create')
            if v:shell_error
                echoerr join(l:recreate, "\n")
                unlet! b:docx_buffer
                return
            endif
            if !s:DocxLoadIntoBuffer(l:recreate)
                return
            endif
            call s:DocxSetupBufferOptions()
            set nomodified
            echo 'Created new blank DOCX (file was not a valid .docx)'
            return
        endif
        echoerr l:joined
        unlet! b:docx_buffer
        return
    endif
    if !s:DocxLoadIntoBuffer(l:output)
        return
    endif
    call s:DocxSetupBufferOptions()
    set nomodified
    call s:DocxWarnTracking()
endfunction
" ----------------------------------------------------------------------------
" DocxSave(): lưu buffer text trở lại file .docx qua binary, sau đó reload
" để hiển thị nội dung đã format chuẩn.
" ----------------------------------------------------------------------------
function! DocxSave(...)
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    " :w other.docx -> ghi sang file khác, buffer vẫn gắn với file gốc.
    let l:target = a:0 && !empty(a:1) ? fnamemodify(a:1, ':p') : b:docx_file
    let l:other = resolve(l:target) !=# resolve(b:docx_file)
    if l:other
        if filereadable(l:target) && !v:cmdbang
            echoerr 'File exists (add ! to override): ' . l:target
            return
        endif
        let l:existed = filereadable(l:target)
        if writefile(readfile(b:docx_file, 'b'), l:target, 'b') != 0
            echoerr 'Cannot write ' . l:target
            return
        endif
        if !l:existed
            call setfperm(l:target, getfperm(b:docx_file))
        endif
    elseif v:cmdbang && has_key(get(b:, 'docx_stamps', {}), b:docx_file)
        let l:forced = remove(b:docx_stamps, b:docx_file)
    endif
    let l:tmp = tempname()
    call writefile(getline(1, '$'), l:tmp)
    " Binary save emit luôn output 'open' -> cập nhật tại chỗ, 1 process.
    let l:origin = b:docx_file
    let b:docx_file = l:target
    let l:result = s:DocxCmd('save', l:tmp)
    let l:failed = v:shell_error
    if !l:failed && !l:other
        let b:docx_stamps[l:origin] = [getftime(l:origin), getfsize(l:origin)]
    endif
    let b:docx_file = l:origin
    call delete(l:tmp)
    if l:failed
        if exists('l:forced')
            let b:docx_stamps[l:origin] = l:forced
        endif
        echoerr join(l:result, "\n")
        return
    endif
    if l:other
        echo 'Written: ' . l:target
        return
    endif
    if !s:DocxLoadIntoBuffer(l:result)
        return
    endif
    set nomodified
    echo 'DOCX saved'
    call s:DocxWarnTracking()
endfunction
" Lưu trước khi chạy lệnh sửa thẳng file qua binary. 1 = an toàn để tiếp tục.
function! s:DocxFlush() abort
    if &modified
        call DocxSave()
    endif
    return !&modified
endfunction
" ============================================================================
" STYLE COMMANDS
" ============================================================================
" ----------------------------------------------------------------------------
" Bộ màu chuẩn (khớp với Rust) cho completion :DocxColor.
" ----------------------------------------------------------------------------
let s:docx_color_names = ['red', 'green', 'blue', 'yellow', 'orange', 'purple', 'gray', 'white', 'black', 'none']
" ----------------------------------------------------------------------------
" s:DocxRunStyleCmd(): gọi binary setstyle cho tất cả paragraph trong
" para_ids (comma-joined), rồi reload buffer. Tương tự s:ExcelRunStyleCmd
" trong excelPlugin.vim. Batch 1 lần spawn process cho cả vùng.
" ----------------------------------------------------------------------------
function! s:DocxRunStyleCmd(attr, para_ids, value) abort
    if empty(a:para_ids)
        return 0
    endif
    " paragraph id lấy theo bản đã lưu; buffer đang sửa thì id có thể lệch.
    if &modified
        echoerr 'Unsaved changes; :w first'
        return 0
    endif
    let l:joined = join(a:para_ids, ',')
    " Binary setstyle giờ emit luôn output 'open' sau khi save -> không
    " cần gọi binary lần 2. Tiết kiệm ~50% thời gian / style command.
    let l:result = s:DocxCmd('setstyle', l:joined, a:attr, a:value)
    if v:shell_error
        echoerr join(l:result, "\n")
        return 0
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    return 1
endfunction
" ----------------------------------------------------------------------------
" DocxBold([range]): đảo bold cho paragraph tại cursor (Normal mode) hoặc
" toàn bộ paragraph trong Visual selection.
" ----------------------------------------------------------------------------
function! DocxBold(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('togglebold', l:ids, '')
        echo 'Bold toggled (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ')
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxItalic([range]): đảo italic, tương tự DocxBold.
" ----------------------------------------------------------------------------
function! DocxItalic(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('toggleitalic', l:ids, '')
        echo 'Italic toggled (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ')
    endif
endfunction
function! DocxUnderline(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if !empty(l:ids) && s:DocxRunStyleCmd('toggleunderline', l:ids, '')
        echo 'Underline toggled (' . len(l:ids) . ' paragraphs)'
    endif
endfunction
function! DocxStrike(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if !empty(l:ids) && s:DocxRunStyleCmd('togglestrike', l:ids, '')
        echo 'Strikethrough toggled (' . len(l:ids) . ' paragraphs)'
    endif
endfunction
function! DocxSuper(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if !empty(l:ids) && s:DocxRunStyleCmd('togglesuper', l:ids, '')
        echo 'Superscript toggled (' . len(l:ids) . ' paragraphs)'
    endif
endfunction
function! DocxSub(line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if !empty(l:ids) && s:DocxRunStyleCmd('togglesub', l:ids, '')
        echo 'Subscript toggled (' . len(l:ids) . ' paragraphs)'
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxSize(pt, [range]): đặt font-size (đơn vị points, vd 14 hoặc 11.5).
" ----------------------------------------------------------------------------
function! DocxSize(pt, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('size', l:ids, a:pt)
        echo 'Font size = ' . a:pt . 'pt (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ')
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxColor(color, [range]): đặt màu chữ. color = tên (red/green/...) hoặc
" "#RRGGBB" hoặc "none" để xoá.
" ----------------------------------------------------------------------------
function! DocxColor(color, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('color', l:ids, a:color)
        echo 'Font color (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ') . ' -> ' . a:color
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxColorComplete(): gợi ý tên màu chuẩn khi gõ Tab ở :DocxColor.
" ----------------------------------------------------------------------------
function! DocxColorComplete(A, L, P) abort
    return filter(copy(s:docx_color_names), 'v:val =~? "^" . a:A')
endfunction
" ----------------------------------------------------------------------------
" Bộ font phổ biến (chỉ là gợi ý cho Tab completion; thực ra user gõ tên gì
" cũng được — DOCX nhận tên free-form).
" ----------------------------------------------------------------------------
let s:docx_font_names = [
            \ 'Times New Roman', 'Arial', 'Calibri', 'Cambria', 'Verdana',
            \ 'Tahoma', 'Georgia', 'Courier New', 'Roboto', 'Open Sans',
            \ 'Helvetica', 'Comic Sans MS', '.VnTime', 'none',
            \ ]
" ----------------------------------------------------------------------------
" DocxFontComplete(): gợi ý tên font khi gõ Tab ở :DocxFont.
" ----------------------------------------------------------------------------
function! DocxFontComplete(A, L, P) abort
    return filter(copy(s:docx_font_names), 'v:val =~? "^" . a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxFont(name, [range]): đặt font cho paragraph tại cursor / vùng chọn.
" name = tên font tự do, vd "Times New Roman", "Roboto"; "none" để xoá.
" ----------------------------------------------------------------------------
function! DocxFont(name, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('font', l:ids, a:name)
        echo 'Font (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ') . ' -> ' . a:name
    endif
endfunction
" ----------------------------------------------------------------------------
" Bộ alignment hợp lệ cho :DocxAlign.
" ----------------------------------------------------------------------------
let s:docx_align_names = ['left', 'center', 'right', 'both', 'justify', 'none']
function! DocxAlignComplete(A, L, P) abort
    return filter(copy(s:docx_align_names), 'v:val =~? "^" . a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxAlign(align, [range]): đặt căn lề. align = left/center/right/both/justify/none.
" ----------------------------------------------------------------------------
function! DocxAlign(align, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('align', l:ids, a:align)
        echo 'Align (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ') . ' -> ' . a:align
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxIndent(delta, line1, line2): tăng/giảm indent. delta = "+1", "-1",
" hoặc số nguyên (set thẳng). Dùng cho :DocxIndent +1 hoặc :DocxIndent -1
" hoặc :DocxIndent 0 (reset). Cũng được dùng làm callback cho mapping Tab.
" ----------------------------------------------------------------------------
function! DocxIndent(delta, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('indent', l:ids, a:delta)
        echo 'Indent ' . a:delta . ' (' . len(l:ids) . ' paragraphs)'
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxHighlight(color, line1, line2): đặt màu nền (highlight).
" ----------------------------------------------------------------------------
let s:docx_highlight_names = [
            \ 'yellow', 'green', 'cyan', 'magenta', 'blue', 'red',
            \ 'darkBlue', 'darkCyan', 'darkGreen', 'darkMagenta', 'darkRed',
            \ 'darkYellow', 'darkGray', 'lightGray', 'black', 'white', 'none',
            \ ]
function! DocxHighlightComplete(A, L, P) abort
    return filter(copy(s:docx_highlight_names), 'v:val =~? "^" . a:A')
endfunction
function! DocxHighlight(color, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    if s:DocxRunStyleCmd('highlight', l:ids, a:color)
        echo 'Highlight (' . len(l:ids) . ' paragraphs): ' . join(l:ids, ', ') . ' -> ' . a:color
    endif
endfunction
" ----------------------------------------------------------------------------
" s:DocxBuildHoverText(): build danh sách dòng text mô tả style tại cursor.
" Trả về [] nếu không có gì để hiện.
" ----------------------------------------------------------------------------
function! s:DocxBuildHoverText() abort
    if !exists('b:docx_style_meta')
        return []
    endif
    let l:line = line('.')
    " char index (như phía Rust), không phải cột hiển thị
    let l:charcol = strchars(strpart(getline('.'), 0, col('.') - 1)) + 1
    let l:found = []
    for l:item in get(get(b:, 'docx_style_by_line', {}), l:line, [])
        let [l:ln, l:cs, l:ce, l:bold, l:italic, l:size, l:color, l:font, l:hl, l:flags] = l:item
        if l:ln == l:line && l:charcol >= l:cs && l:charcol <= l:ce
            let l:found = l:item
            break
        endif
    endfor
    let l:pid = s:DocxParaIdAtCursor()
    let l:lines = []
    if !empty(l:pid)
        call add(l:lines, '◆ ' . l:pid)
    endif
    for l:link in get(get(b:, 'docx_links', {}), l:line, [])
        if l:link[0] <= l:charcol && l:charcol <= l:link[1]
            call add(l:lines, type(l:link[2]) == v:t_string ? 'Link: ' . l:link[2] : 'Link → line ' . l:link[2])
            break
        endif
    endfor
    for l:note in get(b:, 'docx_notes', [])
        if str2nr(l:note[0]) == l:line
            call add(l:lines, (l:note[1] ==# 'comment' ? 'Comment: ' : '') . l:note[2])
        endif
    endfor
    if empty(l:found)
        call add(l:lines, '(default style)')
        return l:lines
    endif
    if l:found[7] !=# '-'
        call add(l:lines, 'Font:  ' . l:found[7])
    endif
    if l:found[5] !=# '-'
        call add(l:lines, 'Size:  ' . l:found[5] . ' pt')
    endif
    let l:attrs = []
    if l:found[3]
        call add(l:attrs, 'Bold')
    endif
    if l:found[4]
        call add(l:attrs, 'Italic')
    endif
    for [l:flag, l:name] in [['u', 'Underline'], ['s', 'Strike'], ['^', 'Superscript'], ['v', 'Subscript']]
        if stridx(l:found[9], l:flag) >= 0
            call add(l:attrs, l:name)
        endif
    endfor
    if !empty(l:attrs)
        call add(l:lines, 'Style: ' . join(l:attrs, ', '))
    endif
    if l:found[6] !=# '-'
        call add(l:lines, 'Color: #' . l:found[6])
    endif
    if l:found[8] !=# '-'
        call add(l:lines, 'BG:    ' . l:found[8])
    endif
    return l:lines
endfunction
" ----------------------------------------------------------------------------
" b:docx_hover_text: cache dòng hover hiện tại, đọc bởi DocxHoverStatusLine()
" để hiển thị trên statusline (thay cho popup cũ).
" ----------------------------------------------------------------------------
" DocxHoverStatusLine(): hàm gọi từ 'statusline' để hiển thị thông tin
" style tại cursor (font/size/bold/italic/color/highlight), gộp 1 dòng
" duy nhất bằng ' | '. Thay thế cho popup hover cũ — không che nội dung,
" không cần đóng/mở theo CursorMoved.
" ----------------------------------------------------------------------------
function! DocxHoverStatusLine() abort
    if !exists('b:docx_file')
        return ''
    endif
    let l:lines = get(b:, 'docx_hover_text', [])
    return empty(l:lines) ? '' : join(l:lines, ' | ')
endfunction
" ----------------------------------------------------------------------------
" DocxHoverInfo(): main entry — gọi từ CursorMoved/CursorHold autocmd hoặc
" :DocxInfo. Cập nhật b:docx_hover_text rồi redraw statusline (KHÔNG mở
" popup nữa — hiển thị ngay trên statusline để không che buffer).
" ----------------------------------------------------------------------------
function! DocxHoverInfo() abort
    let b:docx_hover_text = s:DocxBuildHoverText()
    " Trigger statusline redraw ngay (không cần đợi tới event tiếp theo).
    " silent! vì redrawstatus có thể lỗi nếu gọi trong context không cho
    " phép redraw (vd ngay khi buffer chưa vẽ xong lúc load đầu tiên).
    silent! redrawstatus
endfunction
" ----------------------------------------------------------------------------
" MEDIA / ATTACHMENT - mở image, OLE object bằng app mặc định OS
" ----------------------------------------------------------------------------
function! s:DocxSystemOpenCmd() abort
    if has('mac') || has('macunix')
        return 'open'
    elseif has('win32') || has('win64')
        return 'cmd /c start ""'
    else
        return 'xdg-open'
    endif
endfunction
function! s:DocxIsImageFile(path) abort
    return a:path =~? '\.\(png\|jpg\|jpeg\|gif\|webp\|bmp\|tiff\|tif\)$'
endfunction
function! s:DocxTermImageCmd(path) abort
    let l:p = shellescape(a:path, 1)
    let l:term_prog = $TERM_PROGRAM
    let l:term = $TERM
    if l:term_prog ==# 'iTerm.app' && executable('imgcat')
        return 'imgcat ' . l:p
    endif
    if l:term_prog ==# 'WezTerm' && executable('wezterm')
        return 'wezterm imgcat ' . l:p
    endif
    if (l:term =~? 'kitty' || l:term_prog ==# 'ghostty' || l:term_prog ==# 'WezTerm')
                \ && executable('kitten')
        return 'kitten icat ' . l:p
    endif
    if l:term =~? 'kitty' && executable('kitty')
        return 'kitty +kitten icat ' . l:p
    endif
    if executable('img2sixel') && (l:term =~? 'sixel\|foot\|mlterm\|wezterm\|xterm-direct')
        return 'img2sixel ' . l:p
    endif
    if executable('chafa')
        return 'chafa --format=symbols ' . l:p
    endif
    return ''
endfunction
function! s:DocxRenderImageInTerm(path) abort
    let l:cmd = s:DocxTermImageCmd(a:path)
    if empty(l:cmd)
        return 0
    endif
    execute '!' . l:cmd
    return 1
endfunction
" Mặc định 'os': ảnh mở bằng app mặc định của hệ thống (Preview/xdg-open/
" Windows shell). Đặt 'term' nếu muốn render inline trong terminal hỗ trợ
" (kitty/wezterm/sixel/chafa) — lưu ý chế độ term dùng `:!` có thể lỗi
" "/dev/tty: device not configured" trên một số cấu hình GUI/embedded.
if !exists('g:docx_image_open_mode')
    let g:docx_image_open_mode = 'os'
endif
" ----------------------------------------------------------------------------
" s:DocxAttachmentNameAtLine(line_str): nếu dòng chứa marker đính kèm dạng
" "[📎 tên_file]", trả về tên file; ngược lại trả ''. Marker do
" :DocxInsertFile chèn (binary insertfile).
" ----------------------------------------------------------------------------
function! s:DocxAttachmentNameAtLine(line_str) abort
    " 📎 = U+1F4CE (decimal 128206). Match "[📎 <tên>]" — tên tới ký tự `]`.
    let l:m = matchlist(a:line_str, '\[\%(\%d128206\)\s*\([^]]\+\)\]')
    if empty(l:m)
        return ''
    endif
    return trim(l:m[1])
endfunction
" ----------------------------------------------------------------------------
" s:DocxOpenAttachment(name): mở file đính kèm theo tên. Tìm trong
" word/embeddings/<name> trước, rồi word/media/<name>. Extract ra /tmp rồi
" mở theo quy tắc s:DocxOpenExtractedFile (excel/docx -> tab vim,
" csv/txt -> vim, còn lại -> app hệ thống).
" ----------------------------------------------------------------------------
function! s:DocxOpenAttachment(name) abort
    for l:dir in ['word/embeddings/', 'word/media/']
        let l:entry = l:dir . a:name
        let l:result = s:DocxCmd('extractentry', l:entry)
        if !v:shell_error
            let l:path = get(l:result, 0, '')
            if !empty(l:path)
                call s:DocxOpenExtractedFile(l:path)
                return
            endif
        endif
    endfor
    echoerr 'Attachment not found in package: ' . a:name . ' (đã upload chưa? thử :DocxListZip)'
endfunction
" ----------------------------------------------------------------------------
" s:DocxOpenAtLine(line, seen): mở mọi media/đính kèm/OLE tại 1 dòng.
"   - line: số dòng buffer.
"   - seen: Dict para_id đã xử lý (tránh mở trùng cùng paragraph khi nó
"     trải nhiều dòng, vd table cell). Hàm tự cập nhật seen.
" Trả về số file đã mở từ dòng này. KHÔNG echoerr khi dòng không có gì
" (để dùng trong vòng lặp range mà không spam lỗi) — chỉ trả 0.
" ----------------------------------------------------------------------------
function! s:DocxOpenAtLine(line, seen) abort
    " 1. Marker đính kèm "[📎 tên]" trên dòng này?
    let l:attach = s:DocxAttachmentNameAtLine(getline(a:line))
    if !empty(l:attach)
        call s:DocxOpenAttachment(l:attach)
        return 1
    endif
    " 2. Media/OLE của paragraph chứa dòng này. Tránh trùng paragraph.
    let l:pid = s:DocxParaIdAtLine(a:line)
    if empty(l:pid) || has_key(a:seen, l:pid)
        return 0
    endif
    let a:seen[l:pid] = 1
    let l:result = s:DocxCmd('extract', l:pid)
    if v:shell_error
        " 'no extractable media' -> dòng không có gì để mở, bỏ qua im lặng.
        return 0
    endif
    let l:count = 0
    for l:path in l:result
        if empty(l:path)
            continue
        endif
        call s:DocxOpenExtractedFile(l:path)
        let l:count += 1
    endfor
    return l:count
endfunction
function! DocxOpenMedia() abort
    " Mở media/đính kèm/OLE tại dòng cursor hiện tại (Normal mode).
    let l:seen = {}
    let l:n = s:DocxOpenAtLine(line('.'), l:seen)
    if l:n == 0 && !DocxFollowLink(1)
        echo 'No link/image/object/attachment on this line'
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxOpenMediaRange(line1, line2): mở HÀNG LOẠT mọi media/đính kèm/OLE
" trong vùng [line1, line2] theo THỨ TỰ từ trên xuống (Visual mode). Mỗi
" paragraph chỉ mở 1 lần dù trải nhiều dòng. Báo tổng số file đã mở.
" ----------------------------------------------------------------------------
function! DocxOpenMediaRange(line1, line2) abort
    let l:seen = {}
    let l:total = 0
    let l:lo = a:line1 <= a:line2 ? a:line1 : a:line2
    let l:hi = a:line1 <= a:line2 ? a:line2 : a:line1
    " Lưu buffer + nội dung dòng vùng chọn TRƯỚC vòng lặp. Lý do: mở
    " excel/docx sẽ `tabnew` sang buffer khác, làm getline()/DocxParaIdAtLine
    " đọc nhầm buffer. Ta đọc trước toàn bộ dòng cần xử lý + para_id, rồi
    " mới mở; nếu mở làm chuyển tab thì quay lại buffer gốc trước khi xử lý
    " dòng kế.
    let l:home_buf = bufnr('%')
    let l:home_win = win_getid()
    let l:ln = l:lo
    while l:ln <= l:hi
        " Đảm bảo đang ở buffer gốc trước khi đọc/xử lý dòng này.
        if bufnr('%') != l:home_buf
            if win_gotoid(l:home_win) == 0
                " Window gốc mất (hiếm) -> nhảy buffer trực tiếp.
                execute 'buffer ' . l:home_buf
            endif
        endif
        let l:total += s:DocxOpenAtLine(l:ln, l:seen)
        let l:ln += 1
    endwhile
    " Quay về buffer gốc khi xong (nếu lần mở cuối nhảy tab).
    if bufnr('%') != l:home_buf && win_gotoid(l:home_win) == 0
        execute 'buffer ' . l:home_buf
    endif
    if l:total == 0
        echo 'No image/object/attachment in selection'
    else
        echo 'Opened ' . l:total . ' file(s) from selection'
    endif
endfunction
" ----------------------------------------------------------------------------
" s:DocxOpenCmd(line1, line2, range): dispatcher cho :DocxOpen.
"   - range == 0 (không có range, vd :DocxOpen): mở dòng cursor.
"   - range > 0 (có range, vd :'<,'>DocxOpen hoặc :5,10DocxOpen): mở hàng loạt.
" ----------------------------------------------------------------------------
function! s:DocxOpenCmd(line1, line2, range) abort
    if a:range == 0
        call DocxOpenMedia()
    else
        call DocxOpenMediaRange(a:line1, a:line2)
    endif
endfunction
" ----------------------------------------------------------------------------
" s:DocxOpenTextSafe(path): mở 1 file text/code trong tab Vim mới với
" modeline TẮT. Lý do bảo mật: file đính kèm có thể không đáng tin và chứa
" modeline (vd dòng "/* vim: set ... */") — Vim sẽ thực thi 1 số lệnh từ
" modeline khi mở, là vector tấn công. Tắt 'modeline' global trong lúc đọc
" (modeline xử lý lúc load file), rồi khôi phục; set thêm nomodeline cục bộ.
" ----------------------------------------------------------------------------
function! s:DocxOpenTextSafe(path) abort
    let l:save_ml = &modeline
    set nomodeline
    try
        execute '$tabnew ' . fnameescape(a:path)
        setlocal nomodeline
    finally
        let &modeline = l:save_ml
    endtry
endfunction
" ----------------------------------------------------------------------------
" s:DocxOpenExtractedFile(path): mở 1 file đã extract ra /tmp theo quy tắc:
"   - File Excel + có Excel plugin -> mở trong 1 tab Vim khác.
"   - Ảnh + g:docx_image_open_mode == 'term' -> thử render inline terminal.
"   - Còn lại (mặc định) -> mở bằng app mặc định của hệ thống.
" Dùng chung cho DocxOpenMedia (gx / :DocxOpen) và DocxOpenFile.
" ----------------------------------------------------------------------------
function! s:DocxOpenExtractedFile(path) abort
    let l:fname = fnamemodify(a:path, ':t')
    " Excel -> tab Vim khác (nếu Excel plugin có sẵn).
    if s:DocxHasXlsxPlugin() && s:DocxIsExcelFile(a:path)
        execute '$tabnew ' . fnameescape(a:path)
        echo 'Opened in Vim tab: ' . l:fname . ' (' . a:path . ')'
        return
    endif
    " DOCX -> tab Vim khác. Plugin này tự render qua autocmd BufReadCmd
    " *.docx, nên mở file .docx trong tab mới sẽ hiển thị như 1 doc editable.
    if s:DocxIsDocxFile(a:path)
        execute '$tabnew ' . fnameescape(a:path)
        echo 'Opened in Vim tab (DOCX): ' . l:fname . ' (' . a:path . ')'
        return
    endif
    " File text/code -> mở thẳng bằng Vim trong tab mới. RISK: file đính kèm
    " có thể không đáng tin và chứa modeline độc (vd 'vim: set ...') thực thi
    " lệnh khi mở. Tắt modeline khi đọc để chặn (s:DocxOpenTextSafe).
    if s:DocxIsVimTextFile(a:path)
        call s:DocxOpenTextSafe(a:path)
        echo 'Opened in Vim tab: ' . l:fname . ' (' . a:path . ')'
        return
    endif
    " Ảnh + chế độ 'term' (opt-in) -> thử inline terminal render.
    if s:DocxIsImageFile(a:path) && g:docx_image_open_mode ==# 'term'
        if s:DocxRenderImageInTerm(a:path)
            echo l:fname . ' (' . a:path . ')'
            return
        endif
        echoerr 'Terminal inline image failed. Set g:docx_image_open_mode = "os" to use the system viewer.'
        return
    endif
    " Mặc định (PDF, DOC, RTF, ODT, âm thanh, video, nén, ảnh...): mở bằng
    " app mặc định của hệ thống.
    " File đính kèm lạ (.command, .terminal, .jar, .app...) có thể chạy lệnh:
    " chỉ mở thẳng các loại dữ liệu quen thuộc, còn lại hỏi trước.
    if a:path !~? '\.\(png\|jpe\?g\|gif\|webp\|bmp\|tiff\?\|emf\|wmf\|pdf\|doc\|rtf\|odt\|ods\|odp\|xls\|ppt\|pptx\|mp3\|wav\|m4a\|mp4\|mov\|avi\|mkv\|zip\)$'
                \ && confirm('"' . l:fname . '" may run code. Open with the system app?', "&Yes\n&No", 2) != 1
        echo 'Not opened: ' . a:path
        return
    endif
    let l:opener = s:DocxSystemOpenCmd()
    if has('win32') || has('win64')
        silent! call system(l:opener . ' ' . shellescape(a:path))
    else
        call system(l:opener . ' ' . shellescape(a:path) . ' &')
    endif
    echo 'Opened: ' . l:fname . ' (' . a:path . ')'
endfunction
" ----------------------------------------------------------------------------
" DocxListZip(): liệt kê toàn bộ file (entry) có trong zip DOCX, hiển thị
" trong 1 scratch buffer (size + path), tương tự `unzip -l`.
" ----------------------------------------------------------------------------
function! DocxListZip() abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:result = s:DocxCmd('listzip')
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    " Cache danh sách entry path (không kèm size) cho completion của
    " :DocxOpenFile.
    let b:docx_zip_entries = []
    let l:display = []
    for l:line in l:result
        let l:parts = split(l:line, "\t")
        if len(l:parts) != 2
            continue
        endif
        call add(b:docx_zip_entries, l:parts[1])
        call add(l:display, printf('%10s  %s', l:parts[0], l:parts[1]))
    endfor
    " Hiển thị trong scratch buffer riêng (split ngang dưới).
    botright new
    setlocal buftype=nofile bufhidden=wipe noswapfile nobuflisted
    " setline TRƯỚC khi khóa nomodifiable (nếu khóa trước sẽ lỗi
    " "Cannot make changes, 'modifiable' is off").
    call setline(1, ['Size (bytes)   Entry path in DOCX zip', repeat('-', 50)] + l:display)
    setlocal nomodified
    setlocal nomodifiable
    resize 12
endfunction
" ----------------------------------------------------------------------------
" DocxOpenFileComplete(): Tab completion cho :DocxOpenFile, dùng cache
" b:docx_zip_entries (set bởi :DocxListZip). Nếu chưa từng gọi DocxListZip,
" tự động gọi binary 1 lần để build cache.
" ----------------------------------------------------------------------------
function! DocxOpenFileComplete(A, L, P) abort
    if !exists('b:docx_zip_entries')
        if !exists('b:docx_file')
            return []
        endif
        let l:result = s:DocxCmd('listzip')
        if v:shell_error
            return []
        endif
        let b:docx_zip_entries = []
        for l:line in l:result
            let l:parts = split(l:line, "\t")
            if len(l:parts) == 2
                call add(b:docx_zip_entries, l:parts[1])
            endif
        endfor
    endif
    return filter(copy(b:docx_zip_entries), 'v:val =~? a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxOpenFile(entry_name): extract 1 entry bất kỳ trong zip DOCX ra /tmp
" rồi mở bằng ứng dụng mặc định OS. Nếu là file Excel VÀ Excel plugin có
" sẵn -> mở trong 1 tab Vim khác (giống cách media Excel hiện tại mở).
" ----------------------------------------------------------------------------
function! DocxOpenFile(entry_name) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:entry = trim(a:entry_name)
    if empty(l:entry)
        echoerr 'Usage: :DocxOpenFile <entry-path-in-zip>'
        return
    endif
    let l:result = s:DocxCmd('extractentry', l:entry)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    let l:path = get(l:result, 0, '')
    if empty(l:path)
        echoerr 'Extract produced no output'
        return
    endif
    call s:DocxOpenExtractedFile(l:path)
endfunction
" ----------------------------------------------------------------------------
" s:DocxUploadAcceptPattern(): regex (very magic-free) khớp các extension
" file được chấp nhận upload. Dùng chung cho completion + lọc batch glob.
" ----------------------------------------------------------------------------
function! s:DocxUploadAcceptPattern() abort
    return '\.\(' .
                \ 'png\|jpg\|jpeg\|gif\|bmp\|webp\|tif\|tiff\|svg\|' .
                \ 'xlsx\|xlsm\|xls\|ods\|csv\|tsv\|' .
                \ 'docx\|doc\|odt\|rtf\|pdf\|txt\|md\|markdown\|' .
                \ 'mp3\|wav\|ogg\|flac\|m4a\|aac\|' .
                \ 'mp4\|mov\|avi\|mkv\|webm\|wmv\|' .
                \ 'zip\|rar\|7z\|gz\|tar\|' .
                \ 'log\|rst\|adoc\|org\|tex\|json\|yaml\|yml\|toml\|ini\|cfg\|conf\|env\|properties\|' .
                \ 'xml\|html\|htm\|css\|scss\|less\|js\|jsx\|ts\|tsx\|mjs\|cjs\|' .
                \ 'py\|rb\|rs\|go\|c\|h\|cpp\|cc\|cxx\|hpp\|hh\|java\|kt\|kts\|swift\|mm\|php\|pl\|pm\|' .
                \ 'sh\|bash\|zsh\|fish\|vim\|lua\|sql\|r\|jl\|dart\|scala\|clj\|ex\|exs\|erl\|hs\|ml\|mli\|fs\|vb\|cs\|' .
                \ 'gradle\|bat\|ps1\|ipynb\|diff\|patch' .
                \ '\)$'
endfunction
" ----------------------------------------------------------------------------
" DocxUpload(src_path): thêm file từ hệ thống vào package DOCX. Hỗ trợ:
"   - 1 file:     :DocxUpload ~/anh.png
"   - wildcard:   :DocxUpload ~/folder/*        (mọi file accept trong folder)
"   - thư mục:    :DocxUpload ~/folder           (tự coi như folder/*)
"   - glob khác:  :DocxUpload ~/folder/*.png     (chỉ png)
" Khi nhiều file -> upload lần lượt, bỏ qua file không accept, báo tổng kết.
" ----------------------------------------------------------------------------
function! DocxUpload(src_path) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:raw = trim(a:src_path)
    if empty(l:raw)
        echoerr 'Usage: :DocxUpload <path | glob | folder>'
        return
    endif
    " Chỉ mở rộng ~ ở đầu path (home dir), KHÔNG để expand() tự glob
    " wildcard (nếu dùng expand() trên path có '*' nó sẽ tự nối nhiều file
    " thành 1 chuỗi nhiều dòng -> hỏng glob/isdirectory phía dưới).
    let l:p = l:raw
    if l:p ==# '~' || l:p =~# '^\~/'
        let l:p = fnamemodify('~', ':p:h') . strpart(l:p, 1)
    endif
    " Thư mục -> thêm /* để lấy toàn bộ file con.
    if isdirectory(l:p)
        let l:p = substitute(l:p, '/\=$', '/*', '')
    endif
    let l:expanded = l:p
    " glob() expand wildcard thành danh sách path (list). File đơn không
    " wildcard -> trả chính nó nếu tồn tại.
    let l:matches = glob(l:expanded, 0, 1)
    if empty(l:matches) && filereadable(l:expanded)
        let l:matches = [l:expanded]
    endif
    if empty(l:matches)
        " Chẩn đoán: path sai vs thư mục rỗng.
        let l:dir = l:expanded =~# '/\*\+$'
                    \ ? substitute(l:expanded, '/\*\+$', '', '')
                    \ : fnamemodify(l:expanded, ':h')
        if !empty(l:dir) && !isdirectory(l:dir) && !filereadable(l:expanded)
            echoerr 'Đường dẫn không tồn tại: ' . l:expanded . ' (có thể gõ nhầm path)'
        else
            echoerr 'Không có file khớp / thư mục rỗng: ' . l:expanded
        endif
        return
    endif

    let l:pat = s:DocxUploadAcceptPattern()
    " Lọc trước: chỉ giữ file (không phải dir, readable). Phân loại accept
    " để báo cáo; nhưng việc kiểm extension hỗ trợ để binary quyết (uploadmany
    " tự SKIP). Ở đây ta vẫn lọc readable + bỏ thư mục.
    let l:files = []
    let l:skipped_unsupported = []
    for l:f in l:matches
        if isdirectory(l:f) || !filereadable(l:f)
            continue
        endif
        if l:f !~? l:pat
            call add(l:skipped_unsupported, fnamemodify(l:f, ':t'))
            continue
        endif
        call add(l:files, l:f)
    endfor

    if empty(l:files)
        if !empty(l:skipped_unsupported)
            echo 'Không upload được: ' . len(l:skipped_unsupported)
                        \ . ' file không thuộc định dạng hỗ trợ'
        else
            echo 'Không có file hợp lệ để upload'
        endif
        return
    endif

    " 1 file -> dùng 'upload' đơn (báo gọn). Nhiều file -> 'uploadmany' để
    " chỉ mở+ghi lại zip MỘT lần (nhanh hơn nhiều với hàng trăm ảnh).
    if len(l:files) == 1
        let l:result = s:DocxCmd('upload', l:files[0])
        unlet! b:docx_zip_entries
        if v:shell_error
            echoerr join(l:result, "\n")
            return
        endif
        echo 'Uploaded into DOCX as: ' . get(l:result, 0, fnamemodify(l:files[0], ':t'))
        return
    endif

    " Ghi danh sách path ra file tạm, gọi uploadmany.
    let l:tmp = tempname()
    call writefile(l:files, l:tmp)
    let l:result = s:DocxCmd('uploadmany', l:tmp)
    call delete(l:tmp)
    unlet! b:docx_zip_entries
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    " Parse report: mỗi dòng "OK\t...", "SKIP\t...", "ERR\t...".
    let l:ok = 0
    let l:skip = 0
    let l:err = 0
    let l:err_names = []
    for l:line in l:result
        if l:line =~# '^OK\t'
            let l:ok += 1
        elseif l:line =~# '^SKIP\t'
            let l:skip += 1
        elseif l:line =~# '^ERR\t'
            let l:err += 1
            call add(l:err_names, split(l:line, "\t")[1])
        endif
    endfor
    let l:skip += len(l:skipped_unsupported)
    let l:msg = 'Upload: ' . l:ok . ' thành công'
    if l:skip > 0
        let l:msg .= ', ' . l:skip . ' bỏ qua (không hỗ trợ)'
    endif
    if l:err > 0
        let l:msg .= ', ' . l:err . ' lỗi'
    endif
    echo l:msg
    if l:err > 0
        echohl WarningMsg
        echom 'Lỗi: ' . join(l:err_names, ', ')
        echohl None
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxUploadComplete(): completion cho :DocxUpload — gợi ý file hệ thống
" (lọc chỉ hiện file accept + thư mục để duyệt sâu hơn).
" ----------------------------------------------------------------------------
function! DocxUploadComplete(A, L, P) abort
    let l:candidates = getcompletion(a:A, 'file')
    let l:pat = s:DocxUploadAcceptPattern()
    return filter(l:candidates, 'isdirectory(v:val) || v:val =~? l:pat')
endfunction
" ----------------------------------------------------------------------------
" s:DocxPackageFiles(): trả về list mọi file trong word/media/ và
" word/embeddings/ (chỉ basename). Dùng cho completion :DocxInsertFile.
" ----------------------------------------------------------------------------
function! s:DocxPackageFiles() abort
    if !exists('b:docx_file')
        return []
    endif
    let l:result = s:DocxCmd('listzip')
    if v:shell_error
        return []
    endif
    let l:files = []
    for l:line in l:result
        let l:parts = split(l:line, "\t")
        if len(l:parts) != 2
            continue
        endif
        let l:entry = l:parts[1]
        if l:entry =~? '^word/\(media\|embeddings\)/.\+'
            call add(l:files, fnamemodify(l:entry, ':t'))
        endif
    endfor
    return l:files
endfunction
" ----------------------------------------------------------------------------
" s:DocxIsImageName(name): true nếu tên file là ảnh (theo extension).
" ----------------------------------------------------------------------------
function! s:DocxIsImageName(name) abort
    return a:name =~? '\.\(png\|jpg\|jpeg\|gif\|bmp\|webp\|tif\|tiff\)$'
endfunction
" ----------------------------------------------------------------------------
" DocxInsertFileComplete(): completion cho :DocxInsertFile — gợi ý tên
" file có sẵn trong word/media/ + word/embeddings/.
" ----------------------------------------------------------------------------
function! DocxInsertFileComplete(A, L, P) abort
    return filter(s:DocxPackageFiles(), 'v:val =~? a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxInsertFile(args): chèn 1 file đính kèm (CÓ SẴN trong package) vào
" paragraph tại cursor. Cú pháp: :DocxInsertFile <tên_file> [width_cm]
"   - Nếu là ẢNH: chèn inline image thật (width_cm = chiều rộng cm, mặc
"     định 10; chiều cao tự co theo tỉ lệ).
"   - Nếu là FILE KHÁC (pdf/docx/excel/zip/...): chèn marker "[📎 tên]"
"     vào doc (an toàn, không đụng OLE). gx/:DocxOpen trên dòng đó để mở.
" ----------------------------------------------------------------------------
function! DocxInsertFile(args) abort
    if !s:DocxFlush()
        return
    endif
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:pid = s:DocxParaIdAtCursor()
    if empty(l:pid)
        echoerr 'Cursor not on a paragraph (di chuyển con trỏ tới đoạn muốn chèn)'
        return
    endif
    let l:parts = split(trim(a:args))
    if empty(l:parts)
        echoerr 'Usage: :DocxInsertFile <file-name> [width_cm (chỉ cho ảnh)]'
        return
    endif
    " Phần tử cuối nếu là số -> width (chỉ dùng khi là ảnh). Còn lại ghép
    " làm tên file (hỗ trợ tên có khoảng trắng).
    let l:width = '10'
    let l:name = ''
    if len(l:parts) >= 2 && l:parts[-1] =~# '^\d\+\(\.\d\+\)\=$'
        let l:width = l:parts[-1]
        let l:name = join(l:parts[0:-2], ' ')
    else
        let l:name = join(l:parts, ' ')
    endif
    if s:DocxIsImageName(l:name)
        " Ảnh -> chèn inline image thật.
        let l:result = s:DocxCmd('insertimage', l:pid, l:name, l:width)
        if v:shell_error
            echoerr join(l:result, "\n")
            return
        endif
        call s:DocxLoadIntoBuffer(l:result)
        set nomodified
        echo 'Inserted image ' . l:name . ' (' . l:width . 'cm) into ' . l:pid
    else
        " File khác -> chèn marker đính kèm (an toàn).
        let l:result = s:DocxCmd('insertfile', l:pid, l:name)
        if v:shell_error
            echoerr join(l:result, "\n")
            return
        endif
        call s:DocxLoadIntoBuffer(l:result)
        set nomodified
        echo 'Inserted attachment marker [📎 ' . l:name . '] into ' . l:pid . ' (dùng gx để mở)'
    endif
endfunction
" ----------------------------------------------------------------------------
" s:DocxEmbeddableOOXML(): list file docx/xlsx/xlsm trong word/embeddings/
" (basename) — nguồn cho :DocxInsertOLE.
" ----------------------------------------------------------------------------
function! s:DocxEmbeddableOOXML() abort
    if !exists('b:docx_file')
        return []
    endif
    let l:result = s:DocxCmd('listzip')
    if v:shell_error
        return []
    endif
    let l:files = []
    for l:line in l:result
        let l:parts = split(l:line, "\t")
        if len(l:parts) == 2 && l:parts[1] =~? '^word/embeddings/.\+\.\(docx\|xlsx\|xlsm\)$'
            call add(l:files, fnamemodify(l:parts[1], ':t'))
        endif
    endfor
    return l:files
endfunction
function! DocxInsertOLEComplete(A, L, P) abort
    return filter(s:DocxEmbeddableOOXML(), 'v:val =~? a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxInsertOLE(name): chèn OLE embedded object (docx/xlsx/xlsm CÓ SẴN
" trong word/embeddings/) vào paragraph tại cursor, hiển thị dạng icon.
" Mở được bằng double-click trong Word thật. Cú pháp: :DocxInsertOLE <tên>
" ----------------------------------------------------------------------------
function! DocxInsertOLE(name) abort
    if !s:DocxFlush()
        return
    endif
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:pid = s:DocxParaIdAtCursor()
    if empty(l:pid)
        echoerr 'Cursor not on a paragraph'
        return
    endif
    let l:nm = trim(a:name)
    if empty(l:nm)
        echoerr 'Usage: :DocxInsertOLE <docx-or-xlsx-name>'
        return
    endif
    if l:nm !~? '\.\(docx\|xlsx\|xlsm\)$'
        echoerr 'OLE embed chỉ hỗ trợ docx/xlsx/xlsm'
        return
    endif
    let l:result = s:DocxCmd('insertole', l:pid, l:nm)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    echo 'Inserted OLE object ' . l:nm . ' into ' . l:pid
endfunction
" ----------------------------------------------------------------------------
" DocxReplaceImage(args): thay 1 ảnh trong word/media/ bằng ảnh mới từ disk.
" Cú pháp: :DocxReplaceImage <tên_ảnh_đích> <đường_dẫn_ảnh_mới>
" GHI ĐÈ bytes, giữ tên + document.xml -> an toàn, ảnh mới hiển thị ngay.
" ----------------------------------------------------------------------------
function! DocxReplaceImage(args) abort
    if !s:DocxFlush()
        return
    endif
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:parts = split(trim(a:args))
    if len(l:parts) < 2
        echoerr 'Usage: :DocxReplaceImage <target-image-name> <new-image-path>'
        return
    endif
    " Phần tử ĐẦU = tên ảnh đích trong media; PHẦN CÒN LẠI = đường dẫn ảnh
    " mới (ghép lại, hỗ trợ path có khoảng trắng).
    let l:target = l:parts[0]
    let l:src = expand(join(l:parts[1:], ' '))
    if !filereadable(l:src)
        echoerr 'New image not found or not readable: ' . l:src
        return
    endif
    let l:result = s:DocxCmd('replaceimage', l:target, l:src)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    echo 'Replaced image ' . l:target . ' with ' . fnamemodify(l:src, ':t')
endfunction
function! DocxReplaceImageComplete(A, L, P) abort
    " Completion phần đầu: gợi ý ảnh trong media. (Phần path thứ 2 user tự gõ.)
    return filter(s:DocxPackageFiles(), 'v:val =~? a:A')
endfunction
" ----------------------------------------------------------------------------
" DocxResizeImage(args): chỉnh kích thước ảnh inline tại paragraph cursor.
" Cú pháp:
"   :DocxResizeImage fit          -> to ngang vùng nội dung trang
"   :DocxResizeImage width 12     -> rộng 12cm, cao tự co theo tỉ lệ
"   :DocxResizeImage height 8     -> cao 8cm, rộng tự co theo tỉ lệ
" ----------------------------------------------------------------------------
function! DocxResizeImage(args, ...) abort
    if !s:DocxFlush()
        return
    endif
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    " Range info (từ command): a:1=line1, a:2=line2, a:3=range (0 nếu không
    " có range). Nếu có range -> gom MỌI para_id trong vùng để resize tất cả
    " ảnh được chọn; ngược lại -> chỉ paragraph tại cursor.
    let l:has_range = a:0 >= 3 && a:3 > 0
    let l:pids = []
    if l:has_range
        let l:seen = {}
        let l:lo = a:1 <= a:2 ? a:1 : a:2
        let l:hi = a:1 <= a:2 ? a:2 : a:1
        let l:ln = l:lo
        while l:ln <= l:hi
            let l:pid = s:DocxParaIdAtLine(l:ln)
            if !empty(l:pid) && !has_key(l:seen, l:pid)
                let l:seen[l:pid] = 1
                call add(l:pids, l:pid)
            endif
            let l:ln += 1
        endwhile
    else
        let l:pid = s:DocxParaIdAtCursor()
        if !empty(l:pid)
            call add(l:pids, l:pid)
        endif
    endif
    if empty(l:pids)
        echoerr 'Không tìm thấy paragraph nào (đặt con trỏ/chọn vùng có ảnh)'
        return
    endif

    let l:parts = split(trim(a:args))
    if empty(l:parts)
        echoerr 'Usage: :DocxResizeImage fit | width <cm> | height <cm>'
        return
    endif
    let l:mode = tolower(l:parts[0])
    if index(['fit', 'width', 'height'], l:mode) < 0
        echoerr 'Mode phải là: fit | width | height'
        return
    endif
    let l:value = ''
    if l:mode !=# 'fit'
        if len(l:parts) < 2
            echoerr 'Mode "' . l:mode . '" cần giá trị cm. Vd: :DocxResizeImage ' . l:mode . ' 12'
            return
        endif
        let l:value = l:parts[1]
    endif
    " Truyền danh sách para_id phân tách bằng dấu phẩy (binary resize tất cả
    " ảnh inline trong mọi paragraph đó).
    let l:result = s:DocxCmd('resizeimage', join(l:pids, ','), l:mode, l:value)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    let l:scope = len(l:pids) > 1 ? (len(l:pids) . ' đoạn') : l:pids[0]
    if l:mode ==# 'fit'
        echo 'Resized images to page width (' . l:scope . ')'
    else
        echo 'Resized images: ' . l:mode . ' = ' . l:value . 'cm (' . l:scope . ')'
    endif
endfunction
function! DocxResizeImageComplete(A, L, P) abort
    " Completion mode ở từ đầu tiên.
    let l:line_parts = split(a:L)
    " Nếu đang gõ từ đầu tiên (mode) -> gợi ý mode.
    if len(l:line_parts) <= 1 || (len(l:line_parts) == 2 && a:L !~# '\s$')
        return filter(['fit', 'width', 'height'], 'v:val =~? a:A')
    endif
    return []
endfunction
" ----------------------------------------------------------------------------
" DocxDeleteFile(entry): xóa 1 file trong package — CHỈ file chưa được đính
" kèm/tham chiếu. Binary sẽ từ chối nếu file đang được dùng (an toàn).
" Cú pháp: :DocxDeleteFile <tên_file_hoặc_entry>
" ----------------------------------------------------------------------------
function! DocxDeleteFile(entry) abort
    if !exists('b:docx_file')
        echoerr 'This buffer is not a DOCX file'
        return
    endif
    let l:e = trim(a:entry)
    if empty(l:e)
        echoerr 'Usage: :DocxDeleteFile <file-name-or-entry>'
        return
    endif
    " Xác nhận trước khi xóa (thao tác ghi đè file gốc).
    if confirm('Xóa file "' . l:e . '" khỏi package?', "&Có\n&Không", 2) != 1
        echo 'Đã hủy.'
        return
    endif
    if !s:DocxFlush()
        return
    endif
    let l:result = s:DocxCmd('deletefile', l:e)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    unlet! b:docx_zip_entries
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    echo 'Đã xóa: ' . l:e
endfunction
function! DocxDeleteFileComplete(A, L, P) abort
    return filter(s:DocxPackageFiles(), 'v:val =~? a:A')
endfunction
" ----------------------------------------------------------------------------
" LIST OPERATIONS
" ----------------------------------------------------------------------------
function! s:DocxListInfoAtLine(line) abort
    if !exists('b:docx_list_info')
        return [0, 0]
    endif
    for l:item in b:docx_list_info
        if l:item[0] == a:line
            return [1, l:item[1]]
        endif
    endfor
    return [0, 0]
endfunction
function! s:DocxIsLineEmpty(line) abort
    let l:text = getline(a:line)
    let l:stripped = substitute(l:text, '^\s*', '', '')
    let l:stripped = substitute(l:stripped, '^[├┊]\s*', '', '')
    let l:stripped = substitute(l:stripped, '^#\+\s*', '', '')
    let l:stripped = substitute(l:stripped, '^•\s*', '', '')
    let l:stripped = substitute(l:stripped, '^\d\+\.\s*', '', '')
    return empty(l:stripped)
endfunction
" ----------------------------------------------------------------------------
" DocxListAdd(): chèn 1 dòng list mới ngay SAU paragraph tại cursor.
" ----------------------------------------------------------------------------
function! DocxListAdd() abort
    call s:DocxListAddImpl('after')
endfunction
" ----------------------------------------------------------------------------
" DocxListAddBefore(): chèn paragraph mới NGAY TRƯỚC paragraph tại cursor.
" Dùng cho mapping `O` (Shift-O).
" ----------------------------------------------------------------------------
function! DocxListAddBefore() abort
    call s:DocxListAddImpl('before')
endfunction
function! s:DocxListAddImpl(position) abort
    if !s:DocxFlush()
        return
    endif
    let l:pid = s:DocxParaIdAtCursor()
    if empty(l:pid)
        echoerr 'Cursor not on a paragraph'
        return
    endif
    let l:current_line = line('.')
    let l:result = s:DocxCmd('listadd', l:pid, a:position)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
    " Cursor vị trí dòng mới:
    " - after  -> dòng kế tiếp (current+1)
    " - before -> dòng hiện tại (paragraph mới chèn vào VỊ TRÍ này, paragraph
    "             cũ bị đẩy xuống current+1)
    let l:new_line = a:position ==# 'before' ? l:current_line : l:current_line + 1
    if l:new_line > line('$')
        let l:new_line = line('$')
    endif
    call cursor(l:new_line, 1)
    " Vị trí cursor trong Insert mode:
    " - Nếu dòng mới là dòng table (bắt đầu bằng `│`): đặt cursor SAU
    "   `│ ` đầu — TRONG cell 0, tránh chèn text sau border `│` cuối làm
    "   vỡ bảng.
    " - Dòng thường: đi cuối dòng (text input bình thường).
    let l:line_str = getline(l:new_line)
    if l:line_str =~# '^│'
        " `│` = 3 bytes UTF-8, space = 1 byte. byteidx(line, 2) = byte
        " offset sau "│ " (2 ký tự đầu). +1 để cursor đứng ngay đầu cell text.
        call cursor(l:new_line, byteidx(l:line_str, 2) + 1)
        startinsert
    else
        normal! $
        startinsert!
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxListDel(): xoá paragraph tại cursor + reload buffer.
" ----------------------------------------------------------------------------
" Paragraph của ô dưới con trỏ (bảng lồng: dòng thuộc đúng ô đang đứng).
function! s:DocxCellParaAtCursor() abort
    if getline('.') !~# '^│'
        return ''
    endif
    let l:col = strchars(strpart(getline('.'), 0, col('.') - 1)) + 1
    for l:c in get(b:, 'docx_cells', [])
        if str2nr(l:c[0]) == line('.') && str2nr(l:c[2]) <= l:col && l:col <= str2nr(l:c[3])
            return l:c[4]
        endif
    endfor
    return s:DocxParaIdAtCursor()
endfunction
" :DocxRowAdd [above|below]  /  :DocxRowDel   (ghi file ngay)
function! s:DocxRow(mode, ...) abort
    if !exists('b:docx_file') || !s:DocxFlush()
        return
    endif
    let l:pid = s:DocxCellParaAtCursor()
    if empty(l:pid)
        echoerr 'Put the cursor inside a table row'
        return
    endif
    if a:mode ==# 'rowdel' && confirm('Delete this table row and write the file?', "&Yes\n&No", 2) != 1
        return
    endif
    let l:result = call('s:DocxCmd', [a:mode, l:pid] + a:000)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    if s:DocxLoadIntoBuffer(l:result)
        set nomodified
        echo a:mode ==# 'rowadd' ? 'Row added' : 'Row deleted'
        call s:DocxWarnTracking()
    endif
endfunction
function! DocxRowAdd(where) abort
    call s:DocxRow('rowadd', a:where ==# 'above' ? 'above' : 'below')
endfunction
function! DocxRowDel() abort
    call s:DocxRow('rowdel')
endfunction
function! DocxRowComplete(A, L, P) abort
    return filter(['above', 'below'], 'v:val =~? "^" . a:A')
endfunction
function! DocxListDel() abort
    if !s:DocxFlush()
        return
    endif
    let l:pid = s:DocxParaIdAtCursor()
    if empty(l:pid)
        echoerr 'Cursor not on a paragraph'
        return
    endif
    let l:result = s:DocxCmd('listdel', l:pid)
    if v:shell_error
        echoerr join(l:result, "\n")
        return
    endif
    call s:DocxLoadIntoBuffer(l:result)
    set nomodified
endfunction
" ----------------------------------------------------------------------------
" DocxSmartTab(delta, line1, line2): Tab/Shift-Tab logic thông minh.
" ----------------------------------------------------------------------------
function! DocxSmartTab(delta, line1, line2) abort
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    if empty(l:ids)
        return
    endif
    let l:list_pids = {}
    if exists('b:docx_list_info') && exists('b:docx_para_map')
        for l:li in b:docx_list_info
            let l:pid = get(b:docx_para_by_line, l:li[0], '')
            if !empty(l:pid)
                let l:list_pids[l:pid] = 1
            endif
        endfor
    endif
    let l:list_ids = []
    let l:nonlist_ids = []
    for l:pid in l:ids
        if get(l:list_pids, l:pid, 0)
            call add(l:list_ids, l:pid)
        else
            call add(l:nonlist_ids, l:pid)
        endif
    endfor
    if !empty(l:nonlist_ids)
        call s:DocxRunStyleCmd('indent', l:nonlist_ids, a:delta)
    endif
    if !empty(l:list_ids)
        call s:DocxRunStyleCmd('ilvl', l:list_ids, a:delta)
    endif
    echo 'Tab applied: list=' . len(l:list_ids) . ' non-list=' . len(l:nonlist_ids)
endfunction
" ----------------------------------------------------------------------------
" DocxListSmartEnter(): logic Enter trong list item.
" ----------------------------------------------------------------------------
function! DocxListSmartEnter() abort
    if !s:DocxFlush()
        return
    endif
    let l:line = line('.')
    let [l:is_list, l:ilvl] = s:DocxListInfoAtLine(l:line)
    if !l:is_list
        call DocxListAdd()
        return
    endif
    if s:DocxIsLineEmpty(l:line)
        let l:pid = s:DocxParaIdAtCursor()
        if l:ilvl > 0
            call s:DocxRunStyleCmd('ilvl', [l:pid], '-1')
        else
            let l:result = s:DocxCmd('listexit', l:pid)
            if v:shell_error
                echoerr join(l:result, "\n")
                return
            endif
            call s:DocxLoadIntoBuffer(l:result)
            set nomodified
        endif
        call cursor(l:line, 1)
        startinsert!
    else
        call DocxListAdd()
    endif
endfunction
" ----------------------------------------------------------------------------
" DocxDebug(line1, line2): debug helper.
" ----------------------------------------------------------------------------
function! DocxDebug(line1, line2) abort
    echo '--- DocxDebug ---'
    echo 'line1=' . a:line1 . ' line2=' . a:line2
    echo "mark '< : " . string(getpos("'<"))
    echo "mark '> : " . string(getpos("'>"))
    echo 'visualmode(): ' . string(visualmode())
    if exists('b:docx_para_map')
        echo 'paramap size: ' . len(b:docx_para_map)
        echo 'first 3 entries: ' . string(b:docx_para_map[0:2])
    else
        echo 'paramap: NOT SET (buffer not loaded?)'
    endif
    let l:ids = s:DocxResolveTargetParas(a:line1, a:line2)
    echo 'resolved paragraphs: ' . string(l:ids)
endfunction
" ============================================================================
" USER-FACING
" ============================================================================
command! DocxBuild call DocxBuild()
command! DocxSave call DocxSave()
command! -range DocxBold call DocxBold(<line1>, <line2>)
command! -range DocxItalic call DocxItalic(<line1>, <line2>)
command! -range DocxUnderline call DocxUnderline(<line1>, <line2>)
command! -range DocxStrike call DocxStrike(<line1>, <line2>)
command! -range DocxSuper call DocxSuper(<line1>, <line2>)
command! -range DocxSub call DocxSub(<line1>, <line2>)
command! -range -nargs=1 DocxSize call DocxSize(<q-args>, <line1>, <line2>)
command! -range -nargs=1 -complete=customlist,DocxColorComplete DocxColor
            \ call DocxColor(<q-args>, <line1>, <line2>)
command! -range -nargs=1 -complete=customlist,DocxHighlightComplete DocxHighlight
            \ call DocxHighlight(<q-args>, <line1>, <line2>)
command! -range -nargs=1 -complete=customlist,DocxFontComplete DocxFont
            \ call DocxFont(<q-args>, <line1>, <line2>)
command! -range -nargs=1 -complete=customlist,DocxAlignComplete DocxAlign
            \ call DocxAlign(<q-args>, <line1>, <line2>)
command! -range -nargs=1 DocxIndent call DocxIndent(<q-args>, <line1>, <line2>)
command! -bar -nargs=? -complete=customlist,DocxPartComplete DocxHeader call DocxHeader(<q-args>)
command! -bar -nargs=1 -complete=customlist,DocxChangesComplete DocxChanges call DocxChanges(<q-args>)
command! -bar -nargs=? DocxUpdateFields call DocxUpdateFields(<q-args>)
command! -nargs=? -complete=customlist,DocxRowComplete DocxRowAdd call DocxRowAdd(<q-args>)
command! DocxRowDel call DocxRowDel()
command! DocxListAdd call DocxListAdd()
command! DocxListAddBefore call DocxListAddBefore()
command! DocxListDel call DocxListDel()
command! DocxListEnter call DocxListSmartEnter()
command! -range DocxOpen call <SID>DocxOpenCmd(<line1>, <line2>, <range>)
command! DocxInfo call DocxHoverInfo()
command! DocxListZip call DocxListZip()
command! -range -nargs=1 -complete=customlist,DocxOpenFileComplete DocxOpenFile call DocxOpenFile(<q-args>)
command! -range -nargs=+ -complete=customlist,DocxUploadComplete DocxUpload call DocxUpload(<q-args>)
command! -range -nargs=+ -complete=customlist,DocxInsertFileComplete DocxInsertFile call DocxInsertFile(<q-args>)
command! -range -nargs=1 -complete=customlist,DocxInsertOLEComplete DocxInsertOLE call DocxInsertOLE(<q-args>)
command! -range -nargs=+ -complete=customlist,DocxReplaceImageComplete DocxReplaceImage call DocxReplaceImage(<q-args>)
command! -range -nargs=+ -complete=customlist,DocxResizeImageComplete DocxResizeImage call DocxResizeImage(<q-args>, <line1>, <line2>, <range>)
command! -range -nargs=1 -complete=customlist,DocxDeleteFileComplete DocxDeleteFile call DocxDeleteFile(<q-args>)
command! -nargs=1 -complete=customlist,DocxGotoComplete DocxGoto call DocxGoto(<q-args>)
command! -range DocxDebug call DocxDebug(<line1>, <line2>)
