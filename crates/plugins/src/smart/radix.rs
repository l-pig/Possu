use super::Suggestion;

pub(super) fn convert(text: &str) -> Option<Suggestion> {
    let (explicit, digits) = match text.split_once(':') {
        Some(("bin", digits)) => (Some(2), digits.trim()),
        Some(("dec", digits)) => (Some(10), digits.trim()),
        Some(("hex", digits)) => (Some(16), digits.trim()),
        Some(_) => return None,
        None => (None, text),
    };
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    let (base, body) = match (explicit, unsigned.as_bytes()) {
        (None, [b'0', b'b' | b'B', ..]) => (2, &unsigned[2..]),
        (None, [b'0', b'x' | b'X', ..]) => (16, &unsigned[2..]),
        _ => (explicit.unwrap_or(10), unsigned),
    };
    if body.starts_with(['+', '-']) {
        return None;
    }
    let n = u128::from_str_radix(body, base).ok()?;
    let sign = if digits.starts_with('-') && n != 0 {
        "-"
    } else {
        ""
    };
    let outputs = [
        (10, "十进制", format!("{sign}{n}")),
        (16, "十六进制", format!("{sign}0x{n:X}")),
        (2, "二进制", format!("{sign}0b{n:b}")),
    ];
    let mut choices = outputs.into_iter().filter(|(radix, ..)| *radix != base);
    let (_, first, a) = choices.next()?;
    let (_, second, b) = choices.next()?;
    Suggestion::choices(
        "radix",
        "进制转换",
        "切换进制",
        vec![
            (a.clone(), format!("{first} · {second} {b}")),
            (b, format!("{second} · {first} {a}")),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::super::recognize;

    #[test]
    fn converts_exactly_and_cycles_only_other_bases() {
        for (input, first, second) in [
            ("255", "0xFF", "0b11111111"),
            ("1010", "0x3F2", "0b1111110010"),
            ("0b1010", "10", "0xA"),
            ("0Xff", "255", "0b11111111"),
            ("-0B101", "-5", "-0x5"),
            ("bin: 0010", "2", "0x2"),
            ("hex: FF", "255", "0b11111111"),
            ("-0", "0x0", "0b0"),
            (
                "dec:1700000000",
                "0x6553F100",
                "0b1100101010100111111000100000000",
            ),
        ] {
            let mut rows = recognize(input);
            let item = &mut rows[0];
            assert_eq!(item.tool, "radix", "{input}");
            assert_eq!(item.value, first);
            item.toggle();
            assert_eq!(item.value, second);
            item.toggle();
            assert_eq!(item.value, first);
        }
        assert_eq!(
            recognize(&u128::MAX.to_string())[0].value,
            format!("0x{:X}", u128::MAX)
        );
    }

    #[test]
    fn invalid_input_and_other_recognizers() {
        for input in [
            "0b102",
            "0xZZ",
            "0x+1",
            "0x",
            "bin:2",
            "hex:food",
            "1.5",
            "FF",
            "0x100000000000000000000000000000000",
        ] {
            assert!(
                recognize(input).iter().all(|r| r.tool != "radix"),
                "{input}"
            );
        }
        for (input, tool) in [
            ("1700000000", "timestamp"),
            ("1700000000123", "timestamp"),
            ("1+2", "calc"),
            ("1024MB", "unit"),
            ("#FF0000", "color"),
        ] {
            assert_eq!(recognize(input)[0].tool, tool);
        }
    }
}
