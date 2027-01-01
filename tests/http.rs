// Packet framing comparisons for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
// The length and seeded packet cases follow tools/slang-unit-test/unit-test-process.cpp.
use rslang::{
    http::{HttpHeader, HttpPacketConnection, ReadError, ReadState},
    include_system::{FAIL, OK, SlangResult},
    platform::NOT_AVAILABLE,
    random_generator,
    stream::{BufferedReadStream, FileAccess, MemoryStream, OwnedMemoryStream, SeekOrigin, Stream},
};

#[test]
fn header_length_validation_and_storage() {
    let mut h = HttpHeader::default();
    assert_eq!(h.parse(b"Content-Length: 4\r\n\r\n"), OK);
    assert_eq!(h.content_length, 4);
    for bad in [
        b"Content-Length: -1\r\n\r\n".as_slice(),
        b"Content-Length: not-a-number\r\n\r\n",
    ] {
        assert_eq!(h.parse(bad), FAIL);
    }
    assert_eq!(
        h.parse(b"X: a\r\nX: b\r\nContent-Type: text/json; charset=UTF-8\r\n\r\n"),
        OK
    );
    assert_eq!(h.index_of_key(b"X"), Some(0));
    assert_eq!(h.mime_type.bytes(), b"text/json");
    assert_eq!(h.encoding.bytes(), b"UTF-8");
    let range = h.header.bytes().as_ptr_range();
    for pair in &h.value_pairs {
        assert!(range.contains(&pair.key.as_ptr()));
        assert!(range.contains(&pair.value.as_ptr()));
    }
    assert!(range.contains(&h.encoding.as_ptr()));
    h.reset();
    assert!(h.value_pairs.is_empty() && h.encoding.is_empty() && h.header.is_empty());
}

#[test]
fn seeded_packet_round_trip() {
    let mut generator = random_generator::create(10000);
    let mut output = OwnedMemoryStream::new(FileAccess::Write);
    let mut payloads = Vec::new();
    {
        let mut writer = HttpPacketConnection::new(BufferedReadStream::new(None), &mut output);
        for _ in 0..100 {
            let mut payload = vec![0; generator.next_int32_up_to(8192) as usize];
            generator.next_data(&mut payload);
            assert_eq!(writer.write(&payload), OK);
            payloads.push(payload);
        }
    }
    let mut sink = OwnedMemoryStream::new(FileAccess::Read);
    let input = BufferedReadStream::new(Some(Box::new(MemoryStream::borrowed(
        output.contents(),
        FileAccess::Read,
    ))));
    let mut reader = HttpPacketConnection::new(input, &mut sink);
    for payload in payloads {
        assert_eq!(reader.wait_for_result(1000), OK);
        assert_eq!(reader.content(), payload);
        reader.consume_content();
    }
    assert_eq!(reader.wait_for_result(1000), FAIL);
    assert_eq!(reader.read_state(), ReadState::Closed);
    assert_eq!(reader.read_error(), ReadError::None);
    assert_eq!(reader.write(b"x"), FAIL);
}

struct ProbeStream<'a> {
    bytes: &'a [u8],
    limit: usize,
    idle: bool,
    writes: usize,
}
impl Stream for ProbeStream<'_> {
    fn position(&mut self) -> i64 {
        0
    }
    fn seek(&mut self, _: SeekOrigin, _: i64) -> SlangResult {
        NOT_AVAILABLE
    }
    fn read(&mut self, to: &mut [u8], count: &mut usize) -> SlangResult {
        if self.idle {
            self.idle = false;
            *count = 0;
            return OK;
        }
        *count = to.len().min(self.limit).min(self.bytes.len());
        if self.limit == 0 {
            return NOT_AVAILABLE;
        }
        to[..*count].copy_from_slice(&self.bytes[..*count]);
        self.bytes = &self.bytes[*count..];
        OK
    }
    fn write(&mut self, _: &[u8]) -> SlangResult {
        self.writes += 1;
        if self.writes == 1 { OK } else { NOT_AVAILABLE }
    }
    fn is_end(&self) -> bool {
        self.bytes.is_empty()
    }
    fn can_read(&self) -> bool {
        true
    }
    fn can_write(&self) -> bool {
        true
    }
    fn close(&mut self) {
        self.bytes = &[];
    }
    fn flush(&mut self) -> SlangResult {
        NOT_AVAILABLE
    }
}
fn source(bytes: &[u8], limit: usize) -> BufferedReadStream<'_> {
    BufferedReadStream::new(Some(Box::new(ProbeStream {
        bytes,
        limit,
        idle: limit == 7,
        writes: 0,
    })))
}
#[test]
fn final_packet_and_read_errors() {
    let mut out = OwnedMemoryStream::new(FileAccess::Write);
    for (bytes, limit, error) in [
        (b"X".as_slice(), 0, ReadError::Stream),
        (b"bad\r\n\r\n", 1, ReadError::InvalidHeader),
        (b"Content-Length: 3\r\n\r\nx", 4, ReadError::UnexpectedEnd),
        (b"Content-", 3, ReadError::UnexpectedEnd),
    ] {
        let mut connection = HttpPacketConnection::new(source(bytes, limit), &mut out);
        let status = connection.wait_for_result(1000);
        assert!(status < 0);
        assert_eq!(connection.read_error(), error);
        assert_eq!(connection.update(), status);
    }
    let mut conn = HttpPacketConnection::new(source(b"Content-Length: 2\r\n\r\nxy", 1), &mut out);
    assert_eq!(conn.wait_for_result(0), FAIL);
    assert!(conn.is_active());
    assert_eq!(conn.wait_for_result(-1), OK);
    assert_eq!(conn.content(), b"xy");
    conn.consume_content();
    assert_eq!(conn.update(), OK);
    assert_eq!(conn.read_state(), ReadState::Closed);
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use rslang::slang_string::StringBuilder;
    use std::{
        env,
        fmt::Write,
        io::Write as _,
        process::{Command, Stdio},
    };

    fn hex(out: &mut String, data: &[u8]) {
        for b in data {
            write!(out, "{b:02x}").unwrap();
        }
    }
    fn header(out: &mut String, h: &HttpHeader) {
        write!(
            out,
            "{} {} {} ",
            u8::from(h.header.as_slice().0.is_some()),
            h.content_length,
            h.index_of_key(b"X").map_or(-1, |i| i as isize)
        )
        .unwrap();
        for value in [h.header.bytes(), h.mime_type.bytes(), h.encoding.bytes()] {
            hex(out, value);
            out.push(' ');
        }
        for p in &h.value_pairs {
            hex(out, &p.key);
            out.push('=');
            hex(out, &p.value);
            out.push(',');
        }
        let mut b = StringBuilder::default();
        h.append(&mut b);
        out.push(' ');
        hex(out, b.bytes());
        out.push('\n');
    }

    fn packets(out: &mut String, bytes: &[u8], limit: usize) {
        let mut wire = OwnedMemoryStream::new(FileAccess::Write);
        let mut conn = HttpPacketConnection::new(source(bytes, limit), &mut wire);
        let state = |out: &mut String, result: SlangResult, c: &HttpPacketConnection<'_>| {
            writeln!(
                out,
                "{result} {} {} {}{}{}",
                c.read_state() as i32,
                c.read_error() as i32,
                u8::from(c.is_active()),
                u8::from(c.has_header()),
                u8::from(c.has_content())
            )
            .unwrap();
        };
        state(out, conn.wait_for_result(0), &conn);
        for _ in 0..8 {
            if !conn.is_active() {
                break;
            }
            state(out, conn.wait_for_result(1000), &conn);
            if !conn.has_content() {
                break;
            }
            header(out, conn.read_header());
            let data = conn.content().to_vec();
            writeln!(out, "{}", conn.write(&data)).unwrap();
            conn.consume_content();
        }
        state(out, conn.update(), &conn);
        state(out, conn.wait_for_result(0), &conn);
        state(out, conn.update(), &conn);
        drop(conn);
        hex(out, wire.contents());
        out.push('\n');
    }

    #[test]
    #[ignore = "requires pinned native HTTP probe"]
    fn headers_and_stream_transitions_match_slang() {
        let inputs: &[&[u8]] = &[
            b"",
            b"\r\n\r\n",
            b"garbage",
            b"X: a\nwrong\r\n\r\n",
            b"Content-Length: -1\r\n\r\n",
            b"Content-Length: not-a-number\r\n\r\n",
            b"Content-Length: 9223372036854775808\r\n\r\n",
            b"Content-Length: 4\r\n\r\nabc",
            b"Content-Length: 4\r\n\r\na\0bc",
            b"Content-Length: 0\r\n\r\nContent-Length: 1\r\n\r\nz",
            b"Content-Length: 2\r\nContent-Length: 0x3\r\n\r\n123",
            b"content-length: 2\r\n\r\n12",
            b"Content-Type:\r\n\r\n",
            b"Content-Type: text/custom\r\n\r\n",
            b"Content-Type: ; charset=ascii\r\n\r\n",
            b"Content-Type: application/json; charset=latin1; Charset=z; charset = UTF-8 \t\r\nContent-Type: xyz\r\nX: 1\r\n X : abc:def \t\r\n\r\n",
            b": \r\nX: \xff\0a\r\nContent-Length: +2\r\n\r\n\xff\0",
        ];
        for &input in inputs {
            let mut child = Command::new(env::var_os("SLANG_LEXER_PROBE").unwrap())
                .arg("http")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let native = child.wait_with_output().unwrap();
            assert!(native.status.success(), "{input:?} {native:?}");
            let mut out = String::new();
            let mut sink = ProbeStream {
                bytes: input,
                limit: 1,
                idle: false,
                writes: 0,
            };
            let status =
                HttpPacketConnection::new(BufferedReadStream::new(None), &mut sink).write(b"abc");
            writeln!(out, "{status} {}", sink.writes).unwrap();
            let mut h = HttpHeader::default();
            h.reset();
            header(&mut out, &h);
            writeln!(out, "{}", h.parse(input)).unwrap();
            header(&mut out, &h);
            if input.windows(4).any(|s| s == b"\r\n\r\n") || input.is_empty() {
                let mut stream = source(input, 3);
                writeln!(out, "{} {}", h.read(&mut stream), stream.buffered().len()).unwrap();
                header(&mut out, &h);
            }
            for limit in [0, 1, 7, 1024] {
                packets(&mut out, input, limit);
            }
            assert_eq!(
                out,
                String::from_utf8(native.stdout).unwrap(),
                "input {:?}",
                String::from_utf8_lossy(input)
            );
        }
    }
}
