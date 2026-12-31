//! Lightweight EN/ES localization & Reduce-Motion context helpers for `granos`.

use crate::presets::{PresetInstrument, PresetPurpose};
use nih_plug_egui::egui;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum UiLang {
    #[default]
    En,
    Es,
}

const LANG_KEY: &str = "ofv_ui_lang";
const REDUCE_KEY: &str = "ofv_reduce_motion";

#[inline]
pub fn set_ui_lang(ctx: &egui::Context, lang: UiLang) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(LANG_KEY), lang));
}

#[inline]
pub fn ui_lang(ctx: &egui::Context) -> UiLang {
    ctx.data(|d| d.get_temp::<UiLang>(egui::Id::new(LANG_KEY)))
        .unwrap_or(UiLang::En)
}

#[inline]
pub fn set_reduce_motion(ctx: &egui::Context, reduce: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(REDUCE_KEY), reduce));
}

#[inline]
pub fn is_reduce_motion(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new(REDUCE_KEY)))
        .unwrap_or(false)
}

/// Returns `0.0` when Reduce Animations is enabled, otherwise `secs`.
#[inline]
pub fn anim_time(ctx: &egui::Context, secs: f32) -> f32 {
    if is_reduce_motion(ctx) {
        0.0
    } else {
        secs
    }
}

#[inline]
pub fn tr(lang: UiLang, en: &'static str, es: &'static str) -> &'static str {
    match lang {
        UiLang::En => en,
        UiLang::Es => es,
    }
}

#[inline]
pub fn tr_ctx(ctx: &egui::Context, en: &'static str, es: &'static str) -> &'static str {
    tr(ui_lang(ctx), en, es)
}

pub fn purpose_label(p: PresetPurpose, lang: UiLang) -> &'static str {
    match lang {
        UiLang::En => p.label(),
        UiLang::Es => match p {
            PresetPurpose::Init => "Inicio",
            PresetPurpose::AmbientPads => "Ambiente / Pads",
            PresetPurpose::RhythmicGlitch => "Rítmico / Glitch",
            PresetPurpose::TextureGrain => "Textura / Grano",
            PresetPurpose::DistortionLoFi => "Distorsión / Lo-Fi",
            PresetPurpose::SpaceReverb => "Espacio / Reverb",
            PresetPurpose::PitchShimmer => "Tono / Brillo",
            PresetPurpose::SpectralFreeze => "Congelado Esp.",
        },
    }
}

pub fn instrument_label(i: PresetInstrument, lang: UiLang) -> &'static str {
    match lang {
        UiLang::En => i.label(),
        UiLang::Es => match i {
            PresetInstrument::Utility => "Utilidad / Limpio",
            PresetInstrument::MelodicLeads => "Melodía / Leads",
            PresetInstrument::ChordsKeys => "Acordes / Teclas",
            PresetInstrument::DrumsBus => "Batería / Bus",
            PresetInstrument::HiHats => "Hi-Hats",
            PresetInstrument::Snares => "Cajas / Snares",
            PresetInstrument::Percussion => "Percusión",
            PresetInstrument::Bass808 => "Bajo / 808",
            PresetInstrument::VocalsFx => "Voces / FX",
        },
    }
}
