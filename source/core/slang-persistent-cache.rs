// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-persistent-cache.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{
    mem::offset_of,
    slice,
    sync::{Mutex, MutexGuard},
};

use crate::{
    blob::{INVALID_ARG, OUT_OF_MEMORY, RawBlob, ScopedAllocation, SlangBlob},
    castable::ComPtr,
    crypto::Sha1Digest,
    include_system::{NOT_FOUND, OK, SlangResult},
    io::{self, DirectoryEntryType, LockFile, LockFileGuard, LockType},
    stream::{FileMode, FileStream, SeekOrigin, Stream},
};

const INTERNAL_FAIL: SlangResult = 0x8200_0006_u32 as i32;
const INDEX_MAGIC: [u8; 4] = *b"SLS$";
const INDEX_VERSION: u32 = 1;
const HEADER_SIZE: usize = 16;
const ENTRY_SIZE: usize = 24;

pub type Key = Sha1Digest;

#[derive(Clone, Copy, Default)]
pub struct Desc<'a> {
    pub directory: &'a [u8],
    /// A positive limit caps the number of indexed entries.
    pub max_entry_count: isize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub hit_count: isize,
    pub miss_count: isize,
    pub entry_count: isize,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct CacheEntry {
    key: Key,
    age: u32,
}

const _: () = {
    assert!(size_of::<CacheEntry>() == ENTRY_SIZE);
    assert!(offset_of!(CacheEntry, age) == 20);
};

/// Stores SHA-1-keyed blobs, with a filesystem index that is shared across processes.
pub struct PersistentCache {
    directory: Vec<u8>,
    lock_file_name: Vec<u8>,
    index_file_name: Vec<u8>,
    lock_file: LockFile,
    max_entry_count: isize,
    stats: Mutex<Stats>,
}

impl PersistentCache {
    pub fn new(desc: &Desc<'_>) -> Self {
        let directory = io::simplify_path(desc.directory);
        io::create_directory(&directory);

        let lock_file_name = io::simplify_path(&[directory.as_slice(), b"/lock"].concat());
        let index_file_name = io::simplify_path(&[directory.as_slice(), b"/index"].concat());
        let mut lock_file = LockFile::default();
        lock_file.open(&lock_file_name);

        let cache = Self {
            directory,
            lock_file_name,
            index_file_name,
            lock_file,
            max_entry_count: desc.max_entry_count,
            stats: Mutex::default(),
        };
        cache.initialize();
        cache
    }

    /// Clears the index and immediate files while retaining the lock and any directories.
    pub fn clear(&self) -> SlangResult {
        let mut stats = self.lock_stats();
        let _file_lock = match LockFileGuard::try_new(&self.lock_file, LockType::Exclusive) {
            Ok(lock) => lock,
            Err(status) => return status,
        };

        io::find_in_path(&self.directory, None, |kind, name| {
            if kind == DirectoryEntryType::File {
                let full_path = io::simplify_path(&self.path_with_name(name));
                if full_path != self.lock_file_name {
                    io::remove_path(&full_path);
                }
            }
        });
        stats.entry_count = 0;
        OK
    }

    pub fn stats(&self) -> Stats {
        *self.lock_stats()
    }

    pub fn reset_stats(&self) {
        *self.lock_stats() = Stats::default();
    }

    /// Reads an entry and updates its age. A hit can publish a blob even if the index update fails.
    pub fn read_entry(&self, key: &Key, out: &mut ComPtr<SlangBlob>) -> SlangResult {
        let mut loaded = ComPtr::default();
        let result = self.read_entry_locked(key, &mut loaded);
        if !loaded.is_null() {
            *out = loaded;
        }
        result
    }

    fn read_entry_locked(&self, key: &Key, loaded: &mut ComPtr<SlangBlob>) -> SlangResult {
        let mut stats = self.lock_stats();
        stats.miss_count = stats.miss_count.wrapping_add(1);

        let _file_lock = match LockFileGuard::try_new(&self.lock_file, LockType::Exclusive) {
            Ok(lock) => lock,
            Err(status) => return status,
        };

        if !io::file_exists(&self.index_file_name) {
            return NOT_FOUND;
        }
        let mut entries = match self.read_index() {
            Ok(entries) => entries,
            Err(status) => return status,
        };
        for entry in &mut entries {
            entry.age = entry.age.wrapping_add(1);
        }
        let Some(index) = entries.iter().position(|entry| entry.key == *key) else {
            return NOT_FOUND;
        };

        let mut data = ScopedAllocation::default();
        let result = io::read_all_bytes_terminated(&self.entry_file_name(key), &mut data);
        if result == OK {
            stats.miss_count = stats.miss_count.wrapping_sub(1);
            stats.hit_count = stats.hit_count.wrapping_add(1);
            entries[index].age = 0;
            // Successful file reads initialize the entire allocation including its terminator.
            *loaded = unsafe { RawBlob::move_create(&mut data) };
        } else {
            entries.remove(index);
        }

        let status = self.write_index(&entries);
        if status < 0 {
            return status;
        }
        stats.entry_count = entries.len() as isize;
        result
    }

    /// Writes an entry, refreshing an existing key or evicting the least recently used entry.
    pub fn write_entry(&self, key: &Key, data: &ComPtr<SlangBlob>) -> SlangResult {
        if !self.lock_file.is_open() {
            return crate::include_system::CANNOT_OPEN;
        }
        if data.is_null() {
            return INVALID_ARG;
        }
        // Access foreign COM implementations before taking the cache lock.
        let bytes = match data.buffer() {
            Some(bytes) => bytes,
            None if data.buffer_size() == 0 => &[],
            None => return INVALID_ARG,
        };

        let mut stats = self.lock_stats();
        let _file_lock = match LockFileGuard::try_new(&self.lock_file, LockType::Exclusive) {
            Ok(lock) => lock,
            Err(status) => return status,
        };

        let mut entries = self.read_index().unwrap_or_default();
        let mut existing = None;
        let mut oldest = None;
        let mut oldest_age = 0;
        for (index, entry) in entries.iter_mut().enumerate() {
            entry.age = entry.age.wrapping_add(1);
            if existing.is_none() && entry.key == *key {
                existing = Some(index);
            }
            if oldest.is_none() || entry.age > oldest_age {
                oldest = Some(index);
                oldest_age = entry.age;
            }
        }

        let entry_file_name = self.entry_file_name(key);
        let status = io::write_all_bytes(&entry_file_name, bytes);
        if status < 0 {
            return status;
        }

        if let Some(index) = existing {
            entries[index].age = 0;
            // The first record stays in place, and every later duplicate shares its file.
            for duplicate in ((index + 1)..entries.len()).rev() {
                if entries[duplicate].key == *key {
                    entries.remove(duplicate);
                }
            }
        } else {
            let entry = CacheEntry { key: *key, age: 0 };
            if self.max_entry_count > 0 && entries.len() as isize >= self.max_entry_count {
                let index = oldest.expect("a full bounded cache has an oldest entry");
                io::remove_file(&self.entry_file_name(&entries[index].key));
                entries[index] = entry;
            } else {
                entries.push(entry);
            }
        }

        let result = self.write_index(&entries);
        if result == OK {
            stats.entry_count = entries.len() as isize;
        } else if existing.is_none() {
            io::remove_path(&entry_file_name);
        }
        result
    }

    fn initialize(&self) {
        let mut stats = self.lock_stats();
        let Ok(_file_lock) = LockFileGuard::try_new(&self.lock_file, LockType::Exclusive) else {
            return;
        };
        if let Ok(entries) = self.read_index() {
            stats.entry_count = entries.len() as isize;
        }
    }

    fn lock_stats(&self) -> MutexGuard<'_, Stats> {
        self.stats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn path_with_name(&self, name: &[u8]) -> Vec<u8> {
        [self.directory.as_slice(), b"/", name].concat()
    }

    fn entry_file_name(&self, key: &Key) -> Vec<u8> {
        self.path_with_name(key.to_string().as_bytes())
    }

    fn read_index(&self) -> Result<Vec<CacheEntry>, SlangResult> {
        let mut stream = FileStream::default();
        check(stream.init(&self.index_file_name, FileMode::Open))?;
        check(stream.seek(SeekOrigin::End, 0))?;
        let size = usize::try_from(stream.position()).map_err(|_| INTERNAL_FAIL)?;
        check(stream.seek(SeekOrigin::Start, 0))?;

        let mut header = [0; HEADER_SIZE];
        check(stream.read_exactly(&mut header))?;
        let [magic, version, count, _] = header.as_chunks::<4>().0 else {
            unreachable!();
        };
        if magic != &INDEX_MAGIC || u32::from_ne_bytes(*version) != INDEX_VERSION {
            return Err(INTERNAL_FAIL);
        }
        let count = u32::from_ne_bytes(*count) as usize;
        let payload_size = count.checked_mul(ENTRY_SIZE).ok_or(INTERNAL_FAIL)?;
        if size.checked_sub(HEADER_SIZE) != Some(payload_size) {
            return Err(INTERNAL_FAIL);
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(count)
            .map_err(|_| OUT_OF_MEMORY)?;
        entries.resize(count, CacheEntry::default());
        // CacheEntry has no padding and every bit pattern is valid for its digest and age.
        let bytes = unsafe { slice::from_raw_parts_mut(entries.as_mut_ptr().cast(), payload_size) };
        check(stream.read_exactly(bytes))?;
        Ok(entries)
    }

    fn write_index(&self, entries: &[CacheEntry]) -> SlangResult {
        fn build_header(count: u32) -> [u8; HEADER_SIZE] {
            let mut header = [0; HEADER_SIZE];
            header[..4].copy_from_slice(&INDEX_MAGIC);
            header[4..8].copy_from_slice(&INDEX_VERSION.to_ne_bytes());
            header[8..12].copy_from_slice(&count.to_ne_bytes());
            header
        }

        let Ok(count) = u32::try_from(entries.len()) else {
            return INTERNAL_FAIL;
        };
        let Some(payload_size) = entries.len().checked_mul(ENTRY_SIZE) else {
            return OUT_OF_MEMORY;
        };
        // The C layout contains only initialized digest bytes and a native-endian age.
        let payload = unsafe { slice::from_raw_parts(entries.as_ptr().cast(), payload_size) };

        let mut stream = FileStream::default();
        let status = stream.init(&self.index_file_name, FileMode::Create);
        if status < 0 {
            return status;
        }
        let status = stream.write(&build_header(count));
        if status < 0 {
            return status;
        }
        stream.write(payload)
    }
}

fn check(status: SlangResult) -> Result<(), SlangResult> {
    if status < 0 { Err(status) } else { Ok(()) }
}
