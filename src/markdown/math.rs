//! Convert the MathML emitted by Typst to common TeX math constructs.
use super::{HtmlElement, attr, block, elements, get, plain};
use unicode_normalization::UnicodeNormalization;

pub(super) fn render(e: &HtmlElement, warnings: &mut Vec<String>) -> String {
    let tex = convert(e, warnings);
    if get(e, attr::mathml::display) == "block" {
        block(&format!("$$\n{tex}\n$$"))
    } else {
        format!("${tex}$")
    }
}

fn token(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfkc() {
        let part = match c {
            'α' => "alpha",
            'β' => "beta",
            'γ' => "gamma",
            'δ' => "delta",
            'ε' => "varepsilon",
            'ζ' => "zeta",
            'η' => "eta",
            'θ' => "theta",
            'ι' => "iota",
            'κ' => "kappa",
            'λ' => "lambda",
            'μ' => "mu",
            'ν' => "nu",
            'ξ' => "xi",
            'π' => "pi",
            'ρ' => "rho",
            'σ' => "sigma",
            'τ' => "tau",
            'υ' => "upsilon",
            'φ' => "varphi",
            'χ' => "chi",
            'ψ' => "psi",
            'ω' => "omega",
            'Γ' => "Gamma",
            'Δ' => "Delta",
            'Θ' => "Theta",
            'Λ' => "Lambda",
            'Ξ' => "Xi",
            'Π' => "Pi",
            'Σ' => "Sigma",
            'Υ' => "Upsilon",
            'Φ' => "Phi",
            'Ψ' => "Psi",
            'Ω' => "Omega",
            '∑' => "sum",
            '∏' => "prod",
            '∫' => "int",
            '∞' => "infty",
            '≤' => "le",
            '≥' => "ge",
            '≠' => "ne",
            '≈' => "approx",
            '×' => "times",
            '⋅' => "cdot",
            '÷' => "div",
            '±' => "pm",
            '→' => "to",
            '∈' => "in",
            '∂' => "partial",
            '∇' => "nabla",
            '−' => {
                out.push('-');
                continue;
            }
            '#' | '$' | '%' | '&' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(c);
                continue;
            }
            '\u{2061}' | '\u{2062}' => continue,
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push('\\');
        out.push_str(part);
    }
    out
}

fn convert(e: &HtmlElement, warnings: &mut Vec<String>) -> String {
    let name = e.tag.resolve();
    let parts: Vec<_> = elements(e).map(|child| convert(child, warnings)).collect();
    match (name.as_str(), parts.as_slice()) {
        ("mi" | "mn" | "mo", _) => token(&plain(e)),
        ("mtext", _) => format!("\\text{{{}}}", token(&plain(e))),
        ("mfrac", [a, b]) => format!("\\frac{{{a}}}{{{b}}}"),
        ("msqrt", _) => format!("\\sqrt{{{}}}", parts.concat()),
        ("mroot", [a, n]) => format!("\\sqrt[{n}]{{{a}}}"),
        ("msub" | "munder", [a, b]) => format!("{a}_{{{b}}}"),
        ("msup" | "mover", [a, b]) => format!("{a}^{{{b}}}"),
        ("msubsup" | "munderover", [a, b, c]) => format!("{a}_{{{b}}}^{{{c}}}"),
        ("mtable", _) => format!("\\begin{{matrix}}{}\\end{{matrix}}", parts.join(" \\\\ ")),
        ("mtr", _) => parts.join(" & "),
        ("mspace", _) => "\\,".into(),
        _ => {
            if !matches!(name.as_str(), "math" | "mrow" | "mtd" | "mstyle") {
                warnings.push(format!("Approximate LaTeX for MathML element {name}"));
            }
            let mut result = String::new();
            for part in parts {
                // Keep adjacent identifiers from extending a TeX control word.
                if part.starts_with(|c: char| c.is_ascii_alphabetic())
                    && result
                        .rsplit_once('\\')
                        .is_some_and(|(_, word)| word.chars().all(|c| c.is_ascii_alphabetic()))
                {
                    result.push(' ');
                }
                result.push_str(&part);
            }
            result
        }
    }
}
