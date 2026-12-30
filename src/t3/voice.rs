//! Audio only goes to T3's local speech model. The optional second pass uses
//! T3's transcript cleanup model, which can be hosted elsewhere.
use super::{array, text, transport::Local};
use crate::spoken::assist;
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

/// T3 gives up after about as long.
const PATIENCE: Duration = Duration::from_secs(130);
const PCM16: u32 = 0x8000_0000;
const SETUP: &str = "Set up a speech model in T3 under Settings, Voice.";

fn preferences(base: &Path) -> Value {
    std::fs::read(base.join("userdata/client-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Names of the microphones chosen in T3, in order. An empty name is the
/// Windows default.
pub fn microphones() -> Vec<String> {
    order(&preferences(&super::home()))
}

fn order(settings: &Value) -> Vec<String> {
    array(&settings["voiceMicrophones"])
        .iter()
        .filter_map(|m| match text(&m["kind"]) {
            "default" => Some(String::new()),
            _ => Some(text(&m["label"]).to_owned()).filter(|l| !l.is_empty()),
        })
        .collect()
}

fn options(settings: &Value) -> Value {
    let flag = |key: &str, default| settings[key].as_bool().unwrap_or(default);
    json!({
        "speechLanguage": settings["speechLanguage"].as_str().unwrap_or("auto"),
        "speechTranslateToEnglish": flag("speechTranslateToEnglish", false),
        "speechCustomWords": array(&settings["speechCustomWords"]),
        "speechRemoveFillerWords": flag("speechRemoveFillerWords", true),
        "speechCorrectionWord": text(&settings["speechCorrectionWord"]),
        "speechSilenceFiltering": flag("speechSilenceFiltering", true),
    })
}

fn frame(options: &Value, pcm: &[u8]) -> Vec<u8> {
    let options = options.to_string();
    let mut body = Vec::with_capacity(4 + options.len() + pcm.len());
    body.extend((options.len() as u32 | PCM16).to_le_bytes());
    body.extend(options.as_bytes());
    body.extend(pcm);
    body
}

/// Checks that T3 can transcribe and loads its model, which can take seconds.
pub(super) fn prepare(local: &Local) -> Result<()> {
    let (code, status) = local.get("/api/voice/status", Duration::from_secs(20))?;
    ensure!(code == 200, "This version of T3 can’t transcribe speech.");
    if status["supported"] != true {
        let reason = text(&status["reason"]);
        bail!("{}", if reason.is_empty() { SETUP } else { reason });
    }
    ensure!(status["state"] != "missing-model", SETUP);
    if status["supportsConcurrentPreparation"] == true
        && status["modelUnloadTimeout"] != "immediately"
    {
        // Only a head start. Transcribing loads the model as well.
        let _ = local.post("/api/voice/models/prepare", &[], PATIENCE);
    }
    Ok(())
}

pub(super) fn transcribe(local: &Local, base: &Path, pcm: &[u8]) -> Result<String> {
    let body = frame(&options(&preferences(base)), pcm);
    let (code, reply) = local.post("/api/voice/transcribe", &body, PATIENCE)?;
    if code != 200 {
        bail!(
            "{}",
            match text(&reply["reason"]) {
                "speech_busy" => "T3 is transcribing something else. Try again in a moment.",
                "speech_unavailable" => SETUP,
                _ => "T3 couldn’t transcribe that.",
            }
        );
    }
    Ok(text(&reply["text"]).trim().to_owned())
}

fn question(heard: &str) -> Value {
    json!({
        "transcript": heard,
        "options": {
            "speechCustomWords": [],
            "speechPostProcessingPrompt": {
                "mode": "custom",
                "customInstructions": assist::instructions(),
            }
        },
        "draft": {"text": "", "selection": {"start": 0, "end": 0}},
    })
}

pub(super) fn interpret(local: &Local, heard: &str) -> Result<String> {
    let (code, reply) = local.post_json(
        "/api/voice/post-process",
        &question(heard),
        Duration::from_secs(10),
    )?;
    ensure!(code == 200, "T3's cleanup model is unavailable ({code}).");
    Ok(text(&reply["text"]).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_cleanup_only_supplies_the_transcript_and_fixed_instructions() {
        let mut body = question("Watts still running?");
        assert_eq!(body["options"]["speechCustomWords"], json!([]));
        assert_eq!(
            body["options"]["speechPostProcessingPrompt"]["mode"],
            "custom"
        );
        assert_eq!(
            body["draft"],
            json!({"text":"","selection":{"start":0,"end":0}})
        );
        assert_eq!(body["transcript"], "Watts still running?");
        body["transcript"] = json!("Anything in flight?");
        assert_eq!(body, question("Anything in flight?"));
    }

    #[test]
    fn speech_requests_carry_the_options_then_the_samples() {
        let settings = json!({"speechLanguage":"de","speechCustomWords":["Perch"],
            "speechRemoveFillerWords":false,"unrelated":"secret"});
        let body = frame(&options(&settings), &[1, 0, 255, 127]);
        let head = u32::from_le_bytes(body[..4].try_into().unwrap());
        assert_eq!(head & PCM16, PCM16);
        let end = 4 + (head & !PCM16) as usize;
        let sent: Value = serde_json::from_slice(&body[4..end]).unwrap();
        assert_eq!(sent["speechLanguage"], "de");
        assert_eq!(sent["speechCustomWords"], json!(["Perch"]));
        assert_eq!(sent["speechRemoveFillerWords"], false);
        assert_eq!(sent["speechSilenceFiltering"], true);
        assert!(!sent.to_string().contains("secret"));
        assert_eq!(body[end..], [1, 0, 255, 127]);
        assert_eq!(options(&Value::Null)["speechLanguage"], "auto");
    }

    #[test]
    fn microphones_keep_the_order_chosen_in_t3() {
        let settings = json!({"voiceMicrophones":[
            {"kind":"device","deviceId":"a","label":"Desk mic (14ed:1012)"},
            {"kind":"default"}, {"kind":"device","deviceId":"b"}]});
        assert_eq!(order(&settings), ["Desk mic (14ed:1012)", ""]);
        assert!(order(&Value::Null).is_empty());
    }

    /// Speaks through Windows, never through a microphone.
    #[test]
    #[ignore = "transcribes synthetic speech with the running T3's local model"]
    fn t3_transcribes_synthetic_speech() -> Result<()> {
        let path = std::env::temp_dir().join(format!("perch-speech-{}.wav", uuid::Uuid::new_v4()));
        let script = "Add-Type -AssemblyName System.Speech;\
            $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,'Sixteen','Mono');\
            $s = New-Object System.Speech.Synthesis.SpeechSynthesizer;\
            $s.SetOutputToWaveFile($env:PERCH_SPEECH, $f);\
            $s.Speak('Please add a test for the search filter.'); $s.Dispose()";
        let made = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("PERCH_SPEECH", &path)
            .status()?;
        ensure!(made.success(), "Windows could not make the sample");
        let wav = std::fs::read(&path)?;
        std::fs::remove_file(&path)?;
        let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let base = super::super::home();
        let local = super::super::transport::Link::connect(&base, false)?.local();
        prepare(&local)?;
        let heard = transcribe(&local, &base, &wav[data..])?.to_lowercase();
        ensure!(
            heard.contains("add a test") && heard.contains("search filter"),
            "Heard something else"
        );
        Ok(())
    }
}
