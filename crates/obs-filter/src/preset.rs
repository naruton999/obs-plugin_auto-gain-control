/// Preset values loaded from `presets/*.toml`.
///
/// Only the fields used by this plugin are stored. Unknown fields and the
/// `[reference]` section are ignored so that presets remain forward compatible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Preset {
    pub target_dbfs: f32,

    pub max_gain_db: f32,
    pub min_gain_db: f32,

    pub attack_ms: f32,
    pub release_ms: f32,

    pub silence_threshold_dbfs: f32,
    pub hold_ms: f32,

    pub comp_enabled: bool,
    pub comp_threshold_offset_db: f32,
    pub comp_ratio: f32,
    pub comp_attack_ms: f32,
    pub comp_release_ms: f32,
    pub comp_knee_db: f32,
    pub comp_mix_percent: f32,

    pub limiter_enabled: bool,
    pub limiter_ceiling_dbfs: f32,
    pub limiter_release_ms: f32,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            target_dbfs: -18.0,
            max_gain_db: 20.0,
            min_gain_db: -12.0,
            attack_ms: 10.0,
            release_ms: 300.0,
            silence_threshold_dbfs: -50.0,
            hold_ms: 250.0,
            comp_enabled: true,
            comp_threshold_offset_db: 6.0,
            comp_ratio: 2.5,
            comp_attack_ms: 10.0,
            comp_release_ms: 150.0,
            comp_knee_db: 6.0,
            comp_mix_percent: 100.0,
            limiter_enabled: true,
            limiter_ceiling_dbfs: -3.0,
            limiter_release_ms: 60.0,
        }
    }
}

#[cfg(not(test))]
pub(crate) struct PresetEntry {
    pub file: String,
    pub display: String,
    pub preset: Preset,
}

/// Reads the top-level `name` field used as the UI label.
pub(crate) fn parse_name(text: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            break;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "name" {
            let value = value.trim().trim_matches('"');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub(crate) fn parse(text: &str) -> Result<Preset, String> {
    let mut preset = Preset::default();
    let mut version = None;
    let mut section = "";

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            section = &line[1..line.len() - 1];
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();

        if section.is_empty() {
            if key == "schema_version" {
                version = value.parse::<i32>().ok();
            }
            continue;
        }

        if section == "agc" {
            match key {
                "target_dbfs" => preset.target_dbfs = parse_f32(value)?,
                "max_gain_db" => preset.max_gain_db = parse_f32(value)?,
                "min_gain_db" => preset.min_gain_db = parse_f32(value)?,
                "attack_ms" => preset.attack_ms = parse_f32(value)?,
                "release_ms" => preset.release_ms = parse_f32(value)?,
                "silence_threshold_dbfs" => {
                    preset.silence_threshold_dbfs = parse_f32(value)?;
                }
                "hold_ms" => preset.hold_ms = parse_f32(value)?,
                _ => {}
            }
        } else if section == "compressor" {
            match key {
                "enabled" => preset.comp_enabled = value == "true",
                "threshold_offset_db" => preset.comp_threshold_offset_db = parse_f32(value)?,
                "ratio" => preset.comp_ratio = parse_f32(value)?,
                "attack_ms" => preset.comp_attack_ms = parse_f32(value)?,
                "release_ms" => preset.comp_release_ms = parse_f32(value)?,
                "knee_db" => preset.comp_knee_db = parse_f32(value)?,
                "mix_percent" => preset.comp_mix_percent = parse_f32(value)?,
                _ => {}
            }
        } else if section == "limiter" {
            match key {
                "enabled" => preset.limiter_enabled = value == "true",
                "ceiling_dbfs" => preset.limiter_ceiling_dbfs = parse_f32(value)?,
                "release_ms" => preset.limiter_release_ms = parse_f32(value)?,
                _ => {}
            }
        }
    }

    match version {
        Some(1) => Ok(preset),
        Some(other) => Err(format!("unsupported schema_version: {other}")),
        None => Err("missing schema_version".to_string()),
    }
}

fn parse_f32(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .map_err(|_| format!("invalid number: {value}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_preset() {
        let text = include_str!("../../../presets/standard.toml");
        let preset = parse(text).unwrap();
        assert_eq!(parse_name(text).as_deref(), Some("標準"));
        assert_eq!(preset.target_dbfs, -18.0);
        assert_eq!(preset.max_gain_db, 20.0);
        assert_eq!(preset.min_gain_db, -12.0);
        assert_eq!(preset.attack_ms, 10.0);
        assert_eq!(preset.release_ms, 300.0);
        assert_eq!(preset.silence_threshold_dbfs, -50.0);
        assert_eq!(preset.hold_ms, 250.0);
        assert!(preset.comp_enabled);
        assert_eq!(preset.comp_threshold_offset_db, 6.0);
        assert_eq!(preset.comp_ratio, 2.5);
        assert_eq!(preset.comp_attack_ms, 10.0);
        assert_eq!(preset.comp_release_ms, 150.0);
        assert_eq!(preset.comp_knee_db, 6.0);
        assert_eq!(preset.comp_mix_percent, 100.0);
        assert!(preset.limiter_enabled);
        assert_eq!(preset.limiter_ceiling_dbfs, -3.0);
        assert_eq!(preset.limiter_release_ms, 60.0);
    }

    #[test]
    fn parses_hundredth_db_values() {
        let text = r#"
schema_version = 1
name = "精密設定"

[agc]
target_dbfs = -18.03
max_gain_db = 19.97
min_gain_db = -11.98
attack_ms = 5.0
release_ms = 250.0
silence_threshold_dbfs = -50.01
hold_ms = 200.0

[compressor]
enabled = true
threshold_offset_db = 5.97
ratio = 2.47
attack_ms = 7.0
release_ms = 180.0
knee_db = 6.03
mix_percent = 99.97

[limiter]
enabled = true
ceiling_dbfs = -1.03
release_ms = 59.97
"#;
        let preset = parse(text).unwrap();
        assert_eq!(parse_name(text).as_deref(), Some("精密設定"));
        assert_eq!(preset.target_dbfs, -18.03);
        assert_eq!(preset.max_gain_db, 19.97);
        assert_eq!(preset.min_gain_db, -11.98);
        assert_eq!(preset.silence_threshold_dbfs, -50.01);
        assert_eq!(preset.comp_threshold_offset_db, 5.97);
        assert_eq!(preset.comp_knee_db, 6.03);
        assert_eq!(preset.limiter_ceiling_dbfs, -1.03);
    }

    #[test]
    fn ignores_unknown_fields_and_reference_section() {
        let text = r#"
schema_version = 1
name = "テスト"
unknown = 1

[agc]
target_dbfs = -20.0
future_field = true

[compressor]
enabled = false
ratio = 4.0
future_field = true

[limiter]
ceiling_dbfs = -2.5
future_field = true

[reference]
limiter = { threshold_db = -1.0, release_ms = 60.0 }
"#;
        let preset = parse(text).unwrap();
        assert_eq!(preset.target_dbfs, -20.0);
        assert_eq!(preset.max_gain_db, 20.0);
        assert_eq!(preset.release_ms, 300.0);
        assert!(!preset.comp_enabled);
        assert_eq!(preset.comp_ratio, 4.0);
        assert!(preset.limiter_enabled);
        assert_eq!(preset.limiter_ceiling_dbfs, -2.5);
    }

    #[test]
    fn old_presets_without_dynamics_sections_use_defaults() {
        let text = r#"
schema_version = 1
name = "旧形式"

[agc]
target_dbfs = -18.0
"#;
        let preset = parse(text).unwrap();
        assert!(preset.comp_enabled);
        assert_eq!(preset.comp_ratio, 2.5);
        assert!(preset.limiter_enabled);
        assert_eq!(preset.limiter_ceiling_dbfs, -3.0);
        assert_eq!(preset.limiter_release_ms, 60.0);
    }

    #[test]
    fn rejects_unsupported_schema() {
        let text = "schema_version = 2\n[agc]\ntarget_dbfs = -18.0\n";
        assert!(parse(text).is_err());
    }

    #[test]
    fn rejects_missing_schema() {
        assert!(parse("[agc]\ntarget_dbfs = -18.0\n").is_err());
    }
}
