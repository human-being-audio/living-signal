//! A small host that talks to the plugin through nothing but its interfaces. Every
//! expected number is worked out by hand.

mod host;

use std::{
    ffi::CStr,
    mem::MaybeUninit,
    ptr,
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};

use vst3::{
    ComPtr, ComWrapper, Interface,
    Steinberg::{
        FUnknown, IBStream, IPluginBaseTrait, IPluginFactory2Trait, IPluginFactory3,
        IPluginFactory3Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2, PClassInfoW,
        PFactoryInfo,
        Vst::{
            BusInfo, IAttributeListTrait, IAudioProcessor, IAudioProcessorTrait, IComponent,
            IComponentTrait, IConnectionPoint, IConnectionPointTrait, IEditController,
            IEditControllerTrait, IMessageTrait, IProcessContextRequirements,
            IProcessContextRequirementsTrait, ParamID, ParamValue, ParameterInfo, ProcessContext,
            ProcessData,
            SpeakerArr::{kMono, kStereo},
            SpeakerArrangement,
        },
        int32, kInvalidArgument, kNotInitialized, kResultFalse, kResultOk,
    },
    com_scrape_types::Unknown,
};

use super::{CONTROLLER, PROCESSOR, lock, narrow, processor::Processor, wide};
use host::{
    Handler, Host, Message, Plugin, Said, Stream, factory, hex, letters, make, off, on, two_sides,
    words,
};

const GAIN: ParamID = 0;
const LATENCY: ParamID = 2;
const TROUBLE: ParamID = 3;

const RATE: f64 = 48_000.0;

/// What the host puts where nothing has been written yet.
const UNTOUCHED: f32 = 9.0;

#[test]
fn the_factory_says_what_is_in_it() {
    let factory = factory().cast::<IPluginFactory3>().unwrap();
    // SAFETY: zeros are all of these, and each is there to be filled in.
    unsafe {
        assert_eq!(factory.countClasses(), 2);
        let mut about = MaybeUninit::<PFactoryInfo>::zeroed().assume_init();
        assert_eq!(factory.getFactoryInfo(&raw mut about), kResultOk);
        assert_eq!(letters(&about.vendor), "Tests");

        let kinds = [
            ("Audio Module Class", "Exact", "Instrument|Fx"),
            ("Component Controller Class", "Exact Controller", ""),
        ];
        let mut ids = vec![];
        for (index, (category, name, kind)) in (0..).zip(kinds) {
            let mut first = MaybeUninit::<PClassInfo>::zeroed().assume_init();
            assert_eq!(factory.getClassInfo(index, &raw mut first), kResultOk);
            assert_eq!(first.cardinality, 0x7FFF_FFFF);
            let about = [letters(&first.category), letters(&first.name)];
            assert_eq!(about, [category, name]);

            let mut second = MaybeUninit::<PClassInfo2>::zeroed().assume_init();
            assert_eq!(factory.getClassInfo2(index, &raw mut second), kResultOk);
            let about = [&second.category[..], &second.name, &second.subCategories];
            assert_eq!(about.map(letters), [category, name, kind]);
            let about = [&second.vendor, &second.version, &second.sdkVersion];
            let whose = ["Tests", "1.2.3", "VST 3.8.0"];
            assert_eq!(about.map(|text| letters(text)), whose);

            let mut third = MaybeUninit::<PClassInfoW>::zeroed().assume_init();
            assert_eq!(
                factory.getClassInfoUnicode(index, &raw mut third),
                kResultOk
            );
            let about = [&third.category[..], &third.subCategories];
            assert_eq!(about.map(letters), [category, kind]);
            let about = [&third.name, &third.vendor, &third.version];
            assert_eq!(about.map(|text| words(text)), [name, "Tests", "1.2.3"]);

            assert_eq!([second.cid, third.cid], [first.cid; 2]);
            ids.push(first.cid);
        }
        // On Windows the first 8 bytes are in the order of its own ids.
        let known = if cfg!(windows) {
            [
                "307DAE354A05A1469E40E223DA852534",
                "AE5A3491ABD5394187F632F7698CBBA4",
            ]
        } else {
            [
                "35AE7D30054A46A19E40E223DA852534",
                "91345AAED5AB413987F632F7698CBBA4",
            ]
        };
        assert_eq!([hex(&ids[0]), hex(&ids[1])], known);
        let mut id = [0; 16];
        let component: ComPtr<IComponent> = make(&ids[0]);
        assert_eq!(component.getControllerClassId(&raw mut id), kResultOk);
        assert_eq!(id, ids[1]);
        // The halves are two objects, so neither is the other one too.
        assert!(component.cast::<IEditController>().is_none());

        let mut first = MaybeUninit::<PClassInfo>::zeroed().assume_init();
        assert_eq!(factory.getClassInfo(2, &raw mut first), kInvalidArgument);
        assert_eq!(factory.getClassInfo(-1, &raw mut first), kInvalidArgument);
        let mut made = ptr::dangling_mut();
        let nobody = [0; 16];
        let wants = IComponent::IID;
        let went = factory.createInstance(nobody.as_ptr(), wants.as_ptr().cast(), &raw mut made);
        assert_eq!((went, made.is_null()), (kInvalidArgument, true));
    }
}

#[test]
fn a_text_that_is_too_long_still_ends() {
    assert_eq!(letters(&narrow::<4>("Exact")), "Exa");
    assert_eq!(narrow::<4>("Exact")[3], 0);
    assert_eq!(wide::<4>("Exact"), [0x45, 0x78, 0x61, 0]);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_host_may_come_in_and_leave() {
    #[cfg(target_os = "macos")]
    let went = [super::bundleEntry(ptr::null_mut()), super::bundleExit()];
    #[cfg(target_os = "linux")]
    let went = [super::ModuleEntry(ptr::null_mut()), super::ModuleExit()];
    assert_eq!(went, [true; 2]);
}

#[test]
fn it_has_the_buses_it_says() {
    let component: ComPtr<IComponent> = make(&PROCESSOR);
    let sound = component.cast::<IAudioProcessor>().unwrap();
    let about = |kind, direction, index| {
        // SAFETY: zeros are one, and there is room for it.
        unsafe {
            let mut info = MaybeUninit::<BusInfo>::zeroed().assume_init();
            let went = component.getBusInfo(kind, direction, index, &raw mut info);
            let numbers = (info.busType, info.flags, info.channelCount);
            (went == kResultOk).then(|| (words(&info.name), numbers))
        }
    };
    // Sound is 0 and notes are 1, in is 0 and out is 1. A main bus is 0 and any
    // other 1. Of the flags, 1 is for a bus that should be on from the start.
    assert_eq!(about(0, 0, 0), Some(("In".into(), (0, 1, 2))));
    assert_eq!(about(0, 0, 1), Some(("Side chain".into(), (1, 0, 2))));
    assert_eq!(about(0, 1, 0), Some(("Out".into(), (0, 1, 2))));
    assert_eq!(about(1, 0, 0), Some(("Notes".into(), (0, 1, 16))));
    for (kind, direction, index) in [(0, 0, 2), (0, 1, 1), (1, 1, 0), (1, 0, 1), (0, 0, -1)] {
        assert_eq!(about(kind, direction, index), None);
    }
    // SAFETY: plain questions, and arrangements that are there.
    unsafe {
        let counts = [(0, 0), (0, 1), (1, 0), (1, 1)];
        let counts = counts.map(|(kind, direction)| component.getBusCount(kind, direction));
        assert_eq!(counts, [2, 1, 1, 0]);

        let ask = |[first, second, out]: [SpeakerArrangement; 3]| {
            let (mut inputs, mut outputs) = ([first, second], [out]);
            sound.setBusArrangements(inputs.as_mut_ptr(), 2, outputs.as_mut_ptr(), 1)
        };
        assert_eq!(ask([kStereo; 3]), kResultOk);
        assert_eq!(ask([kMono, kStereo, kStereo]), kResultFalse);
        assert_eq!(ask([kStereo, kStereo, kMono]), kResultFalse);
        for (direction, index) in [(0, 0), (0, 1), (1, 0)] {
            let mut arrangement = 0;
            let went = sound.getBusArrangement(direction, index, &raw mut arrangement);
            // Left and right are the two lowest bits.
            assert_eq!((went, arrangement), (kResultOk, 3));
        }
        assert_eq!(sound.canProcessSampleSize(0), kResultOk);
        assert_eq!(sound.canProcessSampleSize(1), kResultFalse);
    }
}

#[test]
fn a_gain_is_exact() {
    let plugin = Plugin::new(&[]);
    let heard = [[0.5, -0.25], [1.0, 0.0], [-0.75, 0.125]];
    // How far it is turned, the gain that is, and what comes out.
    let gains = [
        (0.0, 0.0, [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]]),
        (
            0.0625,
            0.25,
            [[0.125, -0.0625], [0.25, 0.0], [-0.1875, 0.03125]],
        ),
        (0.125, 0.5, [[0.25, -0.125], [0.5, 0.0], [-0.375, 0.0625]]),
        (0.25, 1.0, heard),
        (0.5, 2.0, [[1.0, -0.5], [2.0, 0.0], [-1.5, 0.25]]),
        (1.0, 4.0, [[2.0, -1.0], [4.0, 0.0], [-3.0, 0.5]]),
    ];
    for (turned, gain, out) in gains {
        let said = Said {
            settings: &[(GAIN, &[(0, turned)])],
            ..Said::default()
        };
        assert_eq!(plugin.play(&heard, &said), out);
        // SAFETY: plain questions.
        let numbers = unsafe {
            [
                plugin.controller.normalizedParamToPlain(GAIN, turned),
                plugin.controller.plainParamToNormalized(GAIN, gain),
            ]
        };
        assert_eq!(numbers, [gain, turned]);
    }
    assert_eq!(plugin.play(&heard[..1], &Said::default()), [[2.0, -1.0]]);
}

/// That is what the points of VST3 mean, and what jumps is two of them on
/// neighbouring frames. Before the first there is one that nobody says: where it
/// was on the last frame of the block before.
#[test]
fn a_gain_goes_in_a_line_from_point_to_point() {
    let plugin = Plugin::new(&[(GAIN, 0.0)]);
    let gains = |frames: usize, points: &[(int32, ParamValue)]| -> Vec<f32> {
        let said = Said {
            settings: &[(GAIN, points)],
            ..Said::default()
        };
        let out = plugin.play(&vec![[1.0; 2]; frames], &said);
        out.iter().map(|frame| frame[0]).collect()
    };
    // The line begins a frame before the block, at 0.
    assert_eq!(gains(5, &[(3, 1.0)]), [1.0, 2.0, 3.0, 4.0, 4.0]);
    assert_eq!(gains(3, &[]), [4.0; 3]);
    let jump = [(1, 1.0), (2, 0.25), (4, 0.75)];
    assert_eq!(gains(6, &jump), [4.0, 4.0, 1.0, 2.0, 3.0, 3.0]);
    assert_eq!(gains(2, &[(0, 0.0)]), [0.0; 2]);
}

#[test]
fn sound_can_come_back_where_it_was_heard() {
    let plugin = Plugin::new(&[(GAIN, 0.5)]);
    let (mut left, mut right) = ([0.25_f32, 0.5], [1.0_f32, -1.0]);
    let mut at = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut inputs = [two_sides(&mut at)];
    let mut again = [at[0], at[1]];
    let mut outputs = [two_sides(&mut again)];
    let went = Said::default().process(&plugin.sound, 2, &mut inputs, &mut outputs);
    assert_eq!(went, kResultOk);
    assert_eq!((left, right), ([0.5, 1.0], [2.0, -2.0]));
}

#[test]
fn it_is_as_late_as_it_was_told_before_it_was_activated() {
    let plugin = Plugin::new(&[]);
    assert_eq!(plugin.latency(), 0);
    // 3 of 4,096.
    let later = 3.0 / 4_096.0;
    let said = Said {
        settings: &[(LATENCY, &[(0, later)])],
        ..Said::default()
    };
    assert_eq!(plugin.play(&[[1.0; 2]], &said), [[1.0; 2]]);
    assert_eq!(*lock(&plugin.handler.0), [], "the first half keeps quiet");
    plugin.tell(LATENCY, later);
    // The host is to start it again because it will be later, which is bit 3.
    assert_eq!(*lock(&plugin.handler.0), [8]);
    plugin.tell(LATENCY, later);
    plugin.tell(GAIN, 0.25);
    assert_eq!(*lock(&plugin.handler.0), [8], "nothing has changed since");
    assert_eq!(plugin.latency(), 0, "it hasn't been started again");

    plugin.restart();
    assert_eq!(plugin.latency(), 3);
    let heard = [[1.0, -1.0], [2.0, -2.0], [3.0, -3.0], [4.0, -4.0]];
    let out = plugin.play(&heard, &Said::default());
    assert_eq!(out, [[0.0; 2], [0.0; 2], [0.0; 2], [1.0, -1.0]]);
    let out = plugin.play(&[[5.0; 2]], &Said::default());
    assert_eq!(out, [[2.0, -2.0]]);

    // Stopping and going on leaves nothing behind.
    // SAFETY: plain calls.
    unsafe {
        assert_eq!(plugin.sound.setProcessing(0), kResultOk);
        assert_eq!(plugin.sound.setProcessing(1), kResultOk);
    }
    let out = plugin.play(&heard, &Said::default());
    assert_eq!(out, [[0.0; 2], [0.0; 2], [0.0; 2], [1.0, -1.0]]);
}

#[test]
fn notes_come_on_their_own_frames() {
    // The middle of 0 to 2 is a tone.
    let plugin = Plugin::new(&[(1, 0.5)]);
    let said = Said {
        notes: &[on(2, 127), off(4, 60), off(5, 127), on(6, 0), on(6, 127)],
        ..Said::default()
    };
    let out = plugin.play(&[[0.5; 2]; 8], &said);
    let tone = [0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0];
    assert_eq!(out, tone.map(|tone| [tone; 2]));
    assert_eq!(plugin.play(&[[0.5; 2]], &Said::default()), [[1.0; 2]]);

    // Stopping lets go of it.
    // SAFETY: plain calls.
    unsafe {
        assert_eq!(plugin.sound.setProcessing(0), kResultOk);
        assert_eq!(plugin.sound.setProcessing(1), kResultOk);
    }
    assert_eq!(plugin.play(&[[0.5; 2]], &Said::default()), [[0.0; 2]]);

    // On a bus that there isn't, nobody hears it.
    let mut elsewhere = on(0, 127);
    elsewhere.busIndex = 1;
    let said = Said {
        notes: &[elsewhere],
        ..Said::default()
    };
    assert_eq!(plugin.play(&[[0.5; 2]], &said), [[0.0; 2]]);
}

#[test]
fn a_setting_can_be_turned_twice_in_a_block() {
    let plugin = Plugin::new(&[]);
    let said = Said {
        settings: &[
            (GAIN, &[(0, 0.25), (1, 0.5), (3, 0.5), (4, 0.0)]),
            // There is no such setting.
            (9, &[(0, 1.0)]),
        ],
        ..Said::default()
    };
    let out = plugin.play(&[[0.5, 0.25]; 6], &said);
    // The points before each jump are where it still was.
    let (before, loud, gone) = ([0.5, 0.25], [1.0, 0.5], [0.0, 0.0]);
    assert_eq!(out, [before, loud, loud, loud, gone, gone]);
}

#[test]
fn it_knows_where_the_song_is() {
    let plugin = Plugin::new(&[(1, 1.0)]);
    // SAFETY: zeros are one.
    let mut song = unsafe { MaybeUninit::<ProcessContext>::zeroed().assume_init() };
    (song.projectTimeMusic, song.tempo) = (9.5, 120.0);
    let mut play = |state| {
        song.state = state;
        let said = Said {
            song: Some(song),
            ..Said::default()
        };
        plugin.play(&[[0.0; 2]; 601], &said)
    };
    // It plays, and its beat and tempo are valid: bits 1, 9 and 10.
    let out = play((1 << 1) | (1 << 9) | (1 << 10));
    // At 120 beats a minute, one beat is 24,000 frames.
    assert_eq!((out[0], out[600]), ([9.5; 2], [9.525; 2]));
    let nowhere = [[-1.0; 2]; 601];
    assert_eq!(play((1 << 9) | (1 << 10)), nowhere, "it is stopped");
    assert_eq!(play((1 << 1) | (1 << 10)), nowhere, "there is no beat");
    // Without any of it the sound goes through.
    let out = plugin.play(&[[0.5; 2]], &Said::default());
    assert_eq!(out, [[0.5; 2]]);
    let needs = plugin.component.cast::<IProcessContextRequirements>();
    // SAFETY: a plain question. The answer is the beat, the tempo and whether it plays.
    let needs = unsafe { needs.unwrap().getProcessContextRequirements() };
    assert_eq!(needs, (1 << 2) | (1 << 6) | (1 << 10));
}

/// 0.5, 2, 64 and 0 in 32 bits.
const REMEMBERED: [u8; 16] = [0, 0, 0, 0x3F, 0, 0, 0, 0x40, 0, 0, 0x80, 0x42, 0, 0, 0, 0];

#[test]
fn it_remembers_what_was_set() {
    let set = [(GAIN, 0.125), (1, 1.0), (LATENCY, 64.0 / 4_096.0)];
    assert_eq!(Plugin::new(&set).state(), REMEMBERED);

    let plugin = Plugin::new(&[]);
    let usual = plugin.state();
    let usual_gain = [0, 0, 0x80, 0x3F];
    assert_eq!(usual, [&usual_gain[..], &[0; 12]].concat());
    // SAFETY: a stream that is there, or nothing.
    let (first, second) = unsafe {
        let ptr = |stream: &ComWrapper<Stream>| stream.as_com_ref().unwrap().as_ptr();
        let give = |bytes: &[u8], most| {
            let first = plugin.component.setState(ptr(&Stream::new(bytes, most)));
            let second = Stream::new(bytes, most);
            (first, plugin.controller.setComponentState(ptr(&second)))
        };
        for bytes in [&[][..], &REMEMBERED[..3], &REMEMBERED[..15]] {
            assert_eq!(give(bytes, 16), (kInvalidArgument, kInvalidArgument));
        }
        assert_eq!(plugin.state(), usual, "half of it is nothing");
        assert_eq!(plugin.component.setState(ptr::null_mut()), kInvalidArgument);
        assert_eq!(plugin.component.getState(ptr::null_mut()), kInvalidArgument);
        let went = plugin.controller.setComponentState(ptr::null_mut());
        assert_eq!(went, kInvalidArgument);
        assert_eq!(*lock(&plugin.handler.0), []);
        // It can also come in pieces.
        give(&REMEMBERED, 7)
    };
    assert_eq!((first, second), (kResultOk, kResultOk));
    assert_eq!(plugin.state(), REMEMBERED);
    let now = [0, 1, 2, 3].map(|id| plugin.now(id));
    assert_eq!(now, [0.125, 1.0, 0.015_625, 0.0]);
    assert_eq!(*lock(&plugin.handler.0), [8], "it will be later");
    plugin.restart();
    assert_eq!(plugin.latency(), 64);
}

#[test]
fn the_second_half_remembers_something_of_its_own() {
    let plugin = Plugin::new(&[]);
    let stream = Stream::new(&[], 3);
    // SAFETY: a stream that is there, or nothing.
    unsafe {
        let to = stream.as_com_ref().unwrap();
        assert_eq!(plugin.controller.getState(to.as_ptr()), kResultOk);
        assert_eq!(*lock(&stream.bytes), b"ctrl");
        let went = [&b"ctrl"[..], b"ctr", b"what", b""].map(|bytes| {
            let stream = Stream::new(bytes, 3);
            let from = stream.as_com_ref::<IBStream>().unwrap();
            plugin.controller.setState(from.as_ptr())
        });
        let no = kInvalidArgument;
        assert_eq!(went, [kResultOk, no, no, no]);
        assert_eq!(plugin.controller.setState(ptr::null_mut()), no);
        assert_eq!(plugin.controller.getState(ptr::null_mut()), no);
    }
}

#[test]
fn settings_arrive_without_any_sound() {
    let component: ComPtr<IComponent> = make(&PROCESSOR);
    let sound = component.cast::<IAudioProcessor>().unwrap();
    let louder = Said {
        settings: &[(GAIN, &[(0, 0.25), (0, 0.125)]), (1, &[(0, 1.0)])],
        ..Said::default()
    };
    // Not even activated.
    let went = louder.process(&sound, 0, &mut [], &mut []);
    assert_eq!(went, kResultOk);
    let stream = Stream::new(&[], 16);
    let to = stream.as_com_ref::<IBStream>().unwrap();
    // SAFETY: the stream is there.
    assert_eq!(unsafe { component.getState(to.as_ptr()) }, kResultOk);
    assert_eq!(lock(&stream.bytes)[..8], REMEMBERED[..8]);

    // Nor while it plays, and all three lists can be missing.
    let plugin = Plugin::new(&[]);
    plugin.flush(&[(GAIN, 0.5)]);
    // SAFETY: zeros are a block without anything.
    unsafe {
        let mut nothing = MaybeUninit::<ProcessData>::zeroed().assume_init();
        assert_eq!(plugin.sound.process(&raw mut nothing), kResultOk);
        assert_eq!(plugin.sound.process(ptr::null_mut()), kInvalidArgument);
    }
    let out = plugin.play(&[[0.25; 2]], &Said::default());
    assert_eq!(out, [[0.5; 2]]);
}

#[test]
fn it_only_plays_when_the_host_has_done_its_part() {
    let plugin = Plugin::new(&[(1, 0.5)]);
    let note = Said {
        notes: &[on(0, 127)],
        ..Said::default()
    };
    let nowhere = |frames| Said::default().process(&plugin.sound, frames, &mut [], &mut []);
    assert_eq!(nowhere(8), kInvalidArgument, "there is nowhere to put it");
    assert_eq!(nowhere(1_025), kInvalidArgument, "that is too long");
    // SAFETY: plain calls.
    unsafe {
        plugin.component.activateBus(1, 0, 0, 0);
        assert_eq!(plugin.play(&[[1.0; 2]], &note), [[0.0; 2]]);
        plugin.component.activateBus(1, 0, 0, 1);
        assert_eq!(plugin.play(&[[1.0; 2]], &note), [[1.0; 2]]);
        plugin.component.activateBus(0, 1, 0, 0);
        assert_eq!(plugin.play(&[[1.0; 2]], &note), [[0.0; 2]]);
        plugin.component.activateBus(0, 1, 0, 1);

        plugin.flush(&[(1, 0.0)]);
        plugin.component.activateBus(0, 0, 0, 0);
        assert_eq!(plugin.play(&[[1.0; 2]], &note), [[0.0; 2]]);
        plugin.component.activateBus(0, 0, 0, 1);
        assert_eq!(plugin.play(&[[1.0; 2]], &note), [[1.0; 2]]);
        assert_eq!(plugin.component.activateBus(0, 0, 2, 1), kInvalidArgument);

        plugin.sound.setProcessing(0);
        assert_eq!(nowhere(8), kNotInitialized);
        plugin.component.setActive(0);
        assert_eq!(plugin.sound.setProcessing(1), kNotInitialized);
        let nobody: ComPtr<IComponent> = make(&PROCESSOR);
        assert_eq!(nobody.setActive(1), kNotInitialized);
    }
}

#[test]
fn the_halves_talk_through_messages_of_the_host() {
    let plugin = Plugin::with(true);
    assert_eq!(plugin.text(1, 0.5), "1.00");
    let (first, second) = plugin.ends();
    // SAFETY: both are there.
    unsafe {
        assert_eq!(second.connect(first.as_ptr()), kResultFalse, "it is taken");
        assert_eq!(second.connect(ptr::null_mut()), kInvalidArgument);
        assert_eq!(second.disconnect(second.as_ptr()), kResultFalse);
        assert_eq!(second.disconnect(first.as_ptr()), kResultOk);
        assert_eq!(plugin.text(1, 0.5), "unconnected");
        assert_eq!(second.connect(first.as_ptr()), kResultOk);
    }
    assert_eq!(plugin.text(1, 0.5), "1.00");

    let mute = Plugin::with(false);
    assert_eq!(mute.text(1, 0.5), "unconnected");
    assert_eq!(mute.text(GAIN, 0.5), "2.00", "only one setting says so");

    // Nobody at all is there to make a message.
    let (component, controller) = (make::<IComponent>(&PROCESSOR), make(&CONTROLLER));
    let alone = Plugin {
        sound: component.cast().unwrap(),
        component,
        controller,
        handler: ComWrapper::new(Handler::default()),
    };
    let (first, second) = alone.ends();
    // SAFETY: both are there.
    unsafe {
        alone.controller.initialize(ptr::null_mut());
        assert_eq!(second.connect(first.as_ptr()), kResultOk);
    }
    assert_eq!(alone.text(1, 0.5), "unconnected");
}

#[test]
fn the_first_half_knows_that_it_was_greeted() {
    let processor = ComWrapper::new(Processor::new());
    let end = processor.as_com_ref::<IConnectionPoint>().unwrap();
    let say = |id: &CStr, name: &CStr, n| {
        let message = Message::new();
        // SAFETY: both texts end.
        unsafe {
            message.setMessageID(id.as_ptr());
            message.words.setInt(name.as_ptr(), n);
            end.notify(message.as_com_ref().unwrap().as_ptr())
        }
    };
    assert_eq!(say(c"hello", c"n", 8), kResultFalse);
    assert_eq!(say(c"hello", c"m", 7), kResultFalse);
    assert_eq!(say(c"bye", c"n", 7), kResultFalse);
    // SAFETY: nothing is allowed.
    assert_eq!(unsafe { end.notify(ptr::null_mut()) }, kInvalidArgument);
    assert!(!processor.is_greeted.load(Relaxed));
    assert_eq!(say(c"hello", c"n", 7), kResultOk);
    assert!(processor.is_greeted.load(Relaxed));
}

#[test]
fn nothing_of_the_host_is_kept_in_the_end() {
    let host = ComWrapper::new(Host {
        makes_messages: true,
    });
    let handler = ComWrapper::new(Handler::default());
    let controller: ComPtr<IEditController> = make(&CONTROLLER);
    // How many still hold on to something, by its own count.
    let holders = |of: &ComPtr<FUnknown>| {
        let more = of.clone().into_raw();
        // SAFETY: that was one more, which is given back.
        unsafe { <FUnknown as Unknown>::release(more) }
    };
    let (host, held) = (host.to_com_ptr().unwrap(), handler.to_com_ptr().unwrap());
    let before = [holders(&host), holders(&held)];
    // SAFETY: both are there.
    unsafe {
        controller.initialize(host.as_ptr());
        controller.setComponentHandler(handler.as_com_ref().unwrap().as_ptr());
        assert_eq!(
            [holders(&host), holders(&held)],
            before.map(|count| count + 1)
        );
        controller.terminate();
    }
    assert_eq!([holders(&host), holders(&held)], before);
}

#[test]
fn it_says_what_can_be_set() {
    let plugin = Plugin::new(&[]);
    // SAFETY: zeros are one, and there is room for every answer.
    unsafe {
        assert_eq!(plugin.controller.getParameterCount(), 4);
        let about = |index| {
            let mut info = MaybeUninit::<ParameterInfo>::zeroed().assume_init();
            let went = plugin.controller.getParameterInfo(index, &raw mut info);
            let numbers = (info.id, info.defaultNormalizedValue, info.flags);
            (went == kResultOk).then(|| (words(&info.title), numbers))
        };
        // Each can be automated, which is bit 0.
        assert_eq!(about(0), Some(("Gain".into(), (0, 0.25, 1))));
        assert_eq!(about(1), Some(("Mode".into(), (1, 0.0, 1))));
        assert_eq!(about(2), Some(("Latency".into(), (2, 0.0, 1))));
        assert_eq!(about(3), Some(("Trouble".into(), (3, 0.0, 1))));
        assert_eq!((about(4), about(-1)), (None, None));

        let value = |id, text: &str| {
            let (mut text, mut value) = (wide::<128>(text), UNTOUCHED.into());
            let text = text.as_mut_ptr();
            let went = plugin
                .controller
                .getParamValueByString(id, text, &raw mut value);
            (went, value)
        };
        assert_eq!(value(LATENCY, "1024"), (kResultOk, 0.25));
        assert_eq!(value(LATENCY, "late"), (kInvalidArgument, 9.0));
        assert_eq!(value(4, "1"), (kInvalidArgument, 9.0));
        let went = plugin.controller.setParamNormalized(4, 0.0);
        assert_eq!(went, kInvalidArgument);
        let view = plugin.controller.createView(c"editor".as_ptr());
        assert!(view.is_null(), "it has no window");
    }
    assert_eq!(plugin.text(LATENCY, 0.25), "1024.00");
    assert_eq!(plugin.now(GAIN), 0.25);
}

/// Ending the process and never coming back can only be tried in another process,
/// which the tests of the worker do.
#[test]
fn it_makes_the_trouble_it_is_asked_for() {
    let plugin = Plugin::new(&[(TROUBLE, 3.0 / 8.0)]);
    let out = plugin.play(&[[1.0; 2]; 3], &Said::default());
    assert!(out.iter().flatten().all(|sample| sample.is_nan()));

    let plugin = Plugin::new(&[(TROUBLE, 4.0 / 8.0)]);
    let began = Instant::now();
    assert_eq!(plugin.play(&[[1.0; 2]], &Said::default()), [[1.0; 2]]);
    assert!(began.elapsed() >= Duration::from_millis(20));

    let plugin = Plugin::new(&[(TROUBLE, 6.0 / 8.0)]);
    let went = Said::default().process(&plugin.sound, 8, &mut [], &mut []);
    assert_eq!(went, kResultOk, "it needs nowhere to put it");
    // SAFETY: plain questions.
    let counts = unsafe { [0, 1].map(|way| plugin.component.getBusCount(0, way)) };
    assert_eq!(counts, [2, 0]);
}
