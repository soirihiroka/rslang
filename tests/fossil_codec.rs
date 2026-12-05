// Verifies object-graph codec behavior against Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{cell::RefCell, fmt::Write, rc::Rc};

use indexmap::IndexMap;
use rslang::{
    blob_builder::BlobBuilder,
    fossil::get_root_value,
    serialize::{
        ObjectRef, ObjectSlot, PointerKind, Result, ScopeKind, Serializable, SerializationContext,
        SerializationError, Serializer, SerializerImpl, Shared, StringBytes, serialize_object,
    },
    serialize_fossil::{InitialState, ReadContext, SerialReader, SerialWriter},
};

#[derive(Default)]
struct Node {
    id: i32,
    name: StringBytes,
    next: Shared<Self>,
}

impl Serializable<()> for Node {
    fn serialize<B: SerializerImpl<()>>(&mut self, codec: &mut Serializer<'_, B, ()>) -> Result {
        codec.scope(ScopeKind::Variant, |codec| {
            self.id.serialize(codec)?;
            self.name.serialize(codec)?;
            self.next.serialize(codec)
        })
    }
}

#[derive(Default)]
struct Document {
    label: StringBytes,
    empty_label: StringBytes,
    first: Shared<Node>,
    alias: Shared<Node>,
    missing: Shared<Node>,
    numbers: Vec<u32>,
    empty_numbers: Vec<u32>,
    mapping: IndexMap<u32, u32>,
    present: Option<i32>,
    absent: Option<i32>,
}

impl Serializable<()> for Document {
    fn serialize<B: SerializerImpl<()>>(&mut self, codec: &mut Serializer<'_, B, ()>) -> Result {
        codec.scope(ScopeKind::Struct, |codec| {
            self.label.serialize(codec)?;
            self.empty_label.serialize(codec)?;
            self.first.serialize(codec)?;
            codec.object(
                PointerKind::Unique,
                &mut self.alias.0,
                serialize_object::<B, (), Node>,
            )?;
            self.missing.serialize(codec)?;
            self.numbers.serialize(codec)?;
            self.empty_numbers.serialize(codec)?;
            self.mapping.serialize(codec)?;
            self.present.serialize(codec)?;
            self.absent.serialize(codec)
        })
    }
}

fn repeated_name() -> StringBytes {
    StringBytes(b"repeat".to_vec())
}

fn document() -> Document {
    let first = ObjectRef::new(Node {
        id: 4,
        name: repeated_name(),
        next: Shared(None),
    });
    let next = ObjectRef::new(Node {
        id: 9,
        name: repeated_name(),
        next: Shared(Some(first.clone())),
    });
    first.borrow_mut().unwrap().next = Shared(Some(next));
    Document {
        label: repeated_name(),
        first: Shared(Some(first.clone())),
        alias: Shared(Some(first)),
        numbers: vec![42, 7],
        mapping: IndexMap::from([(4, 11), (9, 12)]),
        present: Some(-15),
        ..Document::default()
    }
}

fn encode(document: &mut Document) -> Vec<u8> {
    let mut blob = BlobBuilder::new();
    let mut writer = SerialWriter::new(&mut blob);
    document
        .serialize(&mut Serializer::new(
            &mut writer,
            &SerializationContext::default(),
        ))
        .unwrap();
    writer.finish().unwrap();
    blob.write_to_blob().unwrap().buffer().unwrap().to_vec()
}

fn decode(bytes: &[u8]) -> Document {
    let root = get_root_value(bytes).unwrap();
    let context = ReadContext::default();
    let mut reader = SerialReader::new(&context, root, InitialState::Root);
    let mut document = Document::default();
    document
        .serialize(&mut Serializer::new(
            &mut reader,
            &SerializationContext::default(),
        ))
        .unwrap();
    assert_eq!(document.first.0.as_ref().unwrap().borrow().unwrap().id, 0);
    reader.finish().unwrap();
    document
}

fn snapshot(document: &Document) -> String {
    let first = document.first.0.as_ref().unwrap();
    let first_data = first.borrow().unwrap();
    let next = first_data.next.0.as_ref().unwrap().borrow().unwrap();
    let mut output = format!(
        "{}\t{}\n",
        String::from_utf8_lossy(&document.label.0),
        document.empty_label.0.len()
    );
    writeln!(
        output,
        "{}:{}\t{}:{}\t{}\t{}\t{}",
        first_data.id,
        String::from_utf8_lossy(&first_data.name.0),
        next.id,
        String::from_utf8_lossy(&next.name.0),
        u8::from(next.next.0.as_ref().unwrap().identity() == first.identity()),
        u8::from(document.alias.0.as_ref().unwrap().identity() == first.identity()),
        u8::from(document.missing.0.is_none()),
    )
    .unwrap();
    for number in &document.numbers {
        write!(output, "{number}\t").unwrap();
    }
    writeln!(output, "{}", document.empty_numbers.len()).unwrap();
    for (key, value) in &document.mapping {
        write!(output, "{key}:{value}\t").unwrap();
    }
    writeln!(
        output,
        "{}\t{}",
        document.present.unwrap_or(0),
        u8::from(document.absent.is_some())
    )
    .unwrap();
    output
}

fn break_cycle(document: &Document) {
    document
        .first
        .0
        .as_ref()
        .unwrap()
        .borrow_mut()
        .unwrap()
        .next = Shared(None);
}

#[test]
fn generic_codec_preserves_graph_aliases_cycles_and_collections() {
    let mut original = document();
    let bytes = encode(&mut original);
    let decoded = decode(&bytes);
    assert_eq!(
        snapshot(&decoded),
        "repeat\t0\n4:repeat\t9:repeat\t1\t1\t1\n42\t7\t0\n4:11\t9:12\t-15\t0\n"
    );
    assert_eq!(snapshot(&original), snapshot(&decoded));
    break_cycle(&original);
    break_cycle(&decoded);
}

#[test]
fn pseudo_pointer_reuses_object_allocated_by_another_reader() {
    let mut original = document();
    let bytes = encode(&mut original);
    let root = get_root_value(&bytes).unwrap();
    let target = root.field(2).unwrap().ptr_target().unwrap().unwrap();
    let context = ReadContext::default();
    let mut first_reader = SerialReader::new(&context, target, InitialState::PseudoPtr);
    let mut second_reader = SerialReader::new(&context, target, InitialState::PseudoPtr);
    let mut first = Shared::<Node>::default();
    let mut alias = Shared::<Node>::default();
    first
        .serialize(&mut Serializer::new(
            &mut first_reader,
            &SerializationContext::default(),
        ))
        .unwrap();
    first_reader.finish().unwrap();
    alias
        .serialize(&mut Serializer::new(
            &mut second_reader,
            &SerializationContext::default(),
        ))
        .unwrap();
    let first = first.0.unwrap();
    let alias = alias.0.unwrap();
    assert_eq!(alias.identity(), first.identity());
    assert_eq!(alias.borrow().unwrap().id, 0);
    second_reader.finish().unwrap();
    let mut alias = alias.borrow_mut().unwrap();
    assert_eq!(alias.id, 4);
    alias.next = Shared(None);
    break_cycle(&original);
}

struct TraceContext {
    label: i32,
    log: Rc<RefCell<Vec<i32>>>,
}

#[derive(Default)]
struct Stamp(i32);

impl Serializable<TraceContext> for Stamp {
    fn serialize<B: SerializerImpl<TraceContext>>(
        &mut self,
        codec: &mut Serializer<'_, B, TraceContext>,
    ) -> Result {
        self.0.serialize(codec)?;
        let context = codec.context().borrow()?;
        context.log.borrow_mut().push(context.label * 100 + self.0);
        Ok(())
    }
}

fn context_image() -> (Vec<u8>, Vec<i32>) {
    let mut blob = BlobBuilder::new();
    let mut writer = SerialWriter::new(&mut blob);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let left_context = SerializationContext::new(TraceContext {
        label: 1,
        log: writes.clone(),
    });
    let right_context = SerializationContext::new(TraceContext {
        label: 2,
        log: writes.clone(),
    });
    let mut left = Shared(Some(ObjectRef::new(Stamp(41))));
    let mut right = Shared(Some(ObjectRef::new(Stamp(92))));
    Serializer::new(&mut writer, &left_context)
        .scope(ScopeKind::Struct, |codec| {
            left.serialize(codec)?;
            right.serialize(&mut Serializer::new(codec.implementation(), &right_context))
        })
        .unwrap();
    writer.finish().unwrap();
    let image = blob.write_to_blob().unwrap().buffer().unwrap().to_vec();
    let writes = writes.borrow().clone();
    (image, writes)
}

fn context_trace() -> String {
    let (image, writes) = context_image();
    let root = get_root_value(&image).unwrap();
    let first = root.field(0).unwrap().ptr_target().unwrap().unwrap();
    let second = root.field(1).unwrap().ptr_target().unwrap().unwrap();
    let state = ReadContext::default();
    let reads = Rc::new(RefCell::new(Vec::new()));
    let left_context = SerializationContext::new(TraceContext {
        label: 1,
        log: reads.clone(),
    });
    let right_context = SerializationContext::new(TraceContext {
        label: 2,
        log: reads.clone(),
    });
    let mut outside = SerialReader::new(&state, first, InitialState::PseudoPtr);
    let mut inside = SerialReader::new(&state, second, InitialState::PseudoPtr);
    let mut left = Shared::<Stamp>::default();
    let mut right = Shared::<Stamp>::default();
    left.serialize(&mut Serializer::new(&mut outside, &left_context))
        .unwrap();
    right
        .serialize(&mut Serializer::new(&mut inside, &right_context))
        .unwrap();
    inside.finish().unwrap();
    let before = reads.borrow().len();
    outside.finish().unwrap();
    let row = |values: &[i32]| {
        let mut out = String::new();
        for value in values {
            write!(out, "{value}\t").unwrap();
        }
        out
    };
    format!("{}\n{before}\n{}\n", row(&writes), row(&reads.borrow()))
}

#[test]
fn deferred_jobs_retain_their_original_context_and_native_order() {
    assert_eq!(context_trace(), "141\t292\t\n0\n292\t141\t\n");
}

#[test]
fn a_failed_callback_discards_queued_work_across_readers() {
    let (image, _) = context_image();
    let root = get_root_value(&image).unwrap();
    let first = root.field(0).unwrap().ptr_target().unwrap().unwrap();
    let second = root.field(1).unwrap().ptr_target().unwrap().unwrap();
    let state = ReadContext::default();
    let log = Rc::new(RefCell::new(Vec::new()));
    let context = SerializationContext::new(TraceContext {
        label: 1,
        log: log.clone(),
    });
    let mut failure = SerialReader::new(&state, first, InitialState::PseudoPtr);
    let mut survivor = SerialReader::new(&state, second, InitialState::PseudoPtr);
    let mut pending = Shared::<Stamp>::default();
    pending
        .serialize(&mut Serializer::new(&mut survivor, &context))
        .unwrap();

    fn enqueue_then_fail<B: SerializerImpl<TraceContext>>(
        codec: &mut Serializer<'_, B, TraceContext>,
        slot: &ObjectSlot<Stamp>,
    ) -> Result {
        let object = ObjectRef::new(Stamp(9));
        slot.set(Some(object.clone()));
        codec.defer_object_contents(object, |codec, stamp| stamp.borrow_mut()?.serialize(codec))?;
        Err(SerializationError::TypeMismatch)
    }

    let mut object = None;
    let failed = Serializer::new(&mut failure, &context).object(
        PointerKind::Shared,
        &mut object,
        enqueue_then_fail,
    );
    assert_eq!(failed, Err(SerializationError::TypeMismatch));
    drop(failure);
    assert_eq!(survivor.finish(), Err(SerializationError::TypeMismatch));
    assert!(log.borrow().is_empty());

    let mut retry = SerialReader::new(&state, second, InitialState::PseudoPtr);
    let mut stamp = Shared::<Stamp>::default();
    stamp
        .serialize(&mut Serializer::new(&mut retry, &context))
        .unwrap();
    retry.finish().unwrap();
    assert_eq!(&*log.borrow(), &[192]);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned native fossil codec probe"]
fn native_fossil_codec_matches_binary_and_cross_reads() {
    use std::{
        env,
        io::Write as _,
        process::{Command, Stdio},
    };

    let binary = env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap();
    let output = Command::new(&binary)
        .arg("fossil-codec-write")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = output.stdout;
    let mut original = document();
    let rust = encode(&mut original);
    let restored = decode(&expected);
    let mut native_reader = Command::new(binary)
        .arg("fossil-codec-read")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    native_reader
        .stdin
        .take()
        .unwrap()
        .write_all(&rust)
        .unwrap();
    let native = native_reader.wait_with_output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8(native.stdout).unwrap(),
        snapshot(&restored)
    );
    break_cycle(&restored);
    break_cycle(&original);
    assert_eq!(rust, expected);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the pinned native fossil codec probe"]
fn native_fossil_codec_callbacks_keep_contexts_and_order() {
    use std::{env, process::Command};

    let output = Command::new(env::var_os("RSLANG_SERIALIZATION_PROBE").unwrap())
        .arg("fossil-codec-contexts")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), context_trace());
}
