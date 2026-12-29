use std::{ffi::c_void, ptr};

use vst3::{
    ComPtr,
    Steinberg::{
        FUnknown, FUnknown_iid, IBStream_iid, TUID,
        Vst::{
            IAttributeList, IAttributeList_iid, IAttributeListTrait, IHostApplication,
            IHostApplicationTrait, IMessage, IMessage_iid, IMessageTrait, IPlugInterfaceSupport,
            IPlugInterfaceSupportTrait,
        },
        kInvalidArgument, kResultFalse, kResultOk, kResultTrue, tresult,
    },
    uid,
};

use super::{Application, holders, leaves_nothing, text};

/// What a plugin is given when it starts.
fn context(name: &str) -> ComPtr<FUnknown> {
    Application::new(name).to_com_ptr().unwrap()
}

fn host() -> ComPtr<IHostApplication> {
    context("Us").cast().unwrap()
}

/// Ask for something new. There is something else in its place before.
fn ask(host: &ComPtr<IHostApplication>, mut kind: TUID, mut iid: TUID) -> (tresult, *mut c_void) {
    let mut made = ptr::dangling_mut();
    // SAFETY: both are ids, and there is room for the answer.
    let went = unsafe { host.createInstance(&raw mut kind, &raw mut iid, &raw mut made) };
    (went, made)
}

#[test]
fn it_says_its_name() {
    let name = |ours: &str| {
        let host: ComPtr<IHostApplication> = context(ours).cast().unwrap();
        let mut room = [7; 128];
        // SAFETY: there is room for a name.
        assert_eq!(unsafe { host.getName(&raw mut room) }, kResultOk);
        assert_eq!(room[127], 0);
        text(&room)
    };
    assert_eq!(name("Unnamed Studio"), "Unnamed Studio");
    assert_eq!(name(""), "");
    assert_eq!(name(&"é".repeat(200)), "é".repeat(127));
    // SAFETY: it may be null.
    assert_eq!(unsafe { host().getName(ptr::null_mut()) }, kInvalidArgument);
}

#[test]
fn it_makes_messages_and_lists() {
    leaves_nothing(|| {
        let host = host();
        let (went, made) = ask(&host, IMessage_iid, IMessage_iid);
        assert_eq!(went, kResultOk);
        // SAFETY: it is a message, and counted for us.
        let message = unsafe { ComPtr::from_raw(made.cast::<IMessage>()) }.unwrap();
        assert_eq!(holders(message.as_ptr()), 1);
        // SAFETY: there is no name yet.
        assert_eq!(unsafe { message.getMessageID() }, ptr::null());

        let (went, made) = ask(&host, IAttributeList_iid, IAttributeList_iid);
        assert_eq!(went, kResultOk);
        // SAFETY: it is a list, and counted for us.
        let list = unsafe { ComPtr::from_raw(made.cast::<IAttributeList>()) }.unwrap();
        assert_eq!(holders(list.as_ptr()), 1);
        // SAFETY: the name ends.
        assert_eq!(unsafe { list.setInt(c"a".as_ptr(), 1) }, kResultOk);

        let (went, made) = ask(&host, IMessage_iid, FUnknown_iid);
        assert_eq!(went, kResultOk);
        // SAFETY: it is whatever it is, and counted for us.
        let something = unsafe { ComPtr::from_raw(made.cast::<FUnknown>()) }.unwrap();
        assert!(something.cast::<IMessage>().is_some());
    });
}

#[test]
fn it_makes_nothing_else() {
    let host = host();
    let nothing = (kResultFalse, ptr::null_mut());
    leaves_nothing(|| {
        for (kind, interface) in [
            (IMessage_iid, IAttributeList_iid),
            (IAttributeList_iid, IMessage_iid),
            (IBStream_iid, IBStream_iid),
            (FUnknown_iid, FUnknown_iid),
            ([0; 16], [0; 16]),
        ] {
            assert_eq!(ask(&host, kind, interface), nothing);
        }
    });

    let (mut id, null) = (IMessage_iid, ptr::null_mut());
    let id = &raw mut id;
    for (kind, interface) in [(null, id), (id, null), (null, null)] {
        let mut made = ptr::dangling_mut();
        // SAFETY: each is an id or null, and there is room for the answer.
        let went = unsafe { host.createInstance(kind, interface, &raw mut made) };
        assert_eq!((went, made), (kInvalidArgument, ptr::null_mut()));
    }
    // SAFETY: the answer may have nowhere to go.
    let went = unsafe { host.createInstance(id, id, ptr::null_mut()) };
    assert_eq!(went, kInvalidArgument);
}

/// The numbers are copied from the headers of the SDK.
#[test]
fn it_says_what_it_uses() {
    let host: ComPtr<IPlugInterfaceSupport> = context("Us").cast().unwrap();
    // SAFETY: it is an id.
    let uses = |id: TUID| unsafe { host.isPlugInterfaceSupported(&raw const id) };
    for (name, id) in [
        (
            "IComponent",
            uid(0xE831_FF31, 0xF2D5_4301, 0x928E_BBEE, 0x2569_7802),
        ),
        (
            "IAudioProcessor",
            uid(0x4204_3F99, 0xB7DA_453C, 0xA569_E79D, 0x9AAE_C33D),
        ),
        (
            "IEditController",
            uid(0xDCD7_BBE3, 0x7742_448D, 0xA874_AACC, 0x979C_759E),
        ),
        (
            "IConnectionPoint",
            uid(0x70A4_156F, 0x6E6E_4026, 0x9891_48BF, 0xAA60_D8D1),
        ),
        (
            "IPlugView",
            uid(0x5BC3_2507, 0xD060_49EA, 0xA615_1B52, 0x2B75_5B29),
        ),
    ] {
        assert_eq!(uses(id), kResultTrue, "{name}");
    }
    // A plugin that has these is welcome, but we would never ask.
    for (name, id) in [
        (
            "IEditController2",
            uid(0x7F4E_FE59, 0xF320_4967, 0xAC27_A3AE, 0xAFB6_3038),
        ),
        (
            "IMidiMapping",
            uid(0xDF0F_F9F7, 0x49B7_4669, 0xB63A_B732, 0x7ADB_F5E5),
        ),
        (
            "IProcessContextRequirements",
            uid(0x2A65_4303, 0xEF76_4E3D, 0x95B5_FE83, 0x730E_F6D0),
        ),
        (
            "IUnitInfo",
            uid(0x3D4B_D6B5, 0x913A_4FD2, 0xA886_E768, 0xA5EB_92C1),
        ),
        (
            "IUnitData",
            uid(0x6C38_9611, 0xD391_455D, 0xB870_B833, 0x94A0_EFDD),
        ),
        ("IMessage", IMessage_iid),
        ("FUnknown", FUnknown_iid),
        ("nothing", [0; 16]),
    ] {
        assert_eq!(uses(id), kResultFalse, "{name}");
    }
    // SAFETY: it may be null.
    let went = unsafe { host.isPlugInterfaceSupported(ptr::null()) };
    assert_eq!(went, kInvalidArgument);
}

#[test]
fn it_is_one_thing_whichever_way_a_plugin_looks_at_it() {
    leaves_nothing(|| {
        let context = context("Us");
        let host: ComPtr<IHostApplication> = context.cast().unwrap();
        let support: ComPtr<IPlugInterfaceSupport> = host.cast().unwrap();
        assert_eq!(holders(context.as_ptr()), 3);
        let again: ComPtr<FUnknown> = support.cast().unwrap();
        assert_eq!(again.as_ptr(), context.as_ptr());
        assert!(context.cast::<IMessage>().is_none());
        drop((context, host, again));
        assert_eq!(holders(support.as_ptr()), 1);
    });
}
