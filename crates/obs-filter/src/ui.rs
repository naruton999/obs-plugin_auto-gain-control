use std::ffi::{CStr, CString, c_int, c_void};
use std::ptr;
use std::sync::atomic::Ordering;

use agc_core::{Params, estimated_latency_samples};

use crate::ffi::{self, ObsData, ObsProperties, ObsProperty};
use crate::filter::FilterData;
use crate::guard;
use crate::preset::{Preset, PresetEntry, parse_name};

const LOG_WARNING: c_int = 200;
const LOG_INFO: c_int = 300;

/// Presets compiled into the plugin so the list is never empty, even when the
/// data folder or preset files are missing.
const BUILTIN_PRESETS: [(&str, &str); 1] =
    [("standard", include_str!("../../../presets/standard.toml"))];

pub(crate) unsafe extern "C" fn get_defaults(settings: *mut ObsData) {
    guard((), || {
        if settings.is_null() {
            return;
        }

        let defaults = Preset::default();
        unsafe {
            ffi::obs_data_set_default_double(
                settings,
                c"target_dbfs".as_ptr(),
                defaults.target_dbfs as f64,
            );

            ffi::obs_data_set_default_double(
                settings,
                c"max_gain_db".as_ptr(),
                defaults.max_gain_db as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"min_gain_db".as_ptr(),
                defaults.min_gain_db as f64,
            );

            ffi::obs_data_set_default_double(
                settings,
                c"attack_ms".as_ptr(),
                defaults.attack_ms as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"release_ms".as_ptr(),
                defaults.release_ms as f64,
            );

            ffi::obs_data_set_default_double(
                settings,
                c"silence_threshold_dbfs".as_ptr(),
                defaults.silence_threshold_dbfs as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"hold_ms".as_ptr(),
                defaults.hold_ms as f64,
            );

            ffi::obs_data_set_default_bool(
                settings,
                c"comp_enabled".as_ptr(),
                defaults.comp_enabled,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_threshold_offset_db".as_ptr(),
                defaults.comp_threshold_offset_db as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_ratio".as_ptr(),
                defaults.comp_ratio as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_attack_ms".as_ptr(),
                defaults.comp_attack_ms as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_release_ms".as_ptr(),
                defaults.comp_release_ms as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_knee_db".as_ptr(),
                defaults.comp_knee_db as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"comp_mix_percent".as_ptr(),
                defaults.comp_mix_percent as f64,
            );

            ffi::obs_data_set_default_bool(
                settings,
                c"limiter_enabled".as_ptr(),
                defaults.limiter_enabled,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"limiter_ceiling_dbfs".as_ptr(),
                defaults.limiter_ceiling_dbfs as f64,
            );
            ffi::obs_data_set_default_double(
                settings,
                c"limiter_release_ms".as_ptr(),
                defaults.limiter_release_ms as f64,
            );

            ffi::obs_data_set_default_bool(settings, c"bypass".as_ptr(), false);
            ffi::obs_data_set_default_string(settings, c"preset".as_ptr(), c"standard".as_ptr());
        }
    });
}

pub(crate) unsafe extern "C" fn update(data: *mut c_void, settings: *mut ObsData) {
    guard((), || {
        if data.is_null() || settings.is_null() {
            return;
        }

        let filter = unsafe { &mut *data.cast::<FilterData>() };
        let params = unsafe { read_params(settings) }.sanitized();
        filter.params.store(params);
        let latency = estimated_latency_samples(filter.sample_rate, &params);
        filter.latency.store(latency as u64, Ordering::Relaxed);
    });
}

pub(crate) unsafe extern "C" fn get_properties(data: *mut c_void) -> *mut ObsProperties {
    guard(ptr::null_mut(), || {
        let (preset_entries, latency_ms) = if data.is_null() {
            let params = Params::default();
            let latency = estimated_latency_samples(48_000.0, &params);
            (
                load_presets()
                    .iter()
                    .map(|entry| (entry.display.clone(), entry.file.clone()))
                    .collect::<Vec<_>>(),
                latency as f32 / 48_000.0 * 1000.0,
            )
        } else {
            let filter = unsafe { &mut *data.cast::<FilterData>() };
            filter.presets = load_presets();
            let latency = filter.latency.load(Ordering::Relaxed) as usize;
            let entries = filter
                .presets
                .iter()
                .map(|entry| (entry.display.clone(), entry.file.clone()))
                .collect::<Vec<_>>();
            (entries, latency as f32 / filter.sample_rate * 1000.0)
        };

        let props = unsafe { ffi::obs_properties_create() };
        if props.is_null() {
            return props;
        }

        unsafe {
            let list = ffi::obs_properties_add_list(
                props,
                c"preset".as_ptr(),
                c"プリセット".as_ptr(),
                ffi::OBS_COMBO_TYPE_LIST,
                ffi::OBS_COMBO_FORMAT_STRING,
            );
            if !list.is_null() {
                for (display, file) in &preset_entries {
                    let (Ok(label), Ok(value)) =
                        (CString::new(display.as_str()), CString::new(file.as_str()))
                    else {
                        continue;
                    };
                    ffi::obs_property_list_add_string(list, label.as_ptr(), value.as_ptr());
                }
            }
            ffi::obs_properties_add_button(
                props,
                c"preset_apply".as_ptr(),
                c"プリセットを適用".as_ptr(),
                Some(apply_preset),
            );
            if preset_entries.is_empty() {
                ffi::obs_properties_add_text(
                    props,
                    c"preset_error".as_ptr(),
                    c"プリセットを読み込めませんでした".as_ptr(),
                    ffi::OBS_TEXT_INFO,
                );
            }

            // dB parameters use the same 0.1 step as the OBS standard gain
            // filter. OBS's numeric field shows 2 decimals, so direct input
            // accepts 0.01 dB while sliders and arrow keys move in 0.1 dB.
            let target = ffi::obs_properties_add_float_slider(
                props,
                c"target_dbfs".as_ptr(),
                c"目標レベル".as_ptr(),
                -30.0,
                -6.0,
                0.1,
            );
            if !target.is_null() {
                ffi::obs_property_float_set_suffix(target, c" dBFS".as_ptr());
            }

            let max_gain = ffi::obs_properties_add_float_slider(
                props,
                c"max_gain_db".as_ptr(),
                c"最大ブースト".as_ptr(),
                0.0,
                30.0,
                0.1,
            );
            if !max_gain.is_null() {
                ffi::obs_property_float_set_suffix(max_gain, c" dB".as_ptr());
            }

            let min_gain = ffi::obs_properties_add_float_slider(
                props,
                c"min_gain_db".as_ptr(),
                c"最大カット".as_ptr(),
                -20.0,
                0.0,
                0.1,
            );
            if !min_gain.is_null() {
                ffi::obs_property_float_set_suffix(min_gain, c" dB".as_ptr());
            }

            let attack = ffi::obs_properties_add_float_slider(
                props,
                c"attack_ms".as_ptr(),
                c"アタック（ゲインを下げる速さ）".as_ptr(),
                1.0,
                100.0,
                1.0,
            );
            if !attack.is_null() {
                ffi::obs_property_float_set_suffix(attack, c" ms".as_ptr());
            }

            let release = ffi::obs_properties_add_float_slider(
                props,
                c"release_ms".as_ptr(),
                c"リリース（ゲインを上げる速さ）".as_ptr(),
                50.0,
                2000.0,
                1.0,
            );
            if !release.is_null() {
                ffi::obs_property_float_set_suffix(release, c" ms".as_ptr());
            }

            let threshold = ffi::obs_properties_add_float_slider(
                props,
                c"silence_threshold_dbfs".as_ptr(),
                c"無音しきい値".as_ptr(),
                -70.0,
                -30.0,
                0.1,
            );
            if !threshold.is_null() {
                ffi::obs_property_float_set_suffix(threshold, c" dBFS".as_ptr());
            }

            let hold = ffi::obs_properties_add_float_slider(
                props,
                c"hold_ms".as_ptr(),
                c"無音保持時間".as_ptr(),
                50.0,
                1000.0,
                1.0,
            );
            if !hold.is_null() {
                ffi::obs_property_float_set_suffix(hold, c" ms".as_ptr());
            }

            ffi::obs_properties_add_bool(
                props,
                c"comp_enabled".as_ptr(),
                c"コンプレッサーを有効にする".as_ptr(),
            );

            let comp_threshold = ffi::obs_properties_add_float_slider(
                props,
                c"comp_threshold_offset_db".as_ptr(),
                c"コンプ しきい値（目標レベル +）".as_ptr(),
                0.0,
                12.0,
                0.1,
            );
            if !comp_threshold.is_null() {
                ffi::obs_property_float_set_suffix(comp_threshold, c" dB".as_ptr());
            }

            let comp_ratio = ffi::obs_properties_add_float_slider(
                props,
                c"comp_ratio".as_ptr(),
                c"コンプ レシオ".as_ptr(),
                1.0,
                10.0,
                0.1,
            );
            if !comp_ratio.is_null() {
                ffi::obs_property_float_set_suffix(comp_ratio, c" :1".as_ptr());
            }

            let comp_attack = ffi::obs_properties_add_float_slider(
                props,
                c"comp_attack_ms".as_ptr(),
                c"コンプ アタック".as_ptr(),
                1.0,
                100.0,
                1.0,
            );
            if !comp_attack.is_null() {
                ffi::obs_property_float_set_suffix(comp_attack, c" ms".as_ptr());
            }

            let comp_release = ffi::obs_properties_add_float_slider(
                props,
                c"comp_release_ms".as_ptr(),
                c"コンプ リリース".as_ptr(),
                20.0,
                1000.0,
                1.0,
            );
            if !comp_release.is_null() {
                ffi::obs_property_float_set_suffix(comp_release, c" ms".as_ptr());
            }

            let comp_knee = ffi::obs_properties_add_float_slider(
                props,
                c"comp_knee_db".as_ptr(),
                c"コンプ ニー幅".as_ptr(),
                0.0,
                12.0,
                0.1,
            );
            if !comp_knee.is_null() {
                ffi::obs_property_float_set_suffix(comp_knee, c" dB".as_ptr());
            }

            let comp_mix = ffi::obs_properties_add_float_slider(
                props,
                c"comp_mix_percent".as_ptr(),
                c"コンプ ミックス（並列）".as_ptr(),
                0.0,
                100.0,
                1.0,
            );
            if !comp_mix.is_null() {
                ffi::obs_property_float_set_suffix(comp_mix, c" %".as_ptr());
            }

            ffi::obs_properties_add_bool(
                props,
                c"limiter_enabled".as_ptr(),
                c"リミッターを有効にする".as_ptr(),
            );

            let limiter_ceiling = ffi::obs_properties_add_float_slider(
                props,
                c"limiter_ceiling_dbfs".as_ptr(),
                c"リミッター シーリング".as_ptr(),
                -6.0,
                0.0,
                0.1,
            );
            if !limiter_ceiling.is_null() {
                ffi::obs_property_float_set_suffix(limiter_ceiling, c" dBFS".as_ptr());
            }

            let limiter_release = ffi::obs_properties_add_float_slider(
                props,
                c"limiter_release_ms".as_ptr(),
                c"リミッター リリース".as_ptr(),
                1.0,
                1000.0,
                1.0,
            );
            if !limiter_release.is_null() {
                ffi::obs_property_float_set_suffix(limiter_release, c" ms".as_ptr());
            }

            ffi::obs_properties_add_bool(props, c"bypass".as_ptr(), c"バイパス".as_ptr());

            let latency_text = if latency_ms < 0.05 {
                "内部遅延: 0 ms（OBS の音声ブロックは別）".to_string()
            } else {
                format!(
                    "内部遅延: 約 {latency_ms:.1} ms（先読みリミッター・OBS の音声ブロックは別）"
                )
            };
            if let Ok(text) = CString::new(latency_text) {
                ffi::obs_properties_add_text(
                    props,
                    c"latency".as_ptr(),
                    text.as_ptr(),
                    ffi::OBS_TEXT_INFO,
                );
            }
            // Keep the build time visible so local/uncommitted rebuilds can
            // be told apart in OBS even when the version number is unchanged.
            if let Ok(text) = CString::new(format!(
                "v{} ({})",
                env!("PLUGIN_VERSION"),
                env!("PLUGIN_BUILD_TIME")
            )) {
                ffi::obs_properties_add_text(
                    props,
                    c"version".as_ptr(),
                    text.as_ptr(),
                    ffi::OBS_TEXT_INFO,
                );
            }
        }

        props
    })
}

unsafe extern "C" fn apply_preset(
    _props: *mut ObsProperties,
    _property: *mut ObsProperty,
    data: *mut c_void,
) -> bool {
    guard(false, || {
        if data.is_null() {
            return false;
        }

        let (source, presets) = {
            let filter = unsafe { &*data.cast::<FilterData>() };
            (
                filter.source,
                filter
                    .presets
                    .iter()
                    .map(|entry| (entry.file.clone(), entry.preset))
                    .collect::<Vec<_>>(),
            )
        };
        if source.is_null() || presets.is_empty() {
            return false;
        }

        let settings = unsafe { ffi::obs_source_get_settings(source) };
        if settings.is_null() {
            return false;
        }

        let selected_ptr = unsafe { ffi::obs_data_get_string(settings, c"preset".as_ptr()) };
        let selected = if selected_ptr.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(selected_ptr) }
                .to_string_lossy()
                .into_owned()
        };
        let Some((file, preset)) = presets
            .iter()
            .find(|(name, _)| name == &selected)
            .cloned()
            .or_else(|| presets.first().cloned())
        else {
            unsafe { ffi::obs_data_release(settings) };
            return false;
        };

        unsafe {
            ffi::obs_data_set_double(settings, c"target_dbfs".as_ptr(), preset.target_dbfs as f64);

            ffi::obs_data_set_double(settings, c"max_gain_db".as_ptr(), preset.max_gain_db as f64);
            ffi::obs_data_set_double(settings, c"min_gain_db".as_ptr(), preset.min_gain_db as f64);

            ffi::obs_data_set_double(settings, c"attack_ms".as_ptr(), preset.attack_ms as f64);
            ffi::obs_data_set_double(settings, c"release_ms".as_ptr(), preset.release_ms as f64);

            ffi::obs_data_set_double(
                settings,
                c"silence_threshold_dbfs".as_ptr(),
                preset.silence_threshold_dbfs as f64,
            );
            ffi::obs_data_set_double(settings, c"hold_ms".as_ptr(), preset.hold_ms as f64);

            ffi::obs_data_set_bool(settings, c"comp_enabled".as_ptr(), preset.comp_enabled);
            ffi::obs_data_set_double(
                settings,
                c"comp_threshold_offset_db".as_ptr(),
                preset.comp_threshold_offset_db as f64,
            );
            ffi::obs_data_set_double(settings, c"comp_ratio".as_ptr(), preset.comp_ratio as f64);
            ffi::obs_data_set_double(
                settings,
                c"comp_attack_ms".as_ptr(),
                preset.comp_attack_ms as f64,
            );
            ffi::obs_data_set_double(
                settings,
                c"comp_release_ms".as_ptr(),
                preset.comp_release_ms as f64,
            );
            ffi::obs_data_set_double(
                settings,
                c"comp_knee_db".as_ptr(),
                preset.comp_knee_db as f64,
            );
            ffi::obs_data_set_double(
                settings,
                c"comp_mix_percent".as_ptr(),
                preset.comp_mix_percent as f64,
            );

            ffi::obs_data_set_bool(
                settings,
                c"limiter_enabled".as_ptr(),
                preset.limiter_enabled,
            );
            ffi::obs_data_set_double(
                settings,
                c"limiter_ceiling_dbfs".as_ptr(),
                preset.limiter_ceiling_dbfs as f64,
            );
            ffi::obs_data_set_double(
                settings,
                c"limiter_release_ms".as_ptr(),
                preset.limiter_release_ms as f64,
            );

            ffi::obs_data_set_bool(settings, c"bypass".as_ptr(), false);
            if let Ok(cfile) = CString::new(file.as_str()) {
                ffi::obs_data_set_string(settings, c"preset".as_ptr(), cfile.as_ptr());
            }

            ffi::obs_source_update(source, settings);
            ffi::obs_data_release(settings);
        }

        true
    })
}

fn presets_dir() -> Option<std::path::PathBuf> {
    let module = crate::module::obs_current_module();

    // Prefer a resolved preset file path. This works even when the module
    // data path is relative (legacy Windows layout).
    let probe = unsafe { ffi::obs_find_module_file(module, c"presets/standard.toml".as_ptr()) };
    if !probe.is_null() {
        let path = unsafe { CStr::from_ptr(probe) }
            .to_string_lossy()
            .into_owned();
        unsafe { ffi::bfree(probe.cast()) };
        if let Some(parent) = std::path::Path::new(&path).parent() {
            log(
                LOG_INFO,
                &format!("auto-gain-control: preset file found: {path}"),
            );
            return Some(parent.to_path_buf());
        }
    }

    let data_path = unsafe { ffi::obs_get_module_data_path(module) };
    if data_path.is_null() {
        log(LOG_WARNING, "auto-gain-control: module data path is null");
        return None;
    }
    let data_path = unsafe { CStr::from_ptr(data_path) }
        .to_string_lossy()
        .into_owned();
    Some(std::path::Path::new(&data_path).join("presets"))
}

fn log(level: c_int, message: &str) {
    if let Ok(message) = CString::new(message) {
        unsafe { ffi::blog(level, c"%s".as_ptr(), message.as_ptr()) };
    }
}

pub(crate) fn load_presets() -> Vec<PresetEntry> {
    let mut presets = Vec::new();
    let mut skipped = 0usize;
    let mut source = "(built-in)".to_string();

    if let Some(dir) = presets_dir() {
        source = dir.display().to_string();
        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                        continue;
                    }
                    let Some(file) = path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(str::to_owned)
                    else {
                        continue;
                    };
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        skipped += 1;
                        continue;
                    };
                    let Ok(preset) = crate::preset::parse(&text) else {
                        skipped += 1;
                        continue;
                    };
                    let display = parse_name(&text).unwrap_or_else(|| file.clone());
                    presets.push(PresetEntry {
                        file,
                        display,
                        preset,
                    });
                }
            }
            Err(err) => {
                log(
                    LOG_WARNING,
                    &format!(
                        "auto-gain-control: preset directory not readable: {} ({err})",
                        dir.display()
                    ),
                );
            }
        }
    }

    for (file, text) in BUILTIN_PRESETS {
        if presets.iter().any(|entry| entry.file == file) {
            continue;
        }
        if let Ok(preset) = crate::preset::parse(text) {
            presets.push(PresetEntry {
                file: file.to_string(),
                display: parse_name(text).unwrap_or_else(|| file.to_string()),
                preset,
            });
        }
    }

    presets.sort_by(|a, b| a.file.cmp(&b.file));
    log(
        LOG_INFO,
        &format!(
            "auto-gain-control: loaded {} preset(s) from {source} (skipped {skipped})",
            presets.len()
        ),
    );
    presets
}

pub(crate) unsafe fn read_params(settings: *mut ObsData) -> Params {
    Params {
        target_dbfs: unsafe { ffi::obs_data_get_double(settings, c"target_dbfs".as_ptr()) } as f32,

        max_gain_db: unsafe { ffi::obs_data_get_double(settings, c"max_gain_db".as_ptr()) } as f32,
        min_gain_db: unsafe { ffi::obs_data_get_double(settings, c"min_gain_db".as_ptr()) } as f32,

        attack_ms: unsafe { ffi::obs_data_get_double(settings, c"attack_ms".as_ptr()) } as f32,
        release_ms: unsafe { ffi::obs_data_get_double(settings, c"release_ms".as_ptr()) } as f32,

        silence_threshold_dbfs: unsafe {
            ffi::obs_data_get_double(settings, c"silence_threshold_dbfs".as_ptr())
        } as f32,
        hold_ms: unsafe { ffi::obs_data_get_double(settings, c"hold_ms".as_ptr()) } as f32,

        comp_enabled: unsafe { ffi::obs_data_get_bool(settings, c"comp_enabled".as_ptr()) },
        comp_threshold_offset_db: unsafe {
            ffi::obs_data_get_double(settings, c"comp_threshold_offset_db".as_ptr())
        } as f32,
        comp_ratio: unsafe { ffi::obs_data_get_double(settings, c"comp_ratio".as_ptr()) } as f32,
        comp_attack_ms: unsafe { ffi::obs_data_get_double(settings, c"comp_attack_ms".as_ptr()) }
            as f32,
        comp_release_ms: unsafe { ffi::obs_data_get_double(settings, c"comp_release_ms".as_ptr()) }
            as f32,
        comp_knee_db: unsafe { ffi::obs_data_get_double(settings, c"comp_knee_db".as_ptr()) }
            as f32,
        comp_mix_percent: unsafe {
            ffi::obs_data_get_double(settings, c"comp_mix_percent".as_ptr())
        } as f32,

        limiter_enabled: unsafe { ffi::obs_data_get_bool(settings, c"limiter_enabled".as_ptr()) },
        limiter_ceiling_dbfs: unsafe {
            ffi::obs_data_get_double(settings, c"limiter_ceiling_dbfs".as_ptr())
        } as f32,
        limiter_release_ms: unsafe {
            ffi::obs_data_get_double(settings, c"limiter_release_ms".as_ptr())
        } as f32,

        bypass: unsafe { ffi::obs_data_get_bool(settings, c"bypass".as_ptr()) },
    }
}
