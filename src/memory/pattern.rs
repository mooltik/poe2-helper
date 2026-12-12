use anyhow::{anyhow, Result};

pub struct ParsedPattern {
    pub bytes: Vec<Option<u8>>,
    pub skip: usize,
}

impl ParsedPattern {
    pub fn parse(pat: &str) -> Result<Self> {
        let mut bytes = Vec::new();
        let mut skip = 0usize;
        for tok in pat.split_whitespace() {
            if tok == "^" {
                skip = bytes.len();
            } else if tok == "??" || tok == "?" {
                bytes.push(None);
            } else {
                let val = u8::from_str_radix(tok, 16)
                    .map_err(|e| anyhow!("invalid hex byte '{tok}': {e}"))?;
                bytes.push(Some(val));
            }
        }
        if bytes.is_empty() {
            return Err(anyhow!("empty pattern"));
        }
        Ok(Self { bytes, skip })
    }

    pub fn find_unique(&self, haystack: &[u8]) -> Result<usize> {
        let pat_len = self.bytes.len();
        if haystack.len() < pat_len {
            return Err(anyhow!("haystack smaller than pattern"));
        }
        // Anchor on the first fixed byte for fast scanning
        let (anchor_idx, anchor_val) = self
            .bytes
            .iter()
            .enumerate()
            .find_map(|(i, b)| b.map(|v| (i, v)))
            .ok_or_else(|| anyhow!("pattern has no fixed bytes"))?;

        let end = haystack.len() - pat_len;
        let mut found = None;
        let mut pos = anchor_idx;
        let limit = end + anchor_idx;
        while pos <= limit {
            if let Some(rel) = haystack[pos..=limit].iter().position(|&b| b == anchor_val) {
                let cand = pos + rel - anchor_idx;
                let mut ok = true;
                for (i, expected) in self.bytes.iter().enumerate() {
                    if let Some(v) = expected {
                        if haystack[cand + i] != *v {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    if found.is_some() {
                        return Err(anyhow!("pattern matched multiple locations"));
                    }
                    found = Some(cand + self.skip);
                }
                pos = cand + anchor_idx + 1;
            } else {
                break;
            }
        }
        found.ok_or_else(|| anyhow!("pattern not found"))
    }
}

pub fn resolve_rip_relative(buf: &[u8], module_base: u64, disp_offset: usize) -> Option<u64> {
    if disp_offset.checked_add(4)? > buf.len() {
        return None;
    }
    let rel = i32::from_le_bytes(buf[disp_offset..disp_offset + 4].try_into().ok()?);
    let next_rip = module_base + disp_offset as u64 + 4;
    Some((next_rip as i64 + rel as i64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_wildcard_and_caret() {
        let pat = ParsedPattern::parse("48 39 2D ^ ?? ?? ?? ?? 0F 85").unwrap();
        assert_eq!(pat.skip, 3);
        let buf = [0x90, 0x48, 0x39, 0x2D, 0x10, 0x00, 0x00, 0x00, 0x0F, 0x85, 0xAA];
        let off = pat.find_unique(&buf).unwrap();
        assert_eq!(off, 4);
        assert_eq!(resolve_rip_relative(&buf, 0x140000000, off).unwrap(), 0x140000018);
    }
}
