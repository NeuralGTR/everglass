use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_foundation::{NSBundle, ns_string};

/// Asks the user whether this app may use the microphone, and tells `then`, maybe from another thread. When they have
/// answered before, `then` is told at once and no one is asked.
pub fn ask_microphone(then: impl Fn(bool) + Send + 'static) -> Result<(), String> {
    let me = NSBundle::mainBundle();
    // macOS ends an app that asks without saying why.
    if me.bundleIdentifier().is_some() && me.objectForInfoDictionaryKey(ns_string!("NSMicrophoneUsageDescription")).is_none() {
        return Err("The app doesn't say why it listens: give `microphone` in its Cargo.toml and bundle it again".into());
    }
    ask(then)
}

#[allow(unsafe_code)]
fn ask(then: impl Fn(bool) + Send + 'static) -> Result<(), String> {
    // SAFETY: A constant of the framework this links, set before any code runs.
    let audio = unsafe { AVMediaTypeAudio }.ok_or("macOS doesn't know of microphones")?;
    // SAFETY: Audio is one of the two kinds this may be asked for, from any thread.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::Authorized => then(true),
        AVAuthorizationStatus::NotDetermined => {
            let answer = RcBlock::new(move |yes: Bool| then(yes.as_bool()));
            // SAFETY: The kind is audio, as above. The block is copied by the system, called once from a thread of its own,
            // and what it holds may go there: `then` is Send.
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &answer) };
        }
        _ => then(false),
    }
    Ok(())
}
