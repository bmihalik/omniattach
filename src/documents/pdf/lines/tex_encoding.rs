// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Built-in encodings of Knuth's Computer Modern fonts (OT1, OML, OMS, OMX).
//!
//! TeX-produced PDFs often embed these Type 1 fonts without a ToUnicode map.
//! Their codes are not StandardEncoding (code 0x0C of CMMI is beta, 0x6A of
//! CMSY is the vertical bar), so generic decoding loses or garbles math. The
//! tables apply only to simple fonts with a CM base name and no ToUnicode.
//! An empty string means "no text" (extensible delimiter pieces, accents
//! without a Unicode form); such codes still advance the pen.

/// Table for a font base name (subset prefix already removed).
pub(super) fn table(base_font: &str) -> Option<&'static [&'static str; 128]> {
    let name = base_font.to_ascii_uppercase();
    let family = name.trim_end_matches(|c: char| c.is_ascii_digit());
    match family {
        "CMMI" | "CMMIB" => Some(&OML),
        "CMSY" | "CMBSY" => Some(&OMS),
        "CMEX" => Some(&OMX),
        "CMR" | "CMBX" | "CMTI" | "CMSL" | "CMSS" | "CMSSBX" | "CMSSI" | "CMBXTI" | "CMBXSL"
        | "CMDUNH" | "CMFIB" => Some(&OT1),
        _ => None,
    }
}

/// Decode bytes of a simple font with `table`.
pub(super) fn decode(table: &[&str; 128], bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| table.get(usize::from(*b)).copied().unwrap_or(""))
        .collect()
}

/// The OT1 encoding of the Computer Modern text fonts (CMR, CMBX, ...).
#[rustfmt::skip]
static OT1: [&str; 128] = [
    "Γ", "Δ", "Θ", "Λ", "Ξ", "Π", "Σ", "Υ", "Φ", "Ψ", "Ω", "ff", "fi", "fl", "ffi", "ffl",
    "ı", "ȷ", "`", "´", "ˇ", "˘", "¯", "˚", "¸", "ß", "æ", "œ", "ø", "Æ", "Œ", "Ø",
    " ", "!", "”", "#", "$", "%", "&", "’", "(", ")", "*", "+", ",", "-", ".", "/",
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ":", ";", "¡", "=", "¿", "?",
    "@", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O",
    "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "[", "“", "]", "ˆ", "˙",
    "‘", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o",
    "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "–", "—", "˝", "˜", "¨",
];

/// The OML encoding of the Computer Modern math italic fonts (CMMI).
#[rustfmt::skip]
static OML: [&str; 128] = [
    "Γ", "Δ", "Θ", "Λ", "Ξ", "Π", "Σ", "Υ", "Φ", "Ψ", "Ω", "α", "β", "γ", "δ", "ϵ",
    "ζ", "η", "θ", "ι", "κ", "λ", "μ", "ν", "ξ", "π", "ρ", "σ", "τ", "υ", "ϕ", "χ",
    "ψ", "ω", "ε", "ϑ", "ϖ", "ϱ", "ς", "φ", "↼", "↽", "⇀", "⇁", "", "", "▹", "◃",
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", ",", "<", "/", ">", "⋆",
    "∂", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O",
    "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "♭", "♮", "♯", "⌣", "⌢",
    "ℓ", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o",
    "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "ı", "ȷ", "℘", "⃗", "⁀",
];

/// The OMS encoding of the Computer Modern math symbol fonts (CMSY).
#[rustfmt::skip]
static OMS: [&str; 128] = [
    "−", "⋅", "×", "∗", "÷", "⋄", "±", "∓", "⊕", "⊖", "⊗", "⊘", "⊙", "◯", "∘", "∙",
    "≍", "≡", "⊆", "⊇", "≤", "≥", "⪯", "⪰", "∼", "≈", "⊂", "⊃", "≪", "≫", "≺", "≻",
    "←", "→", "↑", "↓", "↔", "↗", "↘", "≃", "⇐", "⇒", "⇑", "⇓", "⇔", "↖", "↙", "∝",
    "′", "∞", "∈", "∋", "△", "▽", "̸", "", "∀", "∃", "¬", "∅", "ℜ", "ℑ", "⊤", "⊥",
    "ℵ", "𝒜", "ℬ", "𝒞", "𝒟", "ℰ", "ℱ", "𝒢", "ℋ", "ℐ", "𝒥", "𝒦", "ℒ", "ℳ", "𝒩", "𝒪",
    "𝒫", "𝒬", "ℛ", "𝒮", "𝒯", "𝒰", "𝒱", "𝒲", "𝒳", "𝒴", "𝒵", "∪", "∩", "⊎", "∧", "∨",
    "⊢", "⊣", "⌊", "⌋", "⌈", "⌉", "{", "}", "⟨", "⟩", "|", "∥", "↕", "⇕", "∖", "≀",
    "√", "⨿", "∇", "∫", "⊔", "⊓", "⊑", "⊒", "§", "†", "‡", "¶", "♣", "♢", "♡", "♠",
];

/// Extensible pieces other than the top (or single) piece are blank so a
/// tall delimiter yields one character.
#[rustfmt::skip]
static OMX: [&str; 128] = [
    "(", ")", "[", "]", "⌊", "⌋", "⌈", "⌉", "{", "}", "⟨", "⟩", "|", "∥", "/", "∖",
    "(", ")", "(", ")", "[", "]", "⌊", "⌋", "⌈", "⌉", "{", "}", "⟨", "⟩", "/", "∖",
    "(", ")", "[", "]", "⌊", "⌋", "⌈", "⌉", "{", "}", "⟨", "⟩", "/", "∖", "/", "∖",
    "(", ")", "[", "]", "", "", "", "", "{", "}", "", "", "", "", "", "",
    "", "", "", "", "⟨", "⟩", "⨆", "⨆", "∮", "∮", "⨀", "⨀", "⨁", "⨁", "⨂", "⨂",
    "∑", "∏", "∫", "⋃", "⋂", "⨄", "⋀", "⋁", "∑", "∏", "∫", "⋃", "⋂", "⨄", "⋀", "⋁",
    "∐", "∐", "ˆ", "ˆ", "ˆ", "˜", "˜", "˜", "[", "]", "⌊", "⌋", "⌈", "⌉", "{", "}",
    "√", "√", "√", "√", "√", "", "", "", "", "", "", "", "", "", "", "",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// TeX math font codes decode to the right Unicode characters.
    #[test]
    fn math_fonts_decode_to_unicode() {
        assert_eq!(decode(table("CMMI10").unwrap(), &[0x0C, 0x3B, 0x78]), "β,x");
        assert_eq!(decode(table("cmsy7").unwrap(), &[0x6A, 0x00, 0x14]), "|−≤");
        assert_eq!(decode(table("CMEX10").unwrap(), &[0x50, 0x42]), "∑");
        assert_eq!(decode(table("CMR10").unwrap(), &[0x0B, 0x3D]), "ff=");
        assert!(table("CMTT10").is_none());
        assert!(table("Helvetica").is_none());
    }
}
