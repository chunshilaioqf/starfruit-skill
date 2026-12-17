//! 紧凑二进制 JSON 编码（SFB v1）：协商 `enc=bin` 后替代文本 JSON 帧，
//! 去掉引号/括号/转义等 JSON 语法开销，减少传输量并跳过文本帧 UTF-8 校验。
//!
//! 标签字节：
//! - `0x00` null / `0x01` false / `0x02` true
//! - `0x03` u8 / `0x04` u16 / `0x05` u32 / `0x06` u64（大端，非负整数取最窄）
//! - `0x07` i64（大端，负整数）/ `0x08` f64（大端）
//! - `0x09` str（u8 长度）/ `0x0A` str（u32 长度），UTF-8
//! - `0x0B` arr（u8 个数）/ `0x0C` arr（u32 个数）
//! - `0x0D` obj（u8 个数）/ `0x0E` obj（u32 个数），键为 str
//!
//! 三语言子节点（Rust/Python/Node.js）实现同一格式，见 docs/protocol.md §4.1。

use serde_json::Value;

const MAX_DEPTH: usize = 64;

pub fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    enc(v, &mut out);
    out
}

fn enc(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.push(0x00),
        Value::Bool(false) => out.push(0x01),
        Value::Bool(true) => out.push(0x02),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                if u <= u8::MAX as u64 {
                    out.push(0x03);
                    out.push(u as u8);
                } else if u <= u16::MAX as u64 {
                    out.push(0x04);
                    out.extend_from_slice(&(u as u16).to_be_bytes());
                } else if u <= u32::MAX as u64 {
                    out.push(0x05);
                    out.extend_from_slice(&(u as u32).to_be_bytes());
                } else {
                    out.push(0x06);
                    out.extend_from_slice(&u.to_be_bytes());
                }
            } else if let Some(i) = n.as_i64() {
                out.push(0x07);
                out.extend_from_slice(&i.to_be_bytes());
            } else if let Some(f) = n.as_f64() {
                out.push(0x08);
                out.extend_from_slice(&f.to_be_bytes());
            } else {
                out.push(0x00);
            }
        }
        Value::String(s) => enc_str(s, out),
        Value::Array(a) => {
            if a.len() < 256 {
                out.push(0x0B);
                out.push(a.len() as u8);
            } else {
                out.push(0x0C);
                out.extend_from_slice(&(a.len() as u32).to_be_bytes());
            }
            for item in a {
                enc(item, out);
            }
        }
        Value::Object(o) => {
            if o.len() < 256 {
                out.push(0x0D);
                out.push(o.len() as u8);
            } else {
                out.push(0x0E);
                out.extend_from_slice(&(o.len() as u32).to_be_bytes());
            }
            for (k, val) in o {
                enc_str(k, out);
                enc(val, out);
            }
        }
    }
}

fn enc_str(s: &str, out: &mut Vec<u8>) {
    let b = s.as_bytes();
    if b.len() < 256 {
        out.push(0x09);
        out.push(b.len() as u8);
    } else {
        out.push(0x0A);
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(b);
}

pub fn decode(buf: &[u8]) -> Result<Value, String> {
    let mut r = Reader { buf, pos: 0 };
    let v = dec(&mut r, 0)?;
    if r.pos != buf.len() {
        return Err("二进制帧末尾有多余字节".into());
    }
    Ok(v)
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.buf.len() {
            return Err("二进制帧截断".into());
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn be(&mut self, n: usize) -> Result<u64, String> {
        let b = self.take(n)?;
        let mut v = 0u64;
        for x in b {
            v = (v << 8) | *x as u64;
        }
        Ok(v)
    }

    fn len(&mut self, wide: bool) -> Result<usize, String> {
        Ok(if wide { self.be(4)? as usize } else { self.u8()? as usize })
    }

    fn str(&mut self, wide: bool) -> Result<String, String> {
        let n = self.len(wide)?;
        let b = self.take(n)?;
        std::str::from_utf8(b)
            .map(str::to_string)
            .map_err(|_| "二进制帧字符串不是合法 UTF-8".into())
    }
}

fn dec(r: &mut Reader, depth: usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err("二进制帧嵌套过深".into());
    }
    let tag = r.u8()?;
    match tag {
        0x00 => Ok(Value::Null),
        0x01 => Ok(Value::Bool(false)),
        0x02 => Ok(Value::Bool(true)),
        0x03 => Ok(Value::from(r.u8()?)),
        0x04 => Ok(Value::from(r.be(2)? as u16)),
        0x05 => Ok(Value::from(r.be(4)? as u32)),
        0x06 => Ok(Value::from(r.be(8)?)),
        0x07 => Ok(Value::from(r.be(8)? as i64)),
        0x08 => {
            let f = f64::from_bits(r.be(8)?);
            Ok(serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null))
        }
        0x09 => Ok(Value::String(r.str(false)?)),
        0x0A => Ok(Value::String(r.str(true)?)),
        0x0B | 0x0C => {
            let n = r.len(tag == 0x0C)?;
            let mut a = Vec::with_capacity(n.min(1024));
            for _ in 0..n {
                a.push(dec(r, depth + 1)?);
            }
            Ok(Value::Array(a))
        }
        0x0D | 0x0E => {
            let n = r.len(tag == 0x0E)?;
            let mut o = serde_json::Map::new();
            for _ in 0..n {
                let k = match dec(r, depth + 1)? {
                    Value::String(s) => s,
                    _ => return Err("二进制帧对象键不是字符串".into()),
                };
                o.insert(k, dec(r, depth + 1)?);
            }
            Ok(Value::Object(o))
        }
        _ => Err(format!("未知二进制标签 0x{tag:02x}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 往返_典型消息帧() {
        let v = serde_json::json!({
            "from": "worker-a", "to": "manager", "type": "task",
            "text": "你好，starfruit！\"引号\"与\\反斜杠", "ts": "2026-12-18 10:00:00",
        });
        let b = encode(&v);
        assert_eq!(decode(&b).unwrap(), v);
        assert!(b.len() < v.to_string().len());
    }

    #[test]
    fn 往返_各类型数值与嵌套() {
        let v = serde_json::json!({
            "null": null, "t": true, "f": false,
            "u8": 255, "u16": 65535, "u32": 4294967295u64, "u64": 18446744073709551615u64,
            "neg": -42, "float": 3.14,
            "arr": [1, "二", [3, [4]]],
            "obj": { "k": { "deep": [null, true] } },
            "long": "x".repeat(600),
        });
        assert_eq!(decode(&encode(&v)).unwrap(), v);
    }

    #[test]
    fn 解码_截断与非法标签报错() {
        assert!(decode(&[0x09, 0x05, b'a']).is_err());
        assert!(decode(&[0xFF]).is_err());
        assert!(decode(&[0x00, 0x00]).is_err());
    }

    #[test]
    fn 二进制比_json_更省字节() {
        let v = serde_json::json!({
            "from": "worker-rs", "to": "worker-py", "type": "status",
            "text": "构建完成，全部测试通过", "ts": "2026-12-18 09:30:00",
        });
        let json_len = v.to_string().as_bytes().len();
        let bin_len = encode(&v).len();
        assert!(bin_len < json_len, "bin={bin_len} json={json_len}");
    }
}