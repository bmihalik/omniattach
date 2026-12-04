// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Unicode math characters to LaTeX, shared by the PDF and Office math readers: math
//! alphanumeric variants (bold, script, ...), Greek letters, operators, relations,
//! accents and the function names typeset upright.

/// Font-level style of a glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// Math italic or plain variables.
    Italic,
    /// Upright roman (function names, digits, text inside math).
    Upright,
    /// Bold.
    Bold,
    /// Bold italic.
    BoldItalic,
    /// Font-level alphabets (msbm, eufm, rsfs).
    DoubleStruck,
    /// Fraktur alphabet.
    Fraktur,
    /// Script alphabet.
    Script,
}

/// Mathematical alphanumeric variant of a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Variant {
    /// No variant.
    Plain,
    /// Bold.
    Bold,
    /// Bold italic.
    BoldItalic,
    /// Script.
    Script,
    /// Fraktur.
    Fraktur,
    /// Double-struck, as in ℝ.
    DoubleStruck,
    /// Sans-serif.
    Sans,
    /// Monospace.
    Mono,
}

/// Upper-case Greek letters in the order of the math alphanumeric blocks.
const GREEK_UPPER: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ";
/// Lower-case Greek letters in the order of the math alphanumeric blocks.
const GREEK_LOWER: &str = "αβγδεζηθικλμνξοπρςστυφχψω";

/// Decode U+1D400..U+1D7FF and the letterlike exceptions to a base
/// character and variant.
pub(crate) fn alphanumeric(c: char) -> Option<(char, Variant)> {
    let letterlike = match c {
        'ℎ' => Some(('h', Variant::Plain)),
        'ℬ' => Some(('B', Variant::Script)),
        'ℰ' => Some(('E', Variant::Script)),
        'ℱ' => Some(('F', Variant::Script)),
        'ℋ' => Some(('H', Variant::Script)),
        'ℐ' => Some(('I', Variant::Script)),
        'ℒ' => Some(('L', Variant::Script)),
        'ℳ' => Some(('M', Variant::Script)),
        'ℛ' => Some(('R', Variant::Script)),
        'ℯ' => Some(('e', Variant::Script)),
        'ℊ' => Some(('g', Variant::Script)),
        'ℴ' => Some(('o', Variant::Script)),
        'ℭ' => Some(('C', Variant::Fraktur)),
        'ℌ' => Some(('H', Variant::Fraktur)),
        'ℨ' => Some(('Z', Variant::Fraktur)),
        'ℂ' => Some(('C', Variant::DoubleStruck)),
        'ℍ' => Some(('H', Variant::DoubleStruck)),
        'ℕ' => Some(('N', Variant::DoubleStruck)),
        'ℙ' => Some(('P', Variant::DoubleStruck)),
        'ℚ' => Some(('Q', Variant::DoubleStruck)),
        'ℝ' => Some(('R', Variant::DoubleStruck)),
        'ℤ' => Some(('Z', Variant::DoubleStruck)),
        _ => None,
    };
    if letterlike.is_some() {
        return letterlike;
    }
    let n = c as u32;
    if !(0x1D400..=0x1D7FF).contains(&n) {
        return None;
    }
    let latin = [
        (0x1D400, Variant::Bold),
        (0x1D434, Variant::Plain),
        (0x1D468, Variant::BoldItalic),
        (0x1D49C, Variant::Script),
        (0x1D4D0, Variant::Script),
        (0x1D504, Variant::Fraktur),
        (0x1D538, Variant::DoubleStruck),
        (0x1D56C, Variant::Fraktur),
        (0x1D5A0, Variant::Sans),
        (0x1D5D4, Variant::Sans),
        (0x1D608, Variant::Sans),
        (0x1D63C, Variant::Sans),
        (0x1D670, Variant::Mono),
    ];
    for (start, variant) in latin {
        if (start..start + 52).contains(&n) {
            let k = n - start;
            let base = if k < 26 {
                b'A' + k as u8
            } else {
                b'a' + (k - 26) as u8
            };
            return Some((base as char, variant));
        }
    }
    let greek = [
        (0x1D6A8, Variant::Bold),
        (0x1D6E2, Variant::Plain),
        (0x1D71C, Variant::BoldItalic),
        (0x1D756, Variant::Bold),
        (0x1D790, Variant::BoldItalic),
    ];
    for (start, variant) in greek {
        if (start..start + 58).contains(&n) {
            let k = (n - start) as usize;
            let c = match k {
                0..=24 => GREEK_UPPER.chars().nth(k)?,
                25 => '∇',
                26..=50 => GREEK_LOWER.chars().nth(k - 26)?,
                51 => '∂',
                52 => 'ϵ',
                53 => 'ϑ',
                54 => 'ϰ',
                55 => 'ϕ',
                56 => 'ϱ',
                _ => 'ϖ',
            };
            return Some((c, variant));
        }
    }
    let digits = [
        (0x1D7CE, Variant::Bold),
        (0x1D7D8, Variant::DoubleStruck),
        (0x1D7E2, Variant::Sans),
        (0x1D7EC, Variant::Sans),
        (0x1D7F6, Variant::Mono),
    ];
    for (start, variant) in digits {
        if (start..start + 10).contains(&n) {
            return Some(((b'0' + (n - start) as u8) as char, variant));
        }
    }
    match n {
        0x1D6A4 => Some(('ı', Variant::Plain)),
        0x1D6A5 => Some(('ȷ', Variant::Plain)),
        _ => None,
    }
}

/// LaTeX for a single non-alphanumeric character, if it needs a command.
pub(crate) fn command(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => r"\alpha",
        'β' => r"\beta",
        'γ' => r"\gamma",
        'δ' => r"\delta",
        'ϵ' => r"\epsilon",
        'ε' => r"\varepsilon",
        'ζ' => r"\zeta",
        'η' => r"\eta",
        'θ' => r"\theta",
        'ϑ' => r"\vartheta",
        'ι' => r"\iota",
        'κ' => r"\kappa",
        'ϰ' => r"\varkappa",
        'λ' => r"\lambda",
        'μ' | 'µ' => r"\mu",
        'ν' => r"\nu",
        'ξ' => r"\xi",
        'π' => r"\pi",
        'ϖ' => r"\varpi",
        'ρ' => r"\rho",
        'ϱ' => r"\varrho",
        'σ' => r"\sigma",
        'ς' => r"\varsigma",
        'τ' => r"\tau",
        'υ' => r"\upsilon",
        'ϕ' => r"\phi",
        'φ' => r"\varphi",
        'χ' => r"\chi",
        'ψ' => r"\psi",
        'ω' => r"\omega",
        'Γ' => r"\Gamma",
        'Δ' => r"\Delta",
        'Θ' | 'ϴ' => r"\Theta",
        'Λ' => r"\Lambda",
        'Ξ' => r"\Xi",
        'Π' => r"\Pi",
        'Σ' => r"\Sigma",
        'Υ' => r"\Upsilon",
        'Φ' => r"\Phi",
        'Ψ' => r"\Psi",
        'Ω' => r"\Omega",
        '−' | '–' => "-",
        '±' => r"\pm",
        '∓' => r"\mp",
        '×' => r"\times",
        '÷' => r"\div",
        '⋅' | '·' => r"\cdot",
        '∗' => r"\ast",
        '∘' => r"\circ",
        '∙' | '•' => r"\bullet",
        '⊕' => r"\oplus",
        '⊖' => r"\ominus",
        '⊗' => r"\otimes",
        '⊘' => r"\oslash",
        '⊙' => r"\odot",
        '∪' => r"\cup",
        '∩' => r"\cap",
        '∧' => r"\wedge",
        '∨' => r"\vee",
        '∖' => r"\setminus",
        '⊎' => r"\uplus",
        '⊔' => r"\sqcup",
        '⊓' => r"\sqcap",
        '⋄' => r"\diamond",
        '≤' | '⩽' => r"\leq",
        '≥' | '⩾' => r"\geq",
        '≠' => r"\neq",
        '≈' => r"\approx",
        '≡' => r"\equiv",
        '∼' | '～' => r"\sim",
        '≃' => r"\simeq",
        '≅' => r"\cong",
        '∝' => r"\propto",
        '≪' => r"\ll",
        '≫' => r"\gg",
        '⊂' => r"\subset",
        '⊃' => r"\supset",
        '⊆' => r"\subseteq",
        '⊇' => r"\supseteq",
        '⊑' => r"\sqsubseteq",
        '⊒' => r"\sqsupseteq",
        '∈' => r"\in",
        '∋' => r"\ni",
        '∉' => r"\notin",
        '≺' => r"\prec",
        '≻' => r"\succ",
        '⪯' => r"\preceq",
        '⪰' => r"\succeq",
        '⊢' => r"\vdash",
        '⊣' => r"\dashv",
        '⊥' => r"\perp",
        '⊤' => r"\top",
        '∥' | '‖' => r"\|",
        '≍' => r"\asymp",
        '≜' => r"\triangleq",
        '≔' => ":=",
        '→' => r"\to",
        '←' => r"\leftarrow",
        '↔' => r"\leftrightarrow",
        '⇒' => r"\Rightarrow",
        '⇐' => r"\Leftarrow",
        '⇔' => r"\Leftrightarrow",
        '↦' => r"\mapsto",
        '↑' => r"\uparrow",
        '↓' => r"\downarrow",
        '⟶' => r"\longrightarrow",
        '⟵' => r"\longleftarrow",
        '⟹' => r"\Longrightarrow",
        '⟺' => r"\Longleftrightarrow",
        '↗' => r"\nearrow",
        '↘' => r"\searrow",
        '∞' => r"\infty",
        '∂' => r"\partial",
        '∇' => r"\nabla",
        '∀' => r"\forall",
        '∃' => r"\exists",
        '¬' => r"\neg",
        '∅' | '⌀' => r"\emptyset",
        'ℓ' => r"\ell",
        'ℏ' => r"\hbar",
        'ℜ' => r"\Re",
        'ℑ' => r"\Im",
        'ℵ' => r"\aleph",
        '℘' => r"\wp",
        'ı' => r"\imath",
        'ȷ' => r"\jmath",
        '′' | '’' => "'",
        '″' => "''",
        '…' => r"\ldots",
        '⋯' => r"\cdots",
        '⋮' => r"\vdots",
        '⋱' => r"\ddots",
        '√' => r"\surd",
        '⟨' | '〈' => r"\langle",
        '⟩' | '〉' => r"\rangle",
        '⌊' => r"\lfloor",
        '⌋' => r"\rfloor",
        '⌈' => r"\lceil",
        '⌉' => r"\rceil",
        '{' => r"\{",
        '}' => r"\}",
        '†' => r"\dagger",
        '‡' => r"\ddagger",
        '⋆' => r"\star",
        '△' => r"\triangle",
        '▹' | '▷' => r"\triangleright",
        '◃' | '◁' => r"\triangleleft",
        '°' => r"^{\circ}",
        '#' => r"\#",
        '%' => r"\%",
        '&' => r"\&",
        '_' => r"\_",
        '$' => r"\$",
        '\\' => r"\backslash",
        '∑' => r"\sum",
        '∏' => r"\prod",
        '∐' => r"\coprod",
        '∫' => r"\int",
        '∬' => r"\iint",
        '∭' => r"\iiint",
        '∮' => r"\oint",
        '∯' => r"\oiint",
        '∰' => r"\oiiint",
        '⋃' => r"\bigcup",
        '⋂' => r"\bigcap",
        '⨁' => r"\bigoplus",
        '⨂' => r"\bigotimes",
        '⨀' => r"\bigodot",
        '⨄' => r"\biguplus",
        '⨆' => r"\bigsqcup",
        '⋀' => r"\bigwedge",
        '⋁' => r"\bigvee",
        _ => return None,
    })
}

/// Accent glyph to its LaTeX command.
pub(crate) fn accent(text: &str) -> Option<&'static str> {
    Some(match text {
        "ˆ" | "^" | "\u{302}" => r"\hat",
        "˜" | "\u{303}" => r"\tilde",
        "¯" | "\u{304}" | "\u{305}" => r"\bar",
        "˙" | "\u{307}" => r"\dot",
        "¨" | "\u{308}" => r"\ddot",
        "ˇ" | "\u{30C}" => r"\check",
        "˘" | "\u{306}" => r"\breve",
        "´" | "\u{301}" => r"\acute",
        "`" | "\u{300}" => r"\grave",
        "˚" | "\u{30A}" => r"\mathring",
        "\u{20D7}" => r"\vec",
        _ => return None,
    })
}

/// Big operators that take limits (or scripts).
pub(crate) fn big_operator(text: &str) -> bool {
    matches!(
        text,
        "∑" | "∏"
            | "∐"
            | "∫"
            | "∬"
            | "∭"
            | "∮"
            | "∯"
            | "∰"
            | "⋃"
            | "⋂"
            | "⨁"
            | "⨂"
            | "⨀"
            | "⨄"
            | "⨆"
            | "⋀"
            | "⋁"
    )
}

/// Upright words typeset with limits underneath in display math.
pub(crate) fn limit_word(text: &str) -> bool {
    matches!(
        text,
        "lim" | "max" | "min" | "sup" | "inf" | "argmax" | "argmin" | "liminf" | "limsup"
    )
}

/// Function names typeset upright with their own LaTeX command (`\sin`, `\log`, ...).
pub(crate) const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "coth", "exp", "log", "ln", "lg", "lim", "liminf", "limsup", "max", "min", "sup", "inf", "det",
    "dim", "ker", "deg", "gcd", "hom", "arg", "Pr",
];

/// Characters that are relations or operators (evidence of an equation).
pub(crate) fn relation(c: char) -> bool {
    matches!(
        c,
        '=' | '<'
            | '>'
            | '≤'
            | '≥'
            | '⩽'
            | '⩾'
            | '≈'
            | '≃'
            | '∼'
            | '≡'
            | '∝'
            | '≠'
            | '∈'
            | '∉'
            | '⊂'
            | '⊆'
            | '⊃'
            | '⊇'
            | '→'
            | '⇒'
            | '⇔'
            | '↦'
            | '≔'
            | '≪'
            | '≫'
            | '≍'
            | '≜'
            | '≅'
            | '⪯'
            | '⪰'
            | '≺'
            | '≻'
            | '∀'
    )
}

/// Character typical of math (not of prose).
pub(crate) fn math_char(c: char) -> bool {
    let n = c as u32;
    relation(c)
        || command(c).is_some_and(|s| {
            s.starts_with('\\') && !matches!(c, '{' | '}' | '#' | '%' | '&' | '_' | '$' | '’')
        })
        || alphanumeric(c).is_some()
        || (0x2200..=0x22FF).contains(&n)
        || (0x27C0..=0x27EF).contains(&n)
        || (0x2980..=0x2AFF).contains(&n)
        || matches!(c, '+' | '−' | '^')
}

/// The LaTeX for one math character in a style: letters and digits with their alphabet variant
/// (bold, script, ...), Greek letters and symbols as commands.
pub(crate) fn symbol(c: char, style: Style) -> String {
    let wrap = |command: &str, inner: &str| format!("\\{command}{{{inner}}}");
    if let Some((base, variant)) = alphanumeric(c) {
        let inner = command(base).map_or_else(|| base.to_string(), str::to_string);
        return match variant {
            Variant::Plain => inner,
            Variant::Bold if base.is_ascii_alphanumeric() => wrap("mathbf", &inner),
            Variant::Bold | Variant::BoldItalic => wrap("boldsymbol", &inner),
            Variant::Script => wrap("mathcal", &inner),
            Variant::Fraktur => wrap("mathfrak", &inner),
            Variant::DoubleStruck => wrap("mathbb", &inner),
            Variant::Sans => wrap("mathsf", &inner),
            Variant::Mono => wrap("mathtt", &inner),
        };
    }
    let inner = command(c).map_or_else(|| c.to_string(), str::to_string);
    let letter = c.is_alphanumeric() || (inner.starts_with('\\') && (c as u32) < 0x400);
    match style {
        Style::DoubleStruck if c.is_ascii_alphanumeric() => wrap("mathbb", &inner),
        Style::Fraktur if c.is_ascii_alphanumeric() => wrap("mathfrak", &inner),
        Style::Script if c.is_ascii_alphabetic() => wrap("mathscr", &inner),
        Style::Bold if c.is_ascii_alphanumeric() => wrap("mathbf", &inner),
        Style::Bold | Style::BoldItalic if letter => wrap("boldsymbol", &inner),
        _ => inner,
    }
}
