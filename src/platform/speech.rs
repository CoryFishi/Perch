//! Reads text aloud with the default Windows voice. Nothing leaves this PC.
use super::sound::Apartment;
use std::sync::mpsc::{self, Sender};
use windows::Win32::Media::Speech::{
    ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{HSTRING, PCWSTR};

/// Dropping this stops the voice.
#[derive(Debug)]
pub struct Speaker(Sender<Option<String>>);

impl Speaker {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<Option<String>>();
        let _ = std::thread::Builder::new()
            .name("Perch voice".into())
            .spawn(move || {
                let Some(_apartment) = Apartment::init() else {
                    return;
                };
                let Ok(voice) =
                    (unsafe { CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL) })
                else {
                    return;
                };
                let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                while let Ok(text) = rx.recv() {
                    // Each call replaces what is being said. The voice copies the text.
                    let _ = match text {
                        Some(text) => unsafe { voice.Speak(&HSTRING::from(text), flags, None) },
                        None => unsafe { voice.Speak(PCWSTR::null(), flags, None) },
                    };
                }
                let _ = unsafe { voice.Speak(PCWSTR::null(), flags, None) };
            });
        Self(tx)
    }
    pub fn say(&self, text: &str) {
        let _ = self.0.send(Some(text.into()));
    }
    pub fn stop(&self) {
        let _ = self.0.send(None);
    }
}

impl Default for Speaker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "creates the default Windows voice without speaking"]
    fn windows_has_a_voice() {
        let _apartment = Apartment::init().unwrap();
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.unwrap();
        unsafe { voice.GetVoice() }.unwrap();
    }
}
