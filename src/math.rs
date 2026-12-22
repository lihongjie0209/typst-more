//! Formula structure shared by the Word reader and the Typst frame exporter.
#[derive(Debug, PartialEq)]
pub(crate) enum FractionKind {
    Bar,
    NoBar,
    Linear,
    Skewed,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Math {
    Atom(String),
    Arrow(bool, Box<Self>),
    Array(Vec<Self>),
    Border {
        visible: [bool; 4],
        strike: bool,
        body: Box<Self>,
    },
    Fenced {
        open: String,
        close: String,
        sep: String,
        args: Vec<Self>,
    },
    Operator(String),
    Function(Box<Self>, Box<Self>),
    Accent(char, Box<Self>),
    Bar(bool, Box<Self>),
    Brace(bool, Box<Self>),
    Bound {
        upper: bool,
        base: Box<Self>,
        value: Box<Self>,
    },
    Pre {
        base: Box<Self>,
        sub: Option<Box<Self>>,
        sup: Option<Box<Self>>,
    },

    Matrix {
        open: String,
        close: String,
        rows: Vec<Vec<Self>>,
    },
    Nary {
        symbol: String,
        sub: Option<Box<Self>>,
        sup: Option<Box<Self>>,
        body: Vec<Self>,
    },
    Limit(Box<Self>),
    Differential(String),
    Row(Vec<Self>),
    Fraction(FractionKind, Box<Self>, Box<Self>),
    Radical {
        index: Option<Box<Self>>,
        body: Box<Self>,
    },
    Script {
        base: Box<Self>,
        sub: Option<Box<Self>>,
        sup: Option<Box<Self>>,
    },
}

impl Math {
    pub fn nary_symbol(s: &str) -> bool {
        matches!(s, "∑" | "∏" | "∫" | "∬" | "∭" | "∮" | "∯" | "∰")
    }

    // A Typst attachment has no operand slot. Bind the following term up to
    // the next top-level sum or relation. Work backwards for nested operators.
    pub fn bind_operators(items: Vec<Self>) -> Self {
        let mut stack = Vec::new();
        for mut item in items.into_iter().rev() {
            if let Self::Nary { body, .. } = &mut item {
                while let Some(next) = stack.last() {
                    if matches!(next, Self::Atom(s) if matches!(s.as_str(), "+" | "−" | "-" | "=" | "<" | ">" | "≤" | "≥" | "≠" | "," | ";"))
                    {
                        break;
                    }
                    body.push(stack.pop().unwrap());
                }
            }
            stack.push(item);
        }
        stack.reverse();
        Self::Row(stack)
    }
}

#[cfg(test)]
mod tests {
    use super::Math::{self, Atom, Nary, Row};

    #[test]
    fn nested_operators_end_at_outer_relation() {
        let op = |symbol: &str, body| Nary {
            symbol: symbol.into(),
            sub: None,
            sup: None,
            body,
        };
        let atom = |s: &str| Atom(s.into());
        let result = Math::bind_operators(vec![
            op("∑", vec![]),
            op("∏", vec![]),
            atom("x"),
            atom("="),
            atom("y"),
        ]);
        assert_eq!(
            result,
            Row(vec![
                op("∑", vec![op("∏", vec![atom("x")])]),
                atom("="),
                atom("y"),
            ])
        );
    }
}
