# Vim DOCX Viewer

Edit Microsoft Word `.docx` documents directly inside Vim or Neovim.

Vim DOCX Viewer renders Word documents as editable plain text while preserving document structure, paragraph formatting, tables, lists, and embedded objects. Changes are written back to the original document using a fast Rust backend.

No Microsoft Word, LibreOffice, WPS Office, Python, Java, or OpenXML SDK is required.

---

## Features

### Document

* Open `.docx` files directly inside Vim or Neovim
* Save changes back to the original document
* Save updates the buffer in place (cursor and scroll position stay)
* Page separators computed by the plugin's own layout (`═` explicit break, `┄ ~N` computed); Word is not needed
* Automatic first-time Rust build
* Pure Rust backend
* Automatic override of Vim's built-in `zip.vim` support for DOCX files
* No temporary Office conversion
* Minimal document rewriting

### Editing

* Edit Word documents using normal Vim commands
* Insert new paragraphs above or below the current paragraph
* Delete paragraphs
* Automatic paragraph insertion
* Preserve paragraph formatting when inserting new content
* Edits patch only the changed text; other XML (links, underline, fields...) is kept

### Paragraph Navigation

* Jump directly to any paragraph (`P0`, `P1`, ...)
* Tab completion for paragraph IDs
* Paragraph-aware editing commands
* Statusline displays the active paragraph automatically
* Supports both Normal mode and Visual mode operations

### Formatting

* Preserve existing formatting
* Toggle **Bold**
* Toggle *Italic*, underline, strikethrough, superscript, subscript
* Change font family
* Change font size
* Change font color
* Change text highlight
* Change paragraph alignment
* Increase or decrease paragraph indentation
* Supports named colors and custom `#RRGGBB` colors

### Lists

* Preserve Word lists
* Bullet lists
* Numbered lists
* Nested lists
* Increase list level
* Decrease list level
* Smart Enter behavior
* Automatic list continuation
* Automatic list exit on empty items
* Add list items
* Delete list items

### Tables

* Preserve Word tables
* Render tables using ASCII borders
* Merged cells (horizontal and vertical) are drawn merged; nested tables show inside their cell as `┆` lines
* Preserve table formatting
* Edit table content directly inside Vim

### Media

* Preserve embedded images
* Preserve embedded files
* Preserve OLE objects
* Open embedded images directly from Vim
* Extract embedded media automatically
* Open embedded Excel workbooks inside Vim (when the Excel plugin is installed)
* Open attachments using the operating system's default application
* Image runs show their real filename inline (`[IMAGE: photo1.png]`)
* List every file packed inside the DOCX zip container (`:DocxListZip`)
* Open any file inside the zip by path, with tab completion (`:DocxOpenFile`)
* Upload many file types from disk into the DOCX package — images, spreadsheets, documents (docx/doc/odt/rtf/pdf/txt/md), audio, video, archives (`:DocxUpload`)
* Insert an attachment into the document at the cursor (`:DocxInsertFile`): images are placed as real inline pictures (choose width in cm); other files are inserted as a safe `[📎 name]` marker you can open with `gx`

### Terminal Image Preview

* Inline image preview in Kitty
* Inline image preview in Ghostty
* Inline image preview in WezTerm
* Sixel terminal support
* Automatic fallback to `chafa`
* Automatic fallback to the system image viewer
* By default images open in the OS default viewer; set `g:docx_image_open_mode = 'term'` to render inline in supported terminals (kitty/wezterm/sixel/chafa)

### Hover Information

* Display formatting information at the cursor
* Font family
* Font size
* Bold / Italic state
* Font color
* Highlight color
* Paragraph ID
* Shown live on the statusline (updates on every cursor move, never covers the buffer)

### Rendering

* Built-in syntax highlighting
* URLs
* Headings
* Bullets
* Table borders
* Existing Word formatting
* Bold rendering
* Italic rendering
* Font colors
* Highlight colors

### Performance

* Pure Rust parser and writer
* Fast incremental style updates
* Automatic binary build
* No Python required
* No Java required
* No Microsoft Word required
* No LibreOffice required
* No WPS Office required

### Compatibility

* Vim 8.2+
* Neovim 0.7+
* Linux
* macOS
* Windows

---

## Supported Features

| Feature                      | Status |
| ---------------------------- | ------ |
| Read DOCX                    | ✓      |
| Write DOCX                   | ✓      |
| Automatic Build              | ✓      |
| In-place Refresh             | ✓      |
| Paragraph Navigation         | ✓      |
| Paragraph Statusline         | ✓      |
| Hover Formatting Information | ✓      |
| Paragraph Insert             | ✓      |
| Paragraph Delete             | ✓      |
| Bold                         | ✓      |
| Italic                       | ✓      |
| Font Family                  | ✓      |
| Font Size                    | ✓      |
| Font Color                   | ✓      |
| Text Highlight               | ✓      |
| Paragraph Alignment          | ✓      |
| Paragraph Indentation        | ✓      |
| Bullet Lists                 | ✓      |
| Numbered Lists               | ✓      |
| Nested Lists                 | ✓      |
| Smart List Editing           | ✓      |
| Smart Enter                  | ✓      |
| Preserve Tables              | ✓      |
| Preserve Merged Cells        | ✓      |
| Preserve Images              | ✓      |
| Preserve OLE Objects         | ✓      |
| Open Embedded Images         | ✓      |
| Open Embedded Attachments    | ✓      |
| Embedded Excel Support       | ✓      |
| Terminal Image Preview       | ✓      |
| Preserve Headers             | ✓      |
| Preserve Footers             | ✓      |
| Preserve Comments            | ✓      |
| Preserve Formatting          | ✓      |
| Image Filename Display       | ✓      |
| List Zip Contents            | ✓      |
| Open Any Zip Entry           | ✓      |
| Upload Media to Package      | ✓      |
| Insert Inline Image          | ✓      |
| Insert File Attachment       | ✓      |
| DOC Format                   | ✗      |
| Image Editing                | ✗      |
| Header Editing               | ✓      |
| Footer Editing               | ✓      |
| Comment Editing              | ✗      |
| Record Track Changes         | ✗      |
| Accept / Reject Changes      | ✓      |

---

## Key Bindings

| Key          | Action                                              |
| ------------ | ---------------------------------------------------- |
| `Tab`        | Increase paragraph or list indentation               |
| `Shift-Tab`  | Decrease paragraph or list indentation               |
| `o`          | Insert a new paragraph below                         |
| `O`          | Insert a new paragraph above                         |
| `gx`         | Open embedded image, OLE object, or `[📎 name]` attachment marker at the cursor |
| `<CR>` (Normal) | On a table-of-contents entry or cross-reference: jump to its target (`Ctrl-O` goes back); on a web/mail link (cursor on it), open it after confirmation; `gx` does the same for any link on a line without media |
| `gx` (Visual) | Open every image / OLE object / attachment in the selected lines, in order |
| `<CR>` (Insert mode, table cell) | Insert a new paragraph in the cell instead of a raw newline, to avoid breaking the table border |
| CursorMoved  | Refresh formatting info on the statusline             |

---

## Commands

| Command              | Description                                       |
| -------------------- | ---------------------------------------------------- |
| `:DocxBuild`         | Build the Rust backend                              |
| `:DocxSave`          | Save the current document                           |
| `:DocxGoto`          | Jump to a paragraph                                 |
| `:DocxBold`          | Toggle bold                                         |
| `:DocxItalic`        | Toggle italic                                       |
| `:DocxUnderline`     | Toggle underline                                    |
| `:DocxStrike`        | Toggle strikethrough                                |
| `:DocxSuper` / `:DocxSub` | Toggle superscript / subscript (shown on the statusline) |
| `:DocxFont`          | Change font family                                  |
| `:DocxSize`          | Change font size                                    |
| `:DocxColor`         | Change font color                                   |
| `:DocxHighlight`     | Change text highlight                               |
| `:DocxAlign`         | Change paragraph alignment                          |
| `:DocxIndent`        | Change paragraph indentation                        |
| `:DocxHeader [name]` | List headers/footers, or open one (`header1`, `footer2`) in a split to read or edit; `:w` saves it |
| `:DocxUpdateFields [on\|off]` | Ask Word to refresh the table of contents and other fields next time it opens the file |
| `:DocxChanges accept\|reject` | Accept or reject all tracked changes (refused, with the reason, for table-cell changes, paragraph merges, and rejecting formatting changes) |
| `:DocxRowAdd [above\|below]` | Insert an empty table row (same formatting) next to the row at the cursor; writes the file |
| `:DocxRowDel`        | Delete the table row at the cursor (asks first); writes the file |
| `:DocxListAdd`       | Insert a paragraph below                            |
| `:DocxListAddBefore` | Insert a paragraph above                            |
| `:DocxListDel`       | Delete the current paragraph                        |
| `:DocxListEnter`     | Smart Enter for lists                                |
| `:DocxOpen`          | Open embedded media at the cursor; with a range (`:'<,'>DocxOpen`) opens all media in the selected lines in order |
| `:DocxInfo`          | Refresh formatting information on the statusline     |
| `:DocxListZip`       | List every file packed inside the DOCX zip container |
| `:DocxOpenFile`      | Open any file inside the zip by path (tab completion). Excel & DOCX open in a new Vim tab; text/code files (txt, md, json, py, js, rs, …) open in Vim with modeline disabled for safety; everything else opens in the OS default app |
| `:DocxUpload`        | Upload file(s) from disk into the DOCX package. Accepts a single file, a folder, or a glob (`:DocxUpload ~/dir/*` uploads every supported file in the folder) |
| `:DocxInsertFile`    | Insert an attachment at the cursor (`:DocxInsertFile <name> [width_cm]`). Images become real inline pictures; other files become a `[📎 name]` marker openable with `gx` |
| `:DocxResizeImage`   | Resize the inline image in the current paragraph: `:DocxResizeImage fit` (full page width), `width <cm>` (height auto), or `height <cm>` (width auto) |
| `:DocxGoto`          | Jump to a paragraph                                 |
| `:DocxDebug`         | Debug paragraph mapping                             |

---

## Limitations

* Whole lines moved unchanged (`dd` + `p`, `:m`) keep their formatting, links, images and footnotes; move and edit in two separate saves. Copied lines (`yy` + `p`) are plain new paragraphs
* Use `:DocxRowAdd` / `:DocxRowDel` for table rows; adding/removing cells or columns is refused; so is deleting a paragraph that holds a section break
* If the file changed on disk since it was loaded, saving is refused (`:e!` reloads, `:w!` overwrites)
* Opening an attachment of an unfamiliar type asks for confirmation
* Only `.docx` files are supported.
* Images and embedded objects are preserved but cannot be edited.
* Headers and footers are edited separately with `:DocxHeader`
* Comments are shown on the statusline but cannot be edited.
* Cell background colours and section ends (page size, orientation) are shown
* New edits are not recorded as tracked changes (a warning is shown when the file has Track Changes on).
* Extremely complex Word layouts may not render identically to Microsoft Word.
* Page numbers come from a built-in layout simulation (fonts, styles, spacing, tables, images, headers). Expect to be off by a page or two on long documents; floating objects, text boxes and footnotes are ignored. Missing fonts make it less accurate (shown on the statusline); add font folders with the `DOCX_FONT_DIRS` environment variable
* Soft line break (U+2028, shown as one character), page break `^L` and column break `^K`; keep them to keep the break.
* Textboxes, formulas and tracked deletions show as read-only `[TEXTBOX: …]`, `[MATH: …]`, `[-…-]`; tracked insertions are green. Use `:DocxChanges` to accept or reject them all at once
* Inserted symbols show as the closest Unicode character (`¤` if unknown) and stay intact unless you replace them
* New lines cannot be typed inside a table (use `o`); the save is refused instead of dropping text.
* Run `cargo test --release` in `rs/` for the round-trip checks.

---

## ZIP Plugin Compatibility

DOCX files are ZIP containers internally.

The plugin automatically overrides Vim's built-in `zip.vim` handlers for `.docx` files, allowing documents to open directly without additional configuration.

---

## License

MIT

---

## Credits

Built with

* Rust
* Vim
* Neovim
* ZIP
* quick-xml
