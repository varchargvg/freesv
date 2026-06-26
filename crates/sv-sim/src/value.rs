#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State4 {
    Zero,
    One,
    X,
    Z,
}

impl State4 {
    pub fn to_char(self) -> char {
        match self {
            State4::Zero => '0',
            State4::One => '1',
            State4::X => 'x',
            State4::Z => 'z',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogicVal {
    pub bits: Vec<State4>,
}

impl LogicVal {
    pub fn new_scalar(val: State4) -> Self {
        Self { bits: vec![val] }
    }

    pub fn new_width(width: usize, val: State4) -> Self {
        Self { bits: vec![val; width] }
    }

    pub fn from_u64(val: u64, width: usize) -> Self {
        let mut bits = vec![State4::Zero; width];
        for i in 0..width {
            let bit = (val >> i) & 1;
            bits[width - 1 - i] = if bit == 1 { State4::One } else { State4::Zero };
        }
        Self { bits }
    }

    pub fn to_u64(&self) -> Option<u64> {
        let mut res = 0u64;
        for (i, &b) in self.bits.iter().rev().enumerate() {
            match b {
                State4::Zero => {}
                State4::One => {
                    if i < 64 {
                        res |= 1 << i;
                    }
                }
                State4::X | State4::Z => return None,
            }
        }
        Some(res)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split('\'').collect();
        if parts.len() == 2 {
            let width_str = parts[0];
            let width = if width_str.is_empty() {
                None
            } else {
                Some(width_str.parse::<usize>().ok()?)
            };

            let mut val_part = parts[1];
            let mut _signed = false;
            if val_part.starts_with('s') || val_part.starts_with('S') {
                _signed = true;
                val_part = &val_part[1..];
            }

            if val_part.is_empty() {
                return None;
            }

            let base_char = val_part.chars().next()?.to_ascii_lowercase();
            let digits_part = &val_part[1..];

            // clean digits part by removing underscores
            let cleaned_digits: String = digits_part.chars().filter(|&c| c != '_').collect();
            if cleaned_digits.is_empty() {
                return None;
            }

            let mut bits = Vec::new();

            match base_char {
                'b' => {
                    for c in cleaned_digits.chars() {
                        match c {
                            '0' => bits.push(State4::Zero),
                            '1' => bits.push(State4::One),
                            'x' | 'X' => bits.push(State4::X),
                            'z' | 'Z' | '?' => bits.push(State4::Z),
                            _ => {}
                        }
                    }
                }
                'o' => {
                    for c in cleaned_digits.chars() {
                        match c {
                            'x' | 'X' => {
                                for _ in 0..3 { bits.push(State4::X); }
                            }
                            'z' | 'Z' | '?' => {
                                for _ in 0..3 { bits.push(State4::Z); }
                            }
                            '0'..='7' => {
                                let val = c.to_digit(8).unwrap();
                                for i in (0..3).rev() {
                                    let bit = (val >> i) & 1;
                                    bits.push(if bit == 1 { State4::One } else { State4::Zero });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                'd' => {
                    if cleaned_digits == "x" || cleaned_digits == "X" {
                        bits.push(State4::X);
                    } else if cleaned_digits == "z" || cleaned_digits == "Z" || cleaned_digits == "?" {
                        bits.push(State4::Z);
                    } else {
                        if let Ok(val) = cleaned_digits.parse::<u64>() {
                            let w = width.unwrap_or(32);
                            let mut tmp = vec![State4::Zero; w];
                            for i in 0..w {
                                let bit = (val >> i) & 1;
                                tmp[w - 1 - i] = if bit == 1 { State4::One } else { State4::Zero };
                            }
                            return Some(Self { bits: tmp });
                        } else {
                            return None;
                        }
                    }
                }
                'h' => {
                    for c in cleaned_digits.chars() {
                        match c {
                            'x' | 'X' => {
                                for _ in 0..4 { bits.push(State4::X); }
                            }
                            'z' | 'Z' | '?' => {
                                for _ in 0..4 { bits.push(State4::Z); }
                            }
                            _ => {
                                if let Some(val) = c.to_digit(16) {
                                    for i in (0..4).rev() {
                                        let bit = (val >> i) & 1;
                                        bits.push(if bit == 1 { State4::One } else { State4::Zero });
                                    }
                                }
                            }
                        }
                    }
                }
                _ => return None,
            }

            if bits.is_empty() {
                return None;
            }

            // Adjust width if specified
            if let Some(w) = width {
                while bits.len() < w {
                    let pad = match bits.first() {
                        Some(State4::X) => State4::X,
                        Some(State4::Z) => State4::Z,
                        _ => State4::Zero,
                    };
                    bits.insert(0, pad);
                }
                if bits.len() > w {
                    bits.drain(0..(bits.len() - w));
                }
            }

            return Some(Self { bits });
        }
        None
    }

    pub fn to_string(&self) -> String {
        let mut s = format!("{}'b", self.bits.len());
        for b in &self.bits {
            s.push(b.to_char());
        }
        s
    }

    pub fn is_true(&self) -> bool {
        self.bits.iter().any(|&b| b == State4::One)
    }

    pub fn bitwise_and(&self, other: &Self) -> Self {
        let max_len = std::cmp::max(self.bits.len(), other.bits.len());
        let mut result = vec![State4::Zero; max_len];
        for i in 0..max_len {
            let a = self.get_bit_extended(i);
            let b = other.get_bit_extended(i);
            result[max_len - 1 - i] = match (a, b) {
                (State4::Zero, _) | (_, State4::Zero) => State4::Zero,
                (State4::One, State4::One) => State4::One,
                _ => State4::X,
            };
        }
        Self { bits: result }
    }

    pub fn bitwise_or(&self, other: &Self) -> Self {
        let max_len = std::cmp::max(self.bits.len(), other.bits.len());
        let mut result = vec![State4::Zero; max_len];
        for i in 0..max_len {
            let a = self.get_bit_extended(i);
            let b = other.get_bit_extended(i);
            result[max_len - 1 - i] = match (a, b) {
                (State4::One, _) | (_, State4::One) => State4::One,
                (State4::Zero, State4::Zero) => State4::Zero,
                _ => State4::X,
            };
        }
        Self { bits: result }
    }

    pub fn bitwise_xor(&self, other: &Self) -> Self {
        let max_len = std::cmp::max(self.bits.len(), other.bits.len());
        let mut result = vec![State4::Zero; max_len];
        for i in 0..max_len {
            let a = self.get_bit_extended(i);
            let b = other.get_bit_extended(i);
            result[max_len - 1 - i] = match (a, b) {
                (State4::Zero, State4::Zero) | (State4::One, State4::One) => State4::Zero,
                (State4::Zero, State4::One) | (State4::One, State4::Zero) => State4::One,
                _ => State4::X,
            };
        }
        Self { bits: result }
    }

    pub fn bitwise_not(&self) -> Self {
        let mut result = Vec::new();
        for b in &self.bits {
            result.push(match b {
                State4::Zero => State4::One,
                State4::One => State4::Zero,
                State4::X | State4::Z => State4::X,
            });
        }
        Self { bits: result }
    }

    fn get_bit_extended(&self, index: usize) -> State4 {
        if index < self.bits.len() {
            self.bits[self.bits.len() - 1 - index]
        } else {
            State4::Zero
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logic_val_parsing() {
        // Hex
        let hex_val = LogicVal::parse("8'hA5").unwrap();
        assert_eq!(hex_val.bits.len(), 8);
        assert_eq!(hex_val.to_u64().unwrap(), 0xA5);

        // Binary with underscores
        let bin_val = LogicVal::parse("4'b1_0_1_0").unwrap();
        assert_eq!(bin_val.bits.len(), 4);
        assert_eq!(bin_val.to_u64().unwrap(), 10);

        // Octal
        let oct_val = LogicVal::parse("6'o70").unwrap();
        assert_eq!(oct_val.bits.len(), 6);
        assert_eq!(oct_val.to_u64().unwrap(), 0o70);

        // Decimal
        let dec_val = LogicVal::parse("10'd123").unwrap();
        assert_eq!(dec_val.bits.len(), 10);
        assert_eq!(dec_val.to_u64().unwrap(), 123);

        // Signed hex
        let signed_val = LogicVal::parse("8'shFF").unwrap();
        assert_eq!(signed_val.bits.len(), 8);
        assert_eq!(signed_val.to_u64().unwrap(), 255);
    }
}
