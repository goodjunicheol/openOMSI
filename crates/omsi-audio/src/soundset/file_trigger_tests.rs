//! `(T.F.trigger)` with an empty or a blank file name (0x74f2e8).

use super::*;

fn announcer(engine: &AudioEngine, clip: Option<Arc<Clip>>) -> SoundSet {
    let mut set = SoundSet::new(engine, &SoundCfg::default(), Path::new("/nonexistent"));
    set.sounds.push(RuntimeSound::new(
        SoundEntry {
            file: "gong.wav".into(),
            volume: 1.0,
            triggers: vec!["ann".into()],
            ..Default::default()
        },
        clip,
    ));
    set
}

fn gong() -> Arc<Clip> {
    Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![1000; 4800],
    })
}

fn playing(set: &SoundSet, engine: &AudioEngine) -> bool {
    set.sounds[0].voice.is_some_and(|id| engine.is_playing(id))
}

#[test]
fn an_empty_file_plays_the_entry_s_own_file_again() {
    let engine = AudioEngine::silent();
    let clip = gong();
    let mut set = announcer(&engine, Some(clip.clone()));
    set.play_file_trigger(&engine, "ANN", "", &|_| None, &Mat4::IDENTITY);
    assert!(playing(&set, &engine));
    let first = set.sounds[0].voice;
    assert!(
        set.sounds[0]
            .clip
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &clip)),
        "the file it had"
    );
    // fired again: started anew
    set.play_file_trigger(&engine, "ann", "", &|_| None, &Mat4::IDENTITY);
    assert!(playing(&set, &engine));
    assert_ne!(set.sounds[0].voice, first);
    assert!(first.is_some_and(|id| !engine.is_playing(id)));
}

#[test]
fn a_blank_file_plays_nothing() {
    let engine = AudioEngine::silent();
    let mut set = announcer(&engine, Some(gong()));
    set.play_file_trigger(&engine, "ann", " ", &|_| None, &Mat4::IDENTITY);
    assert!(set.sounds[0].voice.is_none());
}

/// (edited build) `" " (T.F.x)` stops nothing and leaves the entry its sound: `""` plays it
/// again afterwards.
#[test]
fn a_blank_file_leaves_the_entry_its_sound() {
    let engine = AudioEngine::silent();
    let mut set = announcer(&engine, Some(gong()));
    set.play_file_trigger(&engine, "ann", " ", &|_| None, &Mat4::IDENTITY);
    assert!(set.sounds[0].clip.is_some());
    set.play_file_trigger(&engine, "ann", "", &|_| None, &Mat4::IDENTITY);
    assert!(playing(&set, &engine), "its own file again");
}

/// (edited build) A named file that is not there does the same: nothing plays for it, and
/// the entry keeps the sound it had.
#[test]
fn a_missing_file_leaves_the_entry_its_sound() {
    let engine = AudioEngine::silent();
    let mut set = announcer(&engine, Some(gong()));
    set.play_file_trigger(&engine, "ann", "missing.wav", &|_| None, &Mat4::IDENTITY);
    assert!(set.sounds[0].clip.is_some());
    set.play_file_trigger(&engine, "ann", "", &|_| None, &Mat4::IDENTITY);
    assert!(playing(&set, &engine), "its own file again");
}

#[test]
fn an_empty_file_without_a_file_to_play_again_is_silent() {
    let engine = AudioEngine::silent();
    let mut set = announcer(&engine, None);
    set.play_file_trigger(&engine, "ann", "", &|_| None, &Mat4::IDENTITY);
    assert!(set.sounds[0].voice.is_none());
}

#[test]
fn another_trigger_s_empty_file_leaves_the_entry_alone() {
    let engine = AudioEngine::silent();
    let mut set = announcer(&engine, Some(gong()));
    set.play_file_trigger(&engine, "door", "", &|_| None, &Mat4::IDENTITY);
    assert!(set.sounds[0].voice.is_none());
}

/// The announcement slider (#4402) takes what a `(T.F.)` plays and the `[sound] N` entries
/// made for it; the door's sound stays as it was.
#[test]
fn the_announcement_gain_takes_the_announcements_and_nothing_else() {
    let _g = super::tests::globals();
    let engine = AudioEngine::capture(48_000);
    let mut set = announcer(&engine, Some(gong()));
    set.sounds.push(RuntimeSound::new(
        SoundEntry {
            file: "door.wav".into(),
            volume: 1.0,
            triggers: vec!["door".into()],
            ..Default::default()
        },
        Some(gong()),
    ));
    let numbered = RuntimeSound::new(
        SoundEntry {
            file: "0".into(),
            triggers: vec!["ibis".into()],
            ..Default::default()
        },
        None,
    );
    assert!(numbered.announce, "a `[sound] N` waits for a script's file");
    assert!(!set.sounds[0].announce && !set.sounds[1].announce);
    set.set_announce_gain(0.5);
    set.play_file_trigger(&engine, "ann", "", &|_| None, &Mat4::IDENTITY);
    set.update(&engine, &|_| None, &Mat4::IDENTITY, &["door".into()]);
    let gain = |i: usize| {
        set.sounds[i]
            .voice
            .and_then(|id| engine.voice_state(id))
            .map(|v| v.1)
    };
    assert!(
        set.sounds[0].announce,
        "played by a `(T.F.)`: an announcement"
    );
    let (ann, door) = (gain(0).unwrap(), gain(1).unwrap());
    assert!((ann - 0.5).abs() < 0.01, "the announcement at half: {ann}");
    assert!(door > 0.9, "the door untouched: {door}");
}
