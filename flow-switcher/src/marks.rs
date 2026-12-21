//! The small coloured logo of each system. Drawn here, so they look alike in the window and in
//! the top bar whatever icon theme is on.

const WINDOWS: &str = "<path d='M13 13h10v10H13zM25 13h10v10H25zM13 25h10v10H13zM25 25h10v10H25z' fill='#fff'/>";
const FEDORA: &str = "<path d='M31 13.5h-2.5a5 5 0 0 0-5 5V31a4.500 4.500 0 1 1-4.500-4.500h9.500'/>";
const BAZZITE: &str = "<path d='M17 12v23M17 24.500a6.500 6.500 0 1 1 0 4.500'/>";
const FLOW: &str = "<path d='M11 20c4.500-5 8.500-5 13 0s8.500 5 13 0M11 29c4.500-5 8.500-5 13 0s8.500 5 13 0'/>";

/// An SVG picture, `size` pixels wide.
pub fn svg(kind: &str, name: &str, size: u32) -> String {
    let (bg, art) = match kind {
        "windows" => ("#0B63C4", WINDOWS),
        "fedora" => ("#2F5F9E", FEDORA),
        "bazzite" => ("#6D35C9", BAZZITE),
        "flow" => ("#C21E4A", FLOW),
        "ubuntu" => ("#C2410C", ""),
        "debian" => ("#A80F45", ""),
        "mint" | "opensuse" | "manjaro" => ("#2E7D32", ""),
        "arch" | "nixos" | "zorin" => ("#1173A8", ""),
        "cachyos" | "pop" => ("#0F766E", ""),
        _ => ("#4B5563", ""),
    };
    let art = if art.is_empty() {
        let letter = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase();
        format!("<text x='24' y='33' text-anchor='middle' font-family='sans-serif' font-weight='bold' \
                 font-size='26' fill='#fff'>{letter}</text>")
    } else {
        format!("<g fill='none' stroke='#fff' stroke-width='{}' stroke-linecap='round' stroke-linejoin='round'>{art}</g>",
                if kind == "windows" { "0" } else { "3.8" })
    };
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 48 48'>\
             <rect width='48' height='48' rx='11.500' fill='{bg}'/>{art}</svg>")
}
