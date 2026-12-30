//! Arithmetic only. Input length and recursion are capped for live previews.
const INVALID: &str = "请输入完整的算式，例如 (12 + 3) × 4";
struct Parser<'a> {
    rest: &'a str,
    operations: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }
    fn advance(&mut self, ch: char) {
        self.rest = &self.rest[ch.len_utf8()..];
    }

    fn number(&mut self) -> Result<f64, &'static str> {
        let start = self.rest;
        let mut dot = false;
        while let Some(c) = self.rest.chars().next() {
            if c == '.' && !dot {
                dot = true;
            } else if !c.is_ascii_digit() {
                break;
            }
            self.advance(c);
        }
        if self.rest.starts_with(['e', 'E']) {
            self.rest = &self.rest[1..];
            if self.rest.starts_with(['+', '-']) {
                self.rest = &self.rest[1..];
            }
            self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        start[..start.len() - self.rest.len()]
            .parse()
            .map_err(|_| INVALID)
    }

    fn expression(&mut self, min: u8, depth: u8) -> Result<f64, &'static str> {
        if depth > 48 {
            return Err("算式嵌套过深");
        }
        let mut value = match self.peek().ok_or(INVALID)? {
            '(' => {
                self.advance('(');
                let inner = self.expression(0, depth + 1)?;
                if self.peek() != Some(')') {
                    return Err(INVALID);
                }
                self.advance(')');
                inner
            }
            sign @ ('+' | '-' | '−') => {
                self.advance(sign);
                let v = self.expression(3, depth + 1)?;
                if sign == '+' { v } else { -v }
            }
            _ => self.number()?,
        };
        if !value.is_finite() {
            return Err("数字超出范围");
        }
        while let Some(op) = self.peek() {
            let prec = match op {
                '+' | '-' | '−' => 1,
                '*' | '/' | '×' | '÷' => 2,
                '^' => 3,
                '%' => 4,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.advance(op);
            self.operations += 1;
            if op == '%' {
                value /= 100.;
                continue;
            }
            let rhs = self.expression(prec + u8::from(op != '^'), depth + 1)?;
            value = match op {
                '+' => value + rhs,
                '-' | '−' => value - rhs,
                '*' | '×' => value * rhs,
                '/' | '÷' if rhs == 0. => return Err("除数不能为零"),
                '/' | '÷' => value / rhs,
                '^' => value.powf(rhs),
                _ => unreachable!(),
            };
            if !value.is_finite() {
                return Err("结果超出范围或无实数解");
            }
        }
        Ok(value)
    }
}
pub fn calculate(input: &str) -> Result<String, &'static str> {
    let text = input.trim();
    if text.len() > 1024 {
        return Err("算式过长");
    }
    let mut parser = Parser {
        rest: text.strip_prefix('=').unwrap_or(text),
        operations: 0,
    };
    let value = parser.expression(0, 0)?;
    if parser.peek().is_some() || (parser.operations == 0 && !text.starts_with('=')) {
        return Err(INVALID);
    }
    if value == 0. {
        return Ok("0".into());
    }
    // Suppress binary rounding noise without dropping small nonzero values.
    let rounded = format!("{value:.14e}")
        .parse::<f64>()
        .map_err(|_| INVALID)?;
    if !rounded.is_finite() {
        return Err("结果超出范围");
    }
    Ok(
        if value.fract() == 0. && value.abs() <= 9_007_199_254_740_991. {
            value.to_string()
        } else if rounded.abs() < 1e-10 || rounded.abs() >= 1e16 {
            format!("{rounded:e}")
        } else {
            rounded.to_string()
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic() {
        for (expr, result) in [
            ("15*36+20", "560"),
            ("0.1+0.2", "0.3"),
            ("= (2 + 3) × 10%", "0.5"),
            ("-2^2", "-4"),
            ("2^3^2", "512"),
            ("2^-2", "0.25"),
            ("1e-5 ÷ 2", "0.000005"),
            ("=42", "42"),
            ("1-(-2)", "3"),
        ] {
            assert_eq!(calculate(expr), Ok(result.to_owned()), "{expr}");
        }
        for expr in [
            "1/0",
            "2+",
            "0^(-1)",
            "(2+3",
            "*.rs",
            "2**3",
            "2.3.4",
            "1e400+1",
            "0/0",
            "2(3)",
            "12",
            "(-1)^0.5",
            &"(".repeat(100),
        ] {
            assert!(calculate(expr).is_err(), "{expr}");
        }
    }
}
