//! UI localization. All file paths, document bytes and processing syntax stay unchanged.
thread_local! { static VI: std::cell::Cell<bool> = const {std::cell::Cell::new(false)}; }
pub(super) fn set_vietnamese(v: bool) {
    VI.with(|c| c.set(v));
}
pub(super) fn vietnamese() -> bool {
    VI.with(|c| c.get())
}
pub(super) fn tr(s: &str) -> &str {
    if !vietnamese() {
        return s;
    }
    match s {
        "Merge PDFs" => "Gộp PDF",
        "Combine documents in the order you arrange them." => "Gộp các tài liệu theo thứ tự đã sắp xếp.",
        "Create bookmarks for each file" => "Tạo dấu trang cho từng tệp",
        "Add one or more PDFs" => "Thêm một hoặc nhiều PDF",
        "Merge XML" => "Gộp XML",
        "Merge XML files" => "Gộp các tệp XML",
        "Combine complete XML documents into one valid XML file." => "Gộp các tài liệu XML thành một tệp XML hợp lệ.",
        "Include source filenames" => "Giữ tên tệp nguồn",
        "Add one or more XML files" => "Thêm một hoặc nhiều XML",
        "Images to PDF" => "Ảnh sang PDF",
        "Convert and combine images into a single PDF." => "Chuyển đổi và gộp ảnh thành một tệp PDF.",
        "Convert to PDF" => "Chuyển sang PDF",
        "Add one or more images" => "Thêm một hoặc nhiều ảnh",
        "Custom split" => "Tách tùy chỉnh",
        "Preview every page, then choose which pages to keep or remove." => "Xem trước từng trang rồi chọn trang giữ lại hoặc bỏ.",
        "Save kept pages" => "Lưu trang đã chọn",
        "Choose one PDF" => "Chọn một PDF",
        "Every N pages" => "Mỗi N trang",
        "Split by page count" => "Tách theo số trang",
        "Break one PDF into smaller, equal-sized groups." => "Chia PDF thành các nhóm có số trang bằng nhau.",
        "Split PDF" => "Tách PDF",
        "Pages per output" => "Số trang mỗi tệp",
        "For example, 5 pages per file." => "Ví dụ: 5 trang mỗi tệp.",
        "Add exactly one PDF" => "Thêm đúng một PDF",
        "After pages" => "Sau các trang",
        "Split after pages" => "Tách sau các trang",
        "Start a new document after each specified page." => "Tạo tài liệu mới sau mỗi trang chỉ định.",
        "For example, 2, 5, 10" => "Ví dụ: 2, 5, 10",
        "By bookmarks" => "Theo dấu trang",
        "Split by bookmarks" => "Tách theo dấu trang",
        "Create parts at a selected level of the PDF outline." => "Tách tại cấp dấu trang đã chọn.",
        "Bookmark level" => "Cấp dấu trang",
        "1 is the top level of the outline." => "1 là cấp cao nhất của dấu trang.",
        "By file size" => "Theo dung lượng",
        "Split by file size" => "Tách theo dung lượng",
        "Create parts based on the actual serialized PDF size." => "Tách theo dung lượng thực tế của PDF được tạo.",
        "Maximum size (MiB)" => "Dung lượng tối đa (MiB)",
        "An oversized single page is kept intact." => "Trang đơn vượt giới hạn vẫn được giữ nguyên.",
        "Compress PDFs" => "Nén PDF",
        "Reduce file size while retaining original pages and text." => "Giảm dung lượng nhưng giữ nguyên trang và văn bản.",
        "Compress images" => "Nén ảnh",
        "Optimize image files in batches without changing their dimensions." => "Tối ưu hàng loạt ảnh mà không đổi kích thước.",
        "Rotate pages" => "Xoay trang",
        "Change page orientation without re-rendering the PDF." => "Đổi hướng trang mà không chuyển PDF thành ảnh.",
        "Page selection" => "Chọn trang",
        "All, odd, even, or page ranges." => "Nhập all (tất cả), odd (lẻ), even (chẵn) hoặc khoảng trang.",
        "Clockwise rotation" => "Xoay theo chiều kim đồng hồ",
        "Alternate mix" => "Trộn xen kẽ",
        "Interleave pages from two PDFs in repeating groups." => "Xen kẽ các nhóm trang từ hai PDF.",
        "Mix PDFs" => "Trộn PDF",
        "Pages from first document" => "Số trang từ tài liệu đầu",
        "Number of pages per turn." => "Số trang mỗi lượt.",
        "Pages from second document" => "Số trang từ tài liệu thứ hai",
        "Reverse the second document" => "Đảo thứ tự tài liệu thứ hai",
        "Add exactly two PDFs" => "Thêm đúng hai PDF",
        "Insert back pages" => "Chèn mặt sau",
        "Interleave front and back scans of equal page counts." => "Xen kẽ bản quét mặt trước và mặt sau có cùng số trang.",
        "Reverse the back-page document" => "Đảo thứ tự tài liệu mặt sau",
        "Tool information" => "Thông tin công cụ",
        "Compression information" => "Thông tin nén",
        "Lossless optimizes streams and embedded images without reducing quality. Balanced and Maximum reduce only eligible raster image detail; text and vectors remain intact." => "Nén không mất chất lượng tối ưu dữ liệu và ảnh nhúng. Cân bằng và Tối đa chỉ giảm chi tiết ảnh raster phù hợp; văn bản và đồ họa vector được giữ nguyên.",
        "Signed and encrypted PDFs are left unchanged. Strip metadata removes supported document Info/XMP and descriptive JPEG metadata; attachments and bookmarks are retained." => "PDF đã ký số hoặc mã hóa được giữ nguyên. Xóa siêu dữ liệu loại bỏ Info/XMP và dữ liệu mô tả JPEG được hỗ trợ, giữ tệp đính kèm và dấu trang.",
        "Lossless supports JPEG and PNG; BMP/PNM may convert to PNG. Adjust quality supports JPEG and opaque PNG. Lower quality may introduce artifacts and is not a target file size." => "Nén không mất chất lượng hỗ trợ JPEG và PNG; BMP/PNM có thể chuyển sang PNG. Điều chỉnh chất lượng áp dụng cho JPEG và PNG không trong suốt. Chất lượng thấp có thể tạo lỗi hình ảnh; không đặt trực tiếp dung lượng đích.",
        "Strip metadata removes supported EXIF, XMP, IPTC, comments and PNG text/time data. Orientation and color information are retained. Unsupported formats may be unchanged." => "Xóa siêu dữ liệu loại bỏ EXIF, XMP, IPTC, nhận xét và dữ liệu văn bản/thời gian PNG được hỗ trợ; giữ hướng và thông tin màu. Định dạng không hỗ trợ có thể giữ nguyên.",
        "Already optimized or protected files may not shrink. Metadata removal can make a PDF slightly larger. This is not a complete privacy sanitization tool." => "Tệp đã tối ưu hoặc được bảo vệ có thể không giảm dung lượng. Việc xóa siêu dữ liệu có thể làm PDF lớn hơn một chút. Đây không phải công cụ xóa toàn bộ dữ liệu riêng tư.",
        "Clickable contents with filenames and page numbers. Manual moves disable auto-sort." => "Mục lục có thể nhấp, gồm tên tệp và số trang. Di chuyển thủ công sẽ tắt tự sắp xếp.",
        "Keep metadata & attachments preserves supported source metadata and embedded files." => "Giữ siêu dữ liệu và tệp đính kèm được hỗ trợ từ nguồn.",
        "Each input retains its own XML structure. Source filenames appear as wrapper attributes when enabled." => "Mỗi tệp giữ cấu trúc XML riêng. Khi bật, tên tệp nguồn nằm trong thuộc tính phần tử bao.",
        "Output: UTF-8 XML with a single MergedDocuments root." => "Đầu ra: XML UTF-8 với một phần tử gốc MergedDocuments.",
        "Digital signatures and source schemas are not guaranteed to remain valid." => "Không bảo đảm chữ ký số và lược đồ nguồn còn hợp lệ.",
        "One page per image. JPEGs and compatible PNGs are embedded directly; transparency is placed on white paper." => "Mỗi ảnh một trang. JPEG và PNG tương thích được nhúng trực tiếp; vùng trong suốt nằm trên nền trắng.",
        "First frame of animated or multi-image files. Common formats are built in; others depend on Windows codecs." => "Dùng khung đầu tiên của ảnh động hoặc tệp nhiều ảnh. Định dạng thông dụng được hỗ trợ sẵn; định dạng khác phụ thuộc bộ giải mã Windows.",
        "A4 fits the image on a standard page; Image size follows its pixel dimensions." => "A4 vừa ảnh vào khổ giấy chuẩn; Kích thước ảnh dùng kích thước pixel gốc.",
        "Pages alternate between the two input PDFs in the group sizes you enter. Reverse the second document if needed." => "Các trang xen kẽ giữa hai PDF theo số trang mỗi nhóm đã nhập. Có thể đảo tài liệu thứ hai.",
        "The first PDF contains the front pages. The second PDF contains the corresponding backs." => "PDF đầu chứa mặt trước; PDF thứ hai chứa các mặt sau tương ứng.",
        "Check the pages to keep. Click any page to preview it. Unchecked pages are omitted from the saved PDF." => "Đánh dấu trang cần giữ. Nhấp trang bất kỳ để xem trước. Trang bỏ chọn không xuất hiện trong PDF đã lưu.",
        "Numbered PDF parts are written into the selected folder." => "Các phần PDF được đánh số và lưu trong thư mục đã chọn.",
        "Preview the selected rotation before saving a new PDF." => "Xem trước hướng xoay đã chọn trước khi lưu PDF mới.",
        "Original documents are never overwritten." => "Không ghi đè tài liệu gốc.",
        "Separate files with _compressed suffixes are saved in the destination folder." => "Các tệp riêng có hậu tố _compressed được lưu vào thư mục đích.",
        "Ready" => "Sẵn sàng",
        "Image files" => "Tệp ảnh",
        "All files" => "Tất cả tệp",
        "Choose output folder" => "Chọn thư mục đầu ra",
        "Save output XML" => "Lưu XML đầu ra",
        "Save output PDF" => "Lưu PDF đầu ra",
        "Enter a positive whole number" => "Nhập số nguyên dương",
        "Enter a size in MiB" => "Nhập dung lượng theo MiB",
        "Enter a positive finite size" => "Nhập dung lượng dương hợp lệ",
        "Choose an output location" => "Chọn vị trí lưu",
        "Choose an output filename ending in .xml" => "Chọn tên tệp đầu ra có đuôi .xml",
        "Processing documents…" => "Đang xử lý tài liệu…",
        "Job failed — see activity" => "Xử lý thất bại — xem nhật ký",
        "No smaller result was available for these settings. See per-file reasons above." => "Không thể giảm thêm dung lượng với cài đặt này. Xem lý do của từng tệp ở trên.",
        "Wait until processing finishes" => "Hãy đợi xử lý hoàn tất",
        "Processing…" => "Đang xử lý…",
        "ORGANIZE" => "SẮP XẾP",
        "SPLIT" => "TÁCH",
        "EDIT" => "CHỈNH SỬA",
        "Local processing" => "Xử lý cục bộ",
        "Appearance" => "Giao diện",
        "Theme" => "Chế độ hiển thị",
        "Accent color" => "Màu chủ đạo",
        "Teal" => "Xanh ngọc",
        "Blue" => "Xanh dương",
        "Indigo" => "Chàm",
        "Violet" => "Tím",
        "Rose" => "Hồng",
        "Red" => "Đỏ",
        "Orange" => "Cam",
        "Amber" => "Hổ phách",
        "Green" => "Xanh lá",
        "Lime" => "Xanh chanh",
        "Cyan" => "Lơ",
        "Slate" => "Xám xanh",
        "Light mode" => "Chế độ sáng",
        "Dark mode" => "Chế độ tối",
        "Switch appearance" => "Đổi giao diện",
        "Switch language" => "Đổi ngôn ngữ",
        "Switch between English and Vietnamese" => "Chuyển giữa tiếng Anh và tiếng Việt",
        "Open output" => "Mở đầu ra",
        "Documents" => "Tài liệu",
        "Images" => "Hình ảnh",
        "+ Add images" => "+ Thêm ảnh",
        "+ Add XMLs" => "+ Thêm XML",
        "+ Add PDFs" => "+ Thêm PDF",
        "Clear" => "Xóa hết",
        "Drop images here" => "Thả ảnh vào đây",
        "Drop XML files here" => "Thả tệp XML vào đây",
        "Drop PDFs here" => "Thả PDF vào đây",
        "or click to browse" => "hoặc nhấp để chọn",
        "Each file is compressed separately." => "Mỗi tệp được nén riêng.",
        "Files are processed from top to bottom." => "Xử lý tệp theo thứ tự từ trên xuống.",
        "Remove document" => "Xóa tài liệu",
        "Move down" => "Chuyển xuống",
        "Move up" => "Chuyển lên",
        "Settings" => "Cài đặt",
        "Compression mode" => "Chế độ nén",
        "Lossless" => "Giữ chất lượng",
        "Balanced" => "Cân bằng",
        "Maximum" => "Tối đa",
        "Some image artifacts are possible." => "Có thể xuất hiện lỗi hình ảnh nhẹ.",
        "High compression: visible artifacts and reduced scanned-text legibility are likely." => "Nén mạnh: dễ xuất hiện lỗi ảnh và chữ quét khó đọc hơn.",
        "Adjust quality" => "Chỉnh chất lượng",
        "Quality" => "Chất lượng",
        "High compression: visible artifacts and reduced text legibility are likely." => "Nén mạnh: dễ xuất hiện lỗi ảnh và chữ khó đọc hơn.",
        "Artifacts may be visible on text and fine lines." => "Có thể thấy lỗi ở chữ và nét mảnh.",
        "Lossy: image detail may be altered." => "Nén mất chất lượng: chi tiết ảnh có thể thay đổi.",
        "Strip metadata" => "Xóa siêu dữ liệu",
        "Remove supported descriptive metadata; keep orientation and color data." => "Xóa siêu dữ liệu mô tả được hỗ trợ; giữ hướng và dữ liệu màu.",
        "Preview comparison…" => "Xem so sánh…",
        "Page size" => "Khổ trang",
        "Image size" => "Theo kích thước ảnh",
        "Sort filenames naturally" => "Sắp xếp tên tệp theo số",
        "Add table of contents" => "Thêm mục lục",
        "Keep metadata & attachments" => "Giữ siêu dữ liệu và tệp đính kèm",
        "Input count ready" => "Đã đủ số tệp",
        "Output" => "Đầu ra",
        "Destination folder" => "Thư mục đích",
        "Save as XML" => "Lưu thành XML",
        "Save as PDF" => "Lưu thành PDF",
        "Choose an output folder" => "Chọn thư mục đầu ra",
        "Choose a new output file" => "Chọn tệp đầu ra mới",
        "Browse…" => "Duyệt…",
        "Activity" => "Nhật ký",
        "Hide" => "Ẩn",
        "Show" => "Hiện",
        "Copy log" => "Sao chép",
        "Processing messages and results will appear here." => "Thông báo xử lý và kết quả sẽ hiển thị tại đây.",
        "Choose PDF" => "Chọn PDF",
        "Change PDF" => "Đổi PDF",
        "Choose or drag a PDF into the window." => "Chọn hoặc kéo PDF vào cửa sổ.",
        "Clockwise" => "Chiều kim đồng hồ",
        "Save to" => "Lưu vào",
        "Save as" => "Lưu thành",
        "Choose a new output PDF" => "Chọn PDF đầu ra mới",
        "Processing activity" => "Nhật ký xử lý",
        "Fit page" => "Vừa trang",
        "Fit width" => "Vừa ngang",
        "Page ↑" => "Trang ↑",
        "Page ↓" => "Trang ↓",
        "Part ↑" => "Phần ↑",
        "Part ↓" => "Phần ↓",
        "Largest part" => "Phần lớn nhất",
        "Smallest part" => "Phần nhỏ nhất",
        "Part starts only" => "Chỉ đầu phần",
        "Kept first" => "Trang giữ trước",
        "Removed first" => "Trang bỏ trước",
        "Rotated first" => "Trang xoay trước",
        "Next page" => "Trang tiếp",
        "Previous page" => "Trang trước",
        "Wait for the PDF page list to load" => "Đợi tải danh sách trang PDF",
        "Keep at least one page" => "Giữ ít nhất một trang",
        "Preview page count did not match the PDF engine; selection remains available by page number." => "Số trang xem trước không khớp với trình xử lý PDF; vẫn có thể chọn theo số trang.",
        "Enter a bookmark level from 1 to 64." => "Nhập cấp dấu trang từ 1 đến 64.",
        "No bookmarks detected" => "Không tìm thấy dấu trang",
        "No bookmarks at this level" => "Không có dấu trang ở cấp này",
        "Could not read bookmarks" => "Không đọc được dấu trang",
        "Reading bookmark destinations…" => "Đang đọc đích dấu trang…",
        "Part sizes are calculated when splitting." => "Dung lượng từng phần được tính khi tách.",
        "Enter valid split settings." => "Nhập cài đặt tách hợp lệ.",
        "Enter a valid page selection" => "Nhập lựa chọn trang hợp lệ",
        "Keep" => "Giữ",
        "Remove" => "Bỏ",
        "Unchanged" => "Giữ nguyên",
        "Page preview unavailable. You can still select pages by number." => "Không xem trước được trang. Vẫn có thể chọn theo số trang.",
        "Remove this page from the output" => "Bỏ trang này khỏi đầu ra",
        "Keep this page in the output" => "Giữ trang này trong đầu ra",
        "Preview this page" => "Xem trước trang này",
        "Pages" => "Trang",
        "Keep all" => "Giữ hết",
        "Remove all" => "Bỏ hết",
        "Invert" => "Đảo chọn",
        "Reading PDF pages…" => "Đang đọc các trang PDF…",
        "No pages loaded" => "Chưa tải trang",
        "Check to keep. Click to preview." => "Đánh dấu để giữ. Nhấp để xem.",
        "Click any page to preview." => "Nhấp trang bất kỳ để xem.",
        "Sort / view" => "Sắp xếp",
        "Page" => "Trang",
        "Enter a page number or drag to navigate" => "Nhập số trang hoặc kéo để chuyển trang",
        "Page preview" => "Xem trước trang",
        "Included in output" => "Có trong đầu ra",
        "Excluded from output" => "Bỏ khỏi đầu ra",
        "Unchanged orientation" => "Giữ nguyên hướng",
        "Source page" => "Trang nguồn",
        "Sharpening preview…" => "Đang làm nét bản xem…",
        "Detail fallback active" => "Đang dùng bản xem dự phòng",
        "Ctrl + wheel to zoom" => "Ctrl + lăn chuột để thu phóng",
        "Hold Ctrl and scroll over the page to zoom" => "Giữ Ctrl và lăn chuột trên trang để thu phóng",
        "Reading PDF…" => "Đang đọc PDF…",
        "Open a PDF to inspect its pages." => "Mở PDF để xem các trang.",
        "No page to preview" => "Không có trang để xem",
        "Preview unavailable" => "Không xem trước được",
        "Rendering page…" => "Đang hiển thị trang…",
        "Preview worker disconnected" => "Trình xem trước bị ngắt kết nối",
        "Preparing actual output…" => "Đang tạo đầu ra thực tế…",
        "Compression preview" => "Xem trước bản nén",
        "Close" => "Đóng",
        "File" => "Tệp",
        "Processing preview" => "Đang tạo bản xem",
        "Temporary output only" => "Chỉ là đầu ra tạm thời",
        "Update preview" => "Cập nhật bản xem",
        "Settings changed — update preview to compare." => "Cài đặt đã đổi — cập nhật để so sánh.",
        "High compression may introduce visible artifacts." => "Nén mạnh có thể xuất hiện lỗi hình ảnh.",
        "Compare the actual output at the same zoom and position." => "So sánh đầu ra thực tế ở cùng mức thu phóng và vị trí.",
        "Creating a temporary compressed copy…" => "Đang tạo bản nén tạm thời…",
        "Update preview to retry." => "Cập nhật bản xem để thử lại.",
        "Fit" => "Vừa khung",
        "Ctrl + wheel to zoom · Drag to pan" => "Ctrl + lăn chuột để zoom · Kéo để di chuyển",
        "Original" => "Bản gốc",
        "Compressed" => "Bản nén",
        "Same file size" => "Cùng dung lượng",
        "Paperflow could not start" => "Không thể khởi động Paperflow",
        "Processing engine stopped unexpectedly. Check the input files." => "Trình xử lý dừng bất ngờ. Kiểm tra tệp đầu vào.",
        "Choose a new output file." => "Chọn tệp đầu ra mới.",
        _ => s,
    }
}
// Raw diagnostics are retained for troubleshooting, while application statuses
// and predictable progress phrases are presented in the selected language.
pub(super) fn localize_message(s: &str) -> String {
    if !vietnamese() {
        return s.to_owned();
    }
    let exact = tr(s);
    if exact != s {
        return exact.to_owned();
    }
    if let Some(n) = s.strip_suffix(" output parts") {
        return format!("{n} phần đầu ra");
    }
    if let Some(n) = s.strip_suffix(" pages to rotate") {
        return format!("{n} trang cần xoay");
    }
    if let Some(n) = s.strip_suffix(" total") {
        return format!("Tổng {n}");
    }
    if let Some(t) = s.strip_prefix("Error: ") {
        return format!("Lỗi: {}", tr(t));
    }
    if let Some(t) = s.strip_prefix("Warning: ") {
        return format!("Cảnh báo: {}", tr(t));
    }
    if let Some(t) = s.strip_prefix("Done: ") {
        return format!("Hoàn tất: {}", summary(t));
    }
    if let Some(t) = s.strip_prefix("Page preview unavailable: ") {
        return format!("Không xem trước được trang: {t}");
    }
    if let Some(t) = s.strip_prefix("Detail render unavailable: ") {
        return format!("Không hiển thị được chi tiết: {t}");
    }
    if let Some(t) = s.strip_prefix("Cannot open output folder: ") {
        return format!("Không mở được thư mục đầu ra: {t}");
    }
    if s.contains(" file(s) · ") || s.contains(" ready · ") {
        return summary(s);
    }
    if s.ends_with("no reduction possible") {
        return s.replace("no reduction possible", "không thể giảm dung lượng");
    }
    if let Some(rest) = s.strip_prefix("Reading ") {
        if let Some(n) = rest.strip_suffix(" input PDF(s)…") {
            return format!("Đang đọc {n} tệp PDF…");
        }
        if let Some(n) = rest.strip_suffix(" input XML file(s)…") {
            return format!("Đang đọc {n} tệp XML…");
        }
    }
    if let Some(rest) = s
        .strip_prefix("Writing ")
        .and_then(|r| r.strip_suffix(" pages…"))
    {
        return format!("Đang ghi {rest} trang…");
    }
    if let Some(rest) = s.strip_prefix("Preparing ") {
        return format!(
            "Đang chuẩn bị {}",
            rest.replace(" image file(s) (up to ", " tệp ảnh (tối đa ")
                .replace(" in parallel)", " đồng thời)")
        );
    }
    if let Some(rest) = s.strip_prefix("Part ") {
        return format!(
            "Phần {}",
            rest.replace(": pages ", ": trang ")
                .replace(" bytes)", " byte)")
        );
    }
    if let Some(rest) = s.strip_prefix("Created ") {
        return format!(
            "Đã tạo {}",
            rest.replace(" contents page(s) with ", " trang mục lục với ")
                .replace(" links.", " liên kết.")
        );
    }
    if let Some(rest) = s.strip_prefix("Timing: ") {
        return format!(
            "Thời gian: {}",
            rest.replace("read/parse ", "đọc/phân tích ")
                .replace("read/validate ", "đọc/kiểm tra ")
                .replace("prepare ", "chuẩn bị ")
                .replace("assemble ", "ghép ")
                .replace("build ", "tạo ")
                .replace("write ", "ghi ")
        );
    }
    if let Some(rest) = s.strip_prefix("Size: ") {
        return format!(
            "Dung lượng: {}",
            rest.replace(" input", " đầu vào")
                .replace(" output", " đầu ra")
        );
    }
    if let Some((name, rest)) = s.rsplit_once(": ") {
        if rest == "validated" {
            return format!("{name}: đã kiểm tra");
        }
        if let Some(n) = rest
            .strip_suffix(" pages")
            .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
        {
            return format!("{name}: {n} trang");
        }
        if rest.contains(" bytes · ") && rest.contains("% saved · ") {
            return format!("{name}: {}", compression_note(rest));
        }
    }
    if s.contains(" images embedded directly; ") {
        return s
            .replace(" of ", " / ")
            .replace(" images embedded directly; ", " ảnh nhúng trực tiếp; ")
            .replace(
                " converted losslessly.",
                " ảnh chuyển không mất chất lượng.",
            );
    }
    if s.starts_with('[') && s.contains(" · ") {
        if let Some((head, mode)) = s.rsplit_once(" · ") {
            return format!("{head} · {}", compression_note(mode));
        }
    }
    s.to_owned()
}
fn summary(s: &str) -> String {
    s.replace(" file(s) unchanged", " tệp giữ nguyên")
        .replace(" file(s)", " tệp")
        .replace(" XML files merged into one in ", " tệp XML đã gộp trong ")
        .replace("PDF(s)", "PDF")
        .replace("XML file", "tệp XML")
        .replace(" pages", " trang")
        .replace(" contents", " trang mục lục")
        .replace(" ready · ", " đã xong · ")
        .replace("% saved", "% tiết kiệm")
        .replace("% larger", "% lớn hơn")
        .replace("no reduction possible", "không thể giảm dung lượng")
}

fn compression_note(s: &str) -> String {
    s.replace("% saved", "% tiết kiệm")
        .replace("unchanged (", "giữ nguyên (")
        .replace("already optimized", "đã tối ưu")
        .replace(
            "lossless JPEG Huffman optimization (original coefficients kept)",
            "tối ưu Huffman JPEG (giữ hệ số gốc)",
        )
        .replace(
            "lossless PNG stream optimization",
            "tối ưu không mất chất lượng PNG",
        )
        .replace("lossless conversion", "chuyển đổi không mất chất lượng")
        .replace("JPEG direct", "nhúng trực tiếp JPEG")
        .replace("PNG direct", "nhúng trực tiếp PNG")
        .replace("JPEG quality", "chất lượng JPEG")
        .replace("; lossy", "; mất chất lượng")
        .replace("optimized streams", "luồng đã tối ưu")
        .replace("lossless JPEG streams", "luồng JPEG không mất chất lượng")
        .replace("duplicate images", "ảnh trùng")
        .replace("unused objects", "đối tượng không dùng")
        .replace("reduced-detail images", "ảnh đã giảm chi tiết")
        .replace(
            "descriptive metadata item(s) removed",
            "mục siêu dữ liệu mô tả đã xóa",
        )
        .replace("metadata item(s) removed", "mục siêu dữ liệu đã xóa")
        .replace("orientation/color data retained", "giữ dữ liệu hướng/màu")
        .replace(
            "protected/unsupported embedded JPEG(s) skipped",
            "JPEG nhúng được bảo vệ/không hỗ trợ đã bỏ qua",
        )
        .replace(
            "metadata stripping unsupported for source format",
            "định dạng nguồn không hỗ trợ xóa siêu dữ liệu",
        )
        .replace("metadata stripping skipped:", "đã bỏ qua xóa siêu dữ liệu:")
        .replace(
            "metadata stripping resulted in a larger PDF",
            "xóa siêu dữ liệu làm PDF lớn hơn",
        )
}
