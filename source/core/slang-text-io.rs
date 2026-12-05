// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-text-io.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use crate::{
    char_encode::{
        Encoding, UTF16_HEADER, UTF16_REVERSED_HEADER, decode_utf8_point, decode_utf16_point,
        decode_utf32_point, encode_utf8_point,
    },
    diagnostic_sink::append_general_float,
    source_loc::c_string_prefix,
};

const BUFFER_SIZE: usize = 4096;
const NATIVE_NEWLINE: &[u8] = if cfg!(windows) { b"\r\n" } else { b"\n" };

pub trait TextReader {
    fn close(&mut self);
    fn is_end(&self) -> bool;
    fn read(&mut self) -> u8;
    fn peek(&mut self) -> u8;

    fn read_to_end(&mut self) -> Vec<u8> {
        let mut output = Vec::new();
        while !self.is_end() {
            let byte = self.read();
            if self.is_end() {
                break;
            }
            if byte == b'\r' {
                output.push(b'\n');
                if self.peek() == b'\n' {
                    self.read();
                }
            } else {
                output.push(byte);
            }
        }
        output
    }
}

pub struct StreamReader<R> {
    stream: Option<R>,
    encoding: Encoding,
    buffer: Box<[u8; BUFFER_SIZE]>,
    count: usize,
    index: usize,
    end: bool,
    decoded: [u8; 4],
    decoded_count: usize,
    decoded_index: usize,
}

impl StreamReader<File> {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::new(File::open(path)?, None)
    }
}

impl<R: Read> StreamReader<R> {
    pub fn new(stream: R, encoding: Option<Encoding>) -> io::Result<Self> {
        let mut reader = Self {
            stream: Some(stream),
            encoding: Encoding::Utf8,
            buffer: Box::new([0; BUFFER_SIZE]),
            count: 0,
            index: 0,
            end: false,
            decoded: [0; 4],
            decoded_count: 0,
            decoded_index: 0,
        };
        reader.read_buffer()?;
        if let Some(encoding) = encoding {
            reader.encoding = encoding;
        } else {
            (reader.encoding, reader.index) = Encoding::determine(&reader.buffer[..reader.count]);
        }
        Ok(reader)
    }

    pub fn release_stream(&mut self) -> Option<R> {
        self.stream.take()
    }

    fn read_buffer(&mut self) -> io::Result<()> {
        self.index = 0;
        self.count = 0;
        if self.end {
            return Ok(());
        }
        let stream = self.stream.as_mut().expect("text reader is closed");
        self.buffer.fill(0);
        // The native buffer starts at its full size even when a stream read fails.
        self.count = BUFFER_SIZE;
        self.count = stream.read(self.buffer.as_mut())?;
        self.end = self.count == 0;
        Ok(())
    }

    fn read_buffer_byte(&mut self) -> u8 {
        if self.index == self.count {
            let _ = self.read_buffer();
        }
        if self.index < self.count {
            let byte = self.buffer[self.index];
            self.index += 1;
            byte
        } else {
            0
        }
    }

    fn read_char(&mut self) {
        self.decoded_index = 0;
        let encoding = self.encoding;
        let read = || self.read_buffer_byte();
        let point = match encoding {
            Encoding::Utf8 => decode_utf8_point(read).unwrap_or(0),
            Encoding::Utf16 | Encoding::Utf16Reversed => {
                decode_utf16_point(read, encoding == Encoding::Utf16Reversed)
            }
            Encoding::Utf32 => decode_utf32_point(read),
        };
        self.decoded_count = encode_utf8_point(point, &mut self.decoded);
    }
}

impl<R: Read> TextReader for StreamReader<R> {
    fn close(&mut self) {
        self.stream.take();
        self.end = true;
        self.index = self.count;
        self.decoded_index = self.decoded_count;
    }

    fn is_end(&self) -> bool {
        self.index == self.count && self.end
    }

    fn read(&mut self) -> u8 {
        let value = self.peek();
        if self.decoded_index < self.decoded_count {
            self.decoded_index += 1;
        }
        value
    }

    fn peek(&mut self) -> u8 {
        if self.decoded_index == self.decoded_count {
            self.read_char();
        }
        if self.decoded_index < self.decoded_count {
            self.decoded[self.decoded_index]
        } else {
            0
        }
    }
}

pub trait TextWriter {
    fn write_slice(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn close(&mut self);

    fn write_c_string(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_slice(c_string_prefix(bytes))
    }

    fn write_i32(&mut self, value: i32) -> io::Result<()> {
        self.write_slice(value.to_string().as_bytes())
    }

    fn write_f32(&mut self, value: f32) -> io::Result<()> {
        self.write_f64(f64::from(value))
    }

    fn write_f64(&mut self, value: f64) -> io::Result<()> {
        let mut text = Vec::new();
        append_general_float(&mut text, value);
        self.write_slice(&text)
    }

    fn write_newline(&mut self) -> io::Result<()> {
        self.write_slice(NATIVE_NEWLINE)
    }
}

pub struct StreamWriter<W> {
    stream: Option<W>,
    encoding: Encoding,
    encoding_buffer: Vec<u8>,
}

impl StreamWriter<File> {
    pub fn create(path: impl AsRef<Path>, encoding: Encoding) -> io::Result<Self> {
        Self::new(File::create(path)?, encoding)
    }
}

impl<W: Write> StreamWriter<W> {
    pub fn new(mut stream: W, encoding: Encoding) -> io::Result<Self> {
        match encoding {
            Encoding::Utf16 => stream.write_all(&UTF16_HEADER.to_ne_bytes())?,
            Encoding::Utf16Reversed => stream.write_all(&UTF16_REVERSED_HEADER.to_ne_bytes())?,
            _ => {}
        }
        Ok(Self {
            stream: Some(stream),
            encoding,
            encoding_buffer: Vec::new(),
        })
    }

    pub fn release_stream(&mut self) -> Option<W> {
        self.stream.take()
    }
}

impl<W: Write> TextWriter for StreamWriter<W> {
    fn write_slice(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut normalized = Vec::with_capacity(bytes.len());
        for (index, &byte) in bytes.iter().enumerate() {
            match byte {
                b'\r' => normalized.extend_from_slice(NATIVE_NEWLINE),
                b'\n' if index > 0 && bytes[index - 1] != b'\r' => {
                    normalized.extend_from_slice(NATIVE_NEWLINE);
                }
                b'\n' => {}
                _ => normalized.push(byte),
            }
        }
        self.encoding_buffer.clear();
        self.encoding.encode(&normalized, &mut self.encoding_buffer);
        self.stream
            .as_mut()
            .expect("text writer is closed")
            .write_all(&self.encoding_buffer)
    }

    fn close(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            // Slang closes after flushing and exposes no close status.
            let _ = stream.flush();
        }
    }
}
