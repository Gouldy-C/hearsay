//! The English voices in Kokoro v1.0 (`kokoro-multi-lang-v1_0`).
//! `sid` is the speaker index inside `voices.bin`; every voice ships in the same
//! download, so switching voices is instant.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gender {
    Female,
    Male,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    American,
    British,
}

#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub id: &'static str,
    pub sid: i32,
    pub name: &'static str,
    pub gender: Gender,
    pub accent: Accent,
}

impl Voice {
    pub fn label(&self) -> String {
        let g = match self.gender {
            Gender::Female => "female",
            Gender::Male => "male",
        };
        let a = match self.accent {
            Accent::American => "US",
            Accent::British => "UK",
        };
        format!("{} ({a} {g})", self.name)
    }
}

const fn v(id: &'static str, sid: i32, name: &'static str, gender: Gender, accent: Accent) -> Voice {
    Voice { id, sid, name, gender, accent }
}

use Accent::*;
use Gender::*;

pub const VOICES: &[Voice] = &[
    v("af_alloy", 0, "Alloy", Female, American),
    v("af_aoede", 1, "Aoede", Female, American),
    v("af_bella", 2, "Bella", Female, American),
    v("af_heart", 3, "Heart", Female, American),
    v("af_jessica", 4, "Jessica", Female, American),
    v("af_kore", 5, "Kore", Female, American),
    v("af_nicole", 6, "Nicole", Female, American),
    v("af_nova", 7, "Nova", Female, American),
    v("af_river", 8, "River", Female, American),
    v("af_sarah", 9, "Sarah", Female, American),
    v("af_sky", 10, "Sky", Female, American),
    v("am_adam", 11, "Adam", Male, American),
    v("am_echo", 12, "Echo", Male, American),
    v("am_eric", 13, "Eric", Male, American),
    v("am_fenrir", 14, "Fenrir", Male, American),
    v("am_liam", 15, "Liam", Male, American),
    v("am_michael", 16, "Michael", Male, American),
    v("am_onyx", 17, "Onyx", Male, American),
    v("am_puck", 18, "Puck", Male, American),
    v("am_santa", 19, "Santa", Male, American),
    v("bf_alice", 20, "Alice", Female, British),
    v("bf_emma", 21, "Emma", Female, British),
    v("bf_isabella", 22, "Isabella", Female, British),
    v("bf_lily", 23, "Lily", Female, British),
    v("bm_daniel", 24, "Daniel", Male, British),
    v("bm_fable", 25, "Fable", Male, British),
    v("bm_george", 26, "George", Male, British),
    v("bm_lewis", 27, "Lewis", Male, British),
];

pub fn find(id: &str) -> Option<&'static Voice> {
    let id = id.trim().to_ascii_lowercase();
    VOICES.iter().find(|v| v.id == id || v.name.eq_ignore_ascii_case(&id))
}

/// The voice to use for `id`, falling back to the default female voice.
pub fn resolve(id: &str) -> &'static Voice {
    find(id).unwrap_or_else(|| find("af_heart").expect("default voice exists"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_sids_match_index() {
        for (i, v) in VOICES.iter().enumerate() {
            assert_eq!(v.sid as usize, i, "{}", v.id);
        }
    }

    #[test]
    fn lookup_by_id_or_name() {
        assert_eq!(find("AM_MICHAEL").unwrap().sid, 16);
        assert_eq!(find("heart").unwrap().id, "af_heart");
        assert_eq!(resolve("nope").id, "af_heart");
    }
}
