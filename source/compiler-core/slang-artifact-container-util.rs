// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-artifact-container-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    archive_file_system::ArchiveFileSystem,
    artifact_desc_util::{
        ArtifactDesc, ArtifactKind as Kind, ArtifactPayload as Payload, ArtifactStyle,
    },
    artifact_impl::{Artifact, ArtifactKeep},
    artifact_representation_impl::ExtFileArtifactRepresentation,
    artifact_util::{associated, children, is_significant, name},
    blob::SlangBlob,
    castable::ComPtr,
    file_system::{
        OsFileSystem, RelativeFileSystem, SlangFileSystem, SlangFileSystemExt,
        SlangMutableFileSystem,
    },
    include_system::{FAIL, PathType, SlangResult},
    io,
    source_loc::c_string_prefix,
    zip_file_system::ZipFileSystem,
};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    ops::Range,
    rc::Rc,
};

type Mutable = ComPtr<SlangMutableFileSystem>;
type Extended = ComPtr<SlangFileSystemExt>;
type Result<T = ()> = std::result::Result<T, SlangResult>;

fn checked(status: SlangResult) -> Result {
    if status < 0 { Err(status) } else { Ok(()) }
}
fn c_path(bytes: &[u8]) -> CString {
    CString::new(c_string_prefix(bytes)).unwrap()
}
fn save(fs: &Mutable, path: &[u8], blob: &ComPtr<SlangBlob>) -> Result {
    let raw = fs.get();
    assert!(!raw.is_null());
    checked(unsafe {
        ((*(*raw).vtable).save_file_blob)(raw.cast(), c_path(path).as_ptr(), blob.get())
    })
}

#[derive(Clone, Copy)]
enum Group {
    Children,
    Associated,
}
impl Group {
    const BOTH: [Self; 2] = [Self::Children, Self::Associated];
    fn directory(self) -> &'static [u8] {
        match self {
            Self::Children => b"children",
            Self::Associated => b"associated",
        }
    }
    fn members(self, artifact: &Artifact) -> Vec<Rc<Artifact>> {
        match self {
            Self::Children => children(artifact),
            Self::Associated => associated(artifact),
        }
    }
    fn add(self, parent: &Artifact, member: &Artifact) {
        let raw = parent.get();
        assert!(!raw.is_null() && !member.is_null());
        let vtable = unsafe { &*(*raw).vtable };
        let add = match self {
            Self::Children => vtable.add_child,
            Self::Associated => vtable.add_associated,
        };
        unsafe { add(raw.cast(), member.get()) };
    }
}

fn base_name(artifact: &Artifact, unique: &mut usize) -> Vec<u8> {
    let desc = artifact.desc();
    let path = name(artifact).unwrap_or_default();
    let base = desc.base_name_from_path(&path);
    if !base.is_empty() {
        return base.to_vec();
    }
    let index = *unique;
    *unique += 1;
    index.to_string().into_bytes()
}

fn path_type(fs: &Mutable, path: &CStr) -> Result<u32> {
    let raw = fs.get();
    assert!(!raw.is_null());
    let mut kind = 0;
    checked(unsafe { ((*(*raw).vtable).ext.get_path_type)(raw.cast(), path.as_ptr(), &mut kind) })?;
    Ok(kind)
}

struct Writer<'a> {
    fs: &'a Mutable,
}
impl Writer<'_> {
    fn require_directory(&self, parent: &[u8], name: &[u8]) -> Result<Vec<u8>> {
        let path = io::combine_path(parent, name);
        let c_path = c_path(&path);
        if path_type(self.fs, &c_path).is_ok_and(|kind| kind != PathType::Directory as u32) {
            return Err(FAIL);
        }
        // Creation is attempted even for an existing directory.
        let raw = self.fs.get();
        checked(unsafe { ((*(*raw).vtable).create_directory)(raw.cast(), c_path.as_ptr()) })?;
        Ok(path)
    }
    fn write_in_directory(&self, artifact: &Artifact, path: &[u8], base: &[u8]) -> Result {
        if artifact.desc().kind != Kind::Container {
            let blob = artifact.load_blob(ArtifactKeep::No)?;
            let mut file = Vec::new();
            checked(artifact.desc().calc_name(base, &mut file))?;
            save(self.fs, &io::combine_path(path, &file), &blob)?;
        }
        for group in Group::BOTH {
            let members = group.members(artifact);
            if members.is_empty() {
                continue;
            }
            let directory = self.require_directory(path, group.directory())?;
            let mut unique = 0;
            for child in members {
                let base = base_name(&child, &mut unique);
                let child_path = self.require_directory(&directory, &base)?;
                self.write_in_directory(&child, &child_path, &base)?;
            }
        }
        Ok(())
    }
}

pub fn write_to_file_system(artifact: &Artifact, default_file_name: &[u8], fs: &Mutable) -> Result {
    let writer = Writer { fs };
    let default = if name(artifact).is_none_or(|s| s.is_empty()) {
        io::path_file_name_without_extension(default_file_name)
    } else {
        &[]
    };
    let base = if default.is_empty() {
        base_name(artifact, &mut 0)
    } else {
        default.to_vec()
    };
    writer.write_in_directory(artifact, b"", &base)
}

fn replace_path(fs: &Mutable, path: &CStr) -> Result {
    if path_type(fs, path).is_ok() {
        let raw = fs.get();
        // Removal errors are left for the subsequent create/save to report.
        unsafe { ((*(*raw).vtable).remove)(raw.cast(), path.as_ptr()) };
    }
    Ok(())
}

pub fn write_container(artifact: &Artifact, file_name: &[u8]) -> Result {
    let os = OsFileSystem::mutable_singleton();
    match io::path_extension(file_name) {
        Some(b"zip") => {
            replace_path(&os, &c_path(file_name))?;
            let fs = ZipFileSystem::create()?;
            write_to_file_system(artifact, file_name, &fs)?;
            let archive = fs.query::<ArchiveFileSystem>()?;
            let raw = archive.get();
            let mut blob = ComPtr::default();
            checked(unsafe {
                ((*(*raw).vtable).store_archive)(raw.cast(), false, blob.write_ref())
            })?;
            save(&os, file_name, &blob)
        }
        Some(b"dir") => {
            let path = io::path_without_extension(file_name);
            let c_path = c_path(path);
            replace_path(&os, &c_path)?;
            let raw = os.get();
            checked(unsafe { ((*(*raw).vtable).create_directory)(raw.cast(), c_path.as_ptr()) })?;
            let fs = RelativeFileSystem::create(&os.query::<SlangFileSystem>()?, path, false);
            write_to_file_system(artifact, file_name, &fs.query::<SlangMutableFileSystem>()?)
        }
        _ => save(&os, file_name, &artifact.load_blob(ArtifactKeep::Yes)?),
    }
}

struct Entry {
    name: Vec<u8>,
    parent: Option<usize>,
    // Files have no range. Empty directories own an empty range.
    entries: Option<Range<usize>>,
}
struct Reader<'a> {
    fs: &'a Extended,
    entries: Vec<Entry>,
}

impl Reader<'_> {
    fn path(&self, index: usize) -> Vec<u8> {
        let mut chain = Vec::new();
        let mut current = Some(index);
        while let Some(i) = current {
            let entry = &self.entries[i];
            chain.push(&entry.name);
            current = entry.parent;
        }
        let mut path = Vec::new();
        for part in chain.into_iter().rev() {
            if !path.is_empty() {
                path.push(b'/');
            }
            path.extend_from_slice(part);
        }
        path
    }

    fn find(&mut self, root: &[u8]) -> Result {
        self.entries.clear();
        let mut kind = PathType::Directory;
        let path = c_path(if root.is_empty() { b"." } else { root });
        checked(self.fs.get_path_type(&path, &mut kind))?;
        if kind == PathType::File {
            self.entries.push(Entry {
                name: io::path_parent(root).to_vec(),
                parent: None,
                entries: Some(1..2),
            });
            self.entries.push(Entry {
                name: io::path_file_name(root).to_vec(),
                parent: Some(0),
                entries: None,
            });
            return Ok(());
        }
        self.entries.push(Entry {
            name: root.to_vec(),
            parent: None,
            entries: Some(0..0),
        });
        // Each directory's children occupy one contiguous range in enumeration order.
        struct Context<'a> {
            parent: usize,
            entries: &'a mut Vec<Entry>,
        }
        unsafe extern "C" fn append(kind: u32, name: *const c_char, data: *mut c_void) {
            let ctx = unsafe { &mut *data.cast::<Context<'_>>() };
            let name = unsafe { CStr::from_ptr(name) }.to_bytes().to_vec();
            ctx.entries.push(Entry {
                name,
                parent: Some(ctx.parent),
                entries: (kind != PathType::File as u32).then_some(0..0),
            });
        }
        let raw = self.fs.get();
        let mut index = 0;
        while index < self.entries.len() {
            if self.entries[index].entries.is_some() {
                let bytes = self.path(index);
                let path = c_path(if bytes.is_empty() { b"." } else { &bytes });
                let start = self.entries.len();
                let mut ctx = Context {
                    parent: index,
                    entries: &mut self.entries,
                };
                let result = unsafe {
                    ((*(*raw).vtable).enumerate_path_contents)(
                        raw.cast(),
                        path.as_ptr(),
                        Some(append),
                        (&raw mut ctx).cast(),
                    )
                };
                self.entries[index].entries = Some(start..self.entries.len());
                checked(result)?;
            }
            index += 1;
        }
        Ok(())
    }

    fn read_file(&self, index: usize) -> Option<Artifact> {
        let name = &self.entries[index].name;
        let mut desc = if io::path_extension(name).is_none_or(|ext| ext.is_empty()) {
            ArtifactDesc::new(Kind::Executable, Payload::HostCPU)
        } else {
            ArtifactDesc::for_path(name)
        };
        if matches!(desc.kind, Kind::Unknown | Kind::Invalid) {
            return None;
        }
        if desc.kind == Kind::Json
            && desc.payload == Payload::SourceMap
            && io::path_file_name_without_extension(name).ends_with(b"-obfuscated")
        {
            desc.style = ArtifactStyle::Obfuscated;
        }
        let artifact = Artifact::named(desc, name);
        let representation = ExtFileArtifactRepresentation::create(&self.path(index), self.fs);
        let raw = artifact.get();
        unsafe { ((*(*raw).vtable).add_representation)(raw.cast(), representation.get().cast()) };
        Some(artifact)
    }

    fn read_directory(&self, index: usize) -> Result<Option<Artifact>> {
        let dir = &self.entries[index];
        let mut artifact = None;
        let mut groups = [const { None }; 2];
        for i in dir.entries.clone().expect("expected a directory") {
            let entry = &self.entries[i];
            if let Some(range) = &entry.entries {
                for (group, slot) in Group::BOTH.into_iter().zip(&mut groups) {
                    if entry.name == group.directory() {
                        *slot = Some(range.clone());
                    }
                }
            } else if let Some(file) = self.read_file(i)
                && artifact.replace(file).is_some()
            {
                return Err(FAIL);
            }
        }
        let artifact = match artifact {
            Some(artifact) => artifact,
            None if groups.iter().any(Option::is_some) => Artifact::named(
                ArtifactDesc::new(Kind::Container, Payload::Unknown),
                &dir.name,
            ),
            None => return Ok(None),
        };
        for (group, range) in Group::BOTH.into_iter().zip(groups) {
            for i in range.into_iter().flatten() {
                if self.entries[i].entries.is_some()
                    && let Some(member) = self.read_directory(i)?
                {
                    group.add(&artifact, &member);
                }
            }
        }
        Ok(Some(artifact))
    }
}

pub fn read_from_file_system(fs: &Extended) -> Result<Option<Artifact>> {
    if fs.is_null() {
        return Err(FAIL);
    }
    let mut reader = Reader {
        fs,
        entries: Vec::new(),
    };
    // The pinned reader uses the enumerated prefix even if a nested listing
    // failed. A missing root has no directory to inspect.
    if let Err(err) = reader.find(b"")
        && reader.entries.is_empty()
    {
        return Err(err);
    }
    reader.read_directory(0)
}

pub fn read_container(artifact: &Artifact) -> Result<Option<Artifact>> {
    if artifact.desc().kind != Kind::Zip {
        return Err(FAIL);
    }
    let fs = ZipFileSystem::create()?;
    let blob = artifact.load_blob(ArtifactKeep::No)?;
    let archive = fs.query::<ArchiveFileSystem>()?;
    let raw = archive.get();
    checked(unsafe {
        ((*(*raw).vtable).load_archive)(
            raw.cast(),
            blob.buffer_pointer().cast(),
            blob.buffer_size(),
        )
    })?;
    read_from_file_system(&fs.query::<SlangFileSystemExt>()?)
}

/// Materialize significant outputs and keep generic containers only when a
/// surviving child or associated artifact needs them.
pub fn filter(artifact: &Artifact) -> Result<Option<Artifact>> {
    let desc = artifact.desc();
    let copy = Artifact::named(desc, &name(artifact).unwrap_or_default());
    let mut keep = false;
    if artifact.desc().kind != Kind::Container {
        match artifact.load_blob(ArtifactKeep::No) {
            Ok(blob) => {
                copy.add_blob(blob);
                keep = true;
            }
            Err(status) if is_significant(artifact.desc()) => return Err(status),
            Err(_) => {}
        }
    }
    for group in Group::BOTH {
        for source in group.members(artifact) {
            if let Some(member) = filter(&source)? {
                group.add(&copy, &member);
                keep = true;
            }
        }
    }
    Ok(keep.then_some(copy))
}
