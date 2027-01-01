// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-http.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    include_system::{FAIL, OK, SlangResult},
    process_util::Process,
    slang_string::{SlangString, StringBuilder, StringSlice, UnownedStringSlice},
    stream::{BufferedReadStream, Stream},
    string_util::{lines, parse_int, split},
};

const END: &[u8] = b"\r\n\r\n";
const LENGTH: &[u8] = b"Content-Length";
const TYPE: &[u8] = b"Content-Type";

#[derive(Debug)]
pub struct Pair {
    pub key: StringSlice,
    pub value: StringSlice,
}

#[derive(Default, Debug)]
pub struct HttpHeader {
    pub content_length: usize,
    pub mime_type: StringSlice,
    pub encoding: StringSlice,
    pub header: SlangString,
    pub value_pairs: Vec<Pair>,
}

impl HttpHeader {
    pub fn reset(&mut self) {
        self.content_length = 0;
        self.mime_type = StringSlice::default();
        self.encoding = StringSlice::default();
        self.header = SlangString::default();
        self.value_pairs.clear();
    }
    pub fn index_of_key(&self, key: &[u8]) -> Option<usize> {
        self.value_pairs
            .iter()
            .position(|pair| pair.key.bytes() == key)
    }
    pub fn find_header_end(stream: &BufferedReadStream<'_>) -> Option<usize> {
        UnownedStringSlice::from(stream.buffered())
            .index_of(END)
            .map(|pos| pos + END.len())
    }
    /// This blocking helper waits for a delimiter while any bytes remain buffered.
    /// Use HttpPacketConnection for truncated-packet detection at source EOF.
    pub fn read_header_text(stream: &mut BufferedReadStream<'_>) -> Result<usize, SlangResult> {
        loop {
            let result = stream.update();
            if result < 0 {
                return Err(result);
            }
            if let Some(end) = Self::find_header_end(stream) {
                return Ok(end);
            }
            if stream.is_end() {
                return Err(FAIL);
            }
            Process::sleep_current_thread(0);
        }
    }
    pub fn read(&mut self, stream: &mut BufferedReadStream<'_>) -> SlangResult {
        let end = match Self::read_header_text(stream) {
            Ok(n) => n,
            Err(e) => return e,
        };
        let result = self.parse(&stream.buffered()[..end]);
        if result >= 0 {
            stream.consume(end);
        }
        result
    }

    pub fn parse(&mut self, bytes: &[u8]) -> SlangResult {
        self.reset();
        self.header = SlangString::new(bytes.strip_suffix(END).unwrap_or(bytes));
        // allocateString returns a non-null empty string for an empty header.
        if self.header.is_empty() {
            self.header.prepare_for_append(0).commit(0);
        }
        let raw = self.header.bytes();
        // Every field is a view into the single retained header allocation.
        let field = |bytes: &[u8]| {
            let part = UnownedStringSlice::from(bytes).trim().bytes();
            let start = part.as_ptr().addr() - raw.as_ptr().addr();
            StringSlice::new(&self.header, start..start + part.len())
        };
        for line in lines(raw) {
            let Some(colon) = line.iter().position(|&c| c == b':') else {
                return FAIL;
            };
            let key = field(&line[..colon]);
            let value = field(&line[colon + 1..]);
            self.value_pairs.push(Pair { key, value });
            let pair = self.value_pairs.last().unwrap();
            let value = pair.value.bytes();
            match pair.key.bytes() {
                LENGTH => {
                    let Some(len) = parse_int(value).and_then(|n| usize::try_from(n).ok()) else {
                        return FAIL;
                    };
                    self.content_length = len;
                }
                TYPE => {
                    let mut parts = split(value, b';');
                    let Some(mime) = parts.next() else {
                        return FAIL;
                    };
                    self.mime_type = field(mime);
                    for part in parts {
                        if let Some(eq) = part.iter().position(|&c| c == b'=')
                            && UnownedStringSlice::from(&part[..eq]).trim().bytes() == b"charset"
                        {
                            self.encoding = field(&part[eq + 1..]);
                        }
                    }
                }
                _ => {}
            }
        }
        OK
    }

    pub fn append(&self, out: &mut StringBuilder) {
        out.append(LENGTH);
        out.append(b": ");
        #[cfg(target_pointer_width = "64")]
        out.append_u64(self.content_length as u64, 10);
        #[cfg(target_pointer_width = "32")]
        out.append_u32(self.content_length as u32, 10);
        out.append(b"\r\n");
        if !self.mime_type.is_empty() || !self.encoding.is_empty() {
            out.append(TYPE);
            out.append(b": ");
            out.append(if self.mime_type.is_empty() {
                b"text/plain"
            } else {
                self.mime_type.bytes()
            });
            out.append(b"; charset=");
            out.append(if self.encoding.is_empty() {
                b"UTF-8"
            } else {
                self.encoding.bytes()
            });
            out.append(b"\r\n");
        }
        for pair in &self.value_pairs {
            if matches!(pair.key.bytes(), TYPE | LENGTH) {
                continue;
            }
            out.append(&pair.key);
            out.append(b": ");
            out.append(&pair.value);
            out.append(b"\r\n");
        }
        out.append(b"\r\n");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ReadState {
    Header,
    Content,
    Done,
    Closed,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ReadError {
    None,
    Stream,
    InvalidHeader,
    UnexpectedEnd,
}

enum PacketWriter<'a> {
    Borrowed(&'a mut dyn Stream),
    Owned(Box<dyn Stream + 'a>),
}

pub struct HttpPacketConnection<'a> {
    reader: BufferedReadStream<'a>,
    writer: PacketWriter<'a>,
    header: HttpHeader,
    state: ReadState,
    error: ReadError,
    result: SlangResult,
}
impl<'a> HttpPacketConnection<'a> {
    pub fn new(reader: BufferedReadStream<'a>, writer: &'a mut dyn Stream) -> Self {
        Self::with_writer(reader, PacketWriter::Borrowed(writer))
    }
    pub fn owned(reader: BufferedReadStream<'a>, writer: Box<dyn Stream + 'a>) -> Self {
        Self::with_writer(reader, PacketWriter::Owned(writer))
    }
    fn with_writer(reader: BufferedReadStream<'a>, writer: PacketWriter<'a>) -> Self {
        Self {
            reader,
            writer,
            header: HttpHeader::default(),
            state: ReadState::Header,
            error: ReadError::None,
            result: OK,
        }
    }
    pub fn read_state(&self) -> ReadState {
        self.state
    }
    pub fn read_error(&self) -> ReadError {
        self.error
    }
    pub fn is_active(&self) -> bool {
        !matches!(self.state, ReadState::Closed | ReadState::Error)
    }
    pub fn has_header(&self) -> bool {
        matches!(self.state, ReadState::Content | ReadState::Done)
    }
    pub fn has_content(&self) -> bool {
        self.state == ReadState::Done
    }
    pub fn read_header(&self) -> &HttpHeader {
        assert!(self.has_header());
        &self.header
    }
    pub fn content(&self) -> &[u8] {
        assert!(self.has_content());
        &self.reader.buffered()[..self.header.content_length]
    }
    fn fail(&mut self, result: SlangResult, error: ReadError) -> SlangResult {
        assert!(result < 0);
        if self.result >= 0 {
            self.state = ReadState::Error;
            self.result = result;
            self.error = error;
        }
        result
    }
    pub fn update(&mut self) -> SlangResult {
        match self.state {
            ReadState::Closed => return OK,
            ReadState::Error => return self.result,
            _ => {}
        }
        let status = self.reader.update();
        if status < 0 {
            return self.fail(status, ReadError::Stream);
        }
        if self.state == ReadState::Header
            && let Some(end) = HttpHeader::find_header_end(&self.reader)
        {
            let status = self.header.parse(&self.reader.buffered()[..end]);
            if status < 0 {
                return self.fail(status, ReadError::InvalidHeader);
            }
            self.reader.consume(end);
            self.state = ReadState::Content;
        }
        if self.state == ReadState::Content
            && self.reader.buffered().len() >= self.header.content_length
        {
            self.state = ReadState::Done;
        }
        // A final complete packet wins over EOF, even when the read that
        // supplied the last byte also marked the backing stream as ended.
        if self.state != ReadState::Done && self.reader.is_source_end() {
            if self.state == ReadState::Header && self.reader.buffered().is_empty() {
                self.state = ReadState::Closed;
            } else {
                return self.fail(FAIL, ReadError::UnexpectedEnd);
            }
        }
        self.result
    }
    pub fn wait_for_result(&mut self, timeout_ms: isize) -> SlangResult {
        self.result = OK;
        let timeout = u64::try_from(timeout_ms).ok().map(|ms| {
            let ticks = ms.wrapping_mul(Process::clock_frequency() / 1000) as i64;
            (Process::clock_tick(), ticks)
        });
        let mut idle = 0u32;
        while matches!(self.state, ReadState::Header | ReadState::Content) {
            let before = self.reader.buffered().len();
            let result = self.update();
            if result < 0 {
                return result;
            }
            if self.has_content()
                || timeout.is_some_and(|(start, limit)| {
                    limit >= 0 && Process::clock_tick().wrapping_sub(start) as i64 >= limit
                })
            {
                break;
            }
            if before == self.reader.buffered().len() {
                if idle < 4 {
                    Process::sleep_current_thread(0);
                } else {
                    Process::sleep_current_thread(1 << (idle - 4));
                }
                idle = (idle + 1).min(9);
            } else {
                idle = 0;
            }
        }
        if self.result >= 0 && !self.has_content() {
            FAIL
        } else {
            self.result
        }
    }
    pub fn consume_content(&mut self) {
        assert!(self.has_content());
        self.reader.consume(self.header.content_length);
        self.state = ReadState::Header;
        self.error = ReadError::None;
    }
    pub fn write(&mut self, content: &[u8]) -> SlangResult {
        let mut header = StringBuilder::default();
        HttpHeader {
            content_length: content.len(),
            ..HttpHeader::default()
        }
        .append(&mut header);
        let writer: &mut dyn Stream = match &mut self.writer {
            PacketWriter::Borrowed(writer) => *writer,
            PacketWriter::Owned(writer) => writer.as_mut(),
        };
        let status = writer.write(header.bytes());
        if status < 0 {
            return status;
        }
        let status = writer.write(content);
        if status < 0 { status } else { OK }
    }
}
