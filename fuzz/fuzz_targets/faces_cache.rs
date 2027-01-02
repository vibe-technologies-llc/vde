#![no_main]

use libfuzzer_sys::fuzz_target;
use vde_faces::{Cache, Codepoints};

fn exercise_codepoints(cp: &Codepoints) {
    let _ = cp.len();
    let _ = cp.contains('a');
    let _ = cp.contains('ğ');
    let _ = cp.iter().take(64).count();
    let _ = cp.covers_text("Boats leave at dawn, 05:48");
}

fuzz_target!(|bytes: &[u8]| {
    if let Some(snapshot) = Cache::decode_snapshot(bytes) {
        for family in &snapshot.families {
            exercise_codepoints(&family.codepoints);
        }
    }

    if let Some(cache) = Cache::decode(bytes) {
        if let Some(snapshot) = &cache.snapshot {
            for family in &snapshot.families {
                exercise_codepoints(&family.codepoints);
            }
        }

        for file in &cache.files {
            for face in &file.faces {
                exercise_codepoints(&face.codepoints);
            }
        }
    }
});
