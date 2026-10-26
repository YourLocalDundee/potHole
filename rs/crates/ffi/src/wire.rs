//! The bytes that cross JNI: little-endian numbers, and text as a u32 byte length then UTF-8. Kotlin reads and writes
//! them with a `ByteBuffer` (`Wire.kt`), so neither side parses JSON. (The plan named rkyv for these; its archived
//! layout, with relative pointers, would need a hand-written reader on the Kotlin side, so the buffers are plain.)
//!
//! Every answer starts with a u8: 0 for an answer, 1 for an error with its message.

/// Writes an answer.
#[derive(Default)]
pub struct Out(Vec<u8>);

impl Out {
    pub fn ok() -> Out {
        Out(vec![0])
    }

    pub fn error(message: &str) -> Vec<u8> {
        let mut o = Out(vec![1]);
        o.text(message);
        o.0
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// NaN for none.
    pub fn f64(&mut self, v: f64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn text(&mut self, v: &str) -> &mut Self {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
        self
    }

    pub fn finish(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}

/// Reads a request.
pub struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    pub fn new(bytes: &'a [u8]) -> In<'a> {
        In(bytes)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err("the request ended early".into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }

    pub fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    /// Nothing left to read (a request from an older build that ends before newer fields).
    pub fn at_end(&self) -> bool {
        self.0.is_empty()
    }

    /// Past an answer's first byte, which must say it's an answer (tests).
    #[cfg(test)]
    pub fn skip_ok(mut self) -> Self {
        assert_eq!(self.u8(), Ok(0), "an error answer");
        self
    }

    pub fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn text(&mut self) -> Result<&'a str, String> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.take(n)?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut o = Out::default();
        o.u8(7).u32(70_000).f64(f64::NAN).f64(2.5).text("Blue Dream");
        let bytes = o.finish();
        let mut i = In::new(&bytes);
        assert_eq!(i.u8().unwrap(), 7);
        assert_eq!(i.u32().unwrap(), 70_000);
        assert!(i.f64().unwrap().is_nan());
        assert_eq!(i.f64().unwrap(), 2.5);
        assert_eq!(i.text().unwrap(), "Blue Dream");
        assert!(i.u8().is_err());
        assert_eq!(Out::error("no")[0], 1);
    }
}
