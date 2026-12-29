use anyhow::{ensure, Context, Result};
use ort::session::{builder::GraphOptimizationLevel, Session};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use tracing::warn;

pub const CONFIG_NAME: &str = "model.toml";
pub const MAX_MANUAL_GAP: usize = 5;
const DEFAULT_TIME_GAP: usize = 2;
const TIME_GAP_METADATA_KEY: &str = "training_time_gap";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeGap {
    #[default]
    Auto,
    #[serde(untagged)]
    Frames(usize),
}

impl TimeGap {
    fn valid(self) -> bool {
        match self {
            Self::Auto => true,
            Self::Frames(n) => (1..=MAX_MANUAL_GAP).contains(&n),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let gap = match value {
            "auto" => Self::Auto,
            _ => Self::Frames(value.parse().ok()?),
        };
        gap.valid().then_some(gap)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GapSettings {
    pub training: Option<usize>,
    pub selection: TimeGap,
}

impl GapSettings {
    pub fn automatic(self) -> usize {
        self.training.unwrap_or(DEFAULT_TIME_GAP)
    }

    pub fn effective(self) -> usize {
        match self.selection {
            TimeGap::Auto => self.automatic(),
            TimeGap::Frames(n) => n,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TensorInfo {
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelConfig {
    pub time_gap: Option<TimeGap>,
    pub producer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weights: Vec<String>,
    pub inputs: Vec<TensorInfo>,
    pub outputs: Vec<TensorInfo>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

impl ModelConfig {
    fn inspect(session: &Session, folder: &Path) -> Self {
        let tensors = |ports: &[ort::value::Outlet]| {
            ports
                .iter()
                .map(|port| TensorInfo {
                    name: port.name().to_owned(),
                    kind: port.dtype().to_string(),
                })
                .collect()
        };
        let metadata = session.metadata().ok();
        let mut custom = BTreeMap::new();
        if let Some(meta) = &metadata {
            for key in meta.custom_keys().unwrap_or_default() {
                if let Some(value) = meta.custom(&key) {
                    custom.insert(key, value);
                }
            }
        }
        let mut weights = Vec::new();
        if let Ok(entries) = fs::read_dir(folder) {
            for file in entries.flatten() {
                if is_weights_path(&file.path()) && file.path().is_file() {
                    weights.push(file.file_name().to_string_lossy().into_owned());
                }
            }
            weights.sort();
        }
        Self {
            time_gap: (session.inputs().len() == 2).then_some(TimeGap::Auto),
            weights,
            producer: metadata
                .and_then(|m| m.producer())
                .filter(|s| !s.is_empty()),
            inputs: tensors(session.inputs()),
            outputs: tensors(session.outputs()),
            metadata: custom,
        }
    }

    pub fn gap_settings(&self) -> Option<GapSettings> {
        (self.inputs.len() == 2).then(|| GapSettings {
            training: self
                .metadata
                .get(TIME_GAP_METADATA_KEY)
                .and_then(|v| v.trim().parse().ok())
                .filter(|&n| n > 0),
            selection: self.time_gap.unwrap_or_default(),
        })
    }

    pub fn read(folder: &Path) -> Result<Self> {
        let path = folder.join(CONFIG_NAME);
        let config: Self = toml::from_str(&fs::read_to_string(&path)?)
            .with_context(|| format!("Invalid {}", path.display()))?;
        ensure!(
            config.time_gap.unwrap_or_default().valid(),
            "Invalid time_gap in {}. Use \"auto\" or 1–{MAX_MANUAL_GAP}.",
            path.display()
        );
        Ok(config)
    }

    fn write(&self, folder: &Path) -> Result<()> {
        // Background inspection and the live session can finish at the same time.
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let content = toml::to_string_pretty(self)?;
        let path = folder.join(CONFIG_NAME);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let temp = folder.join(format!(".{CONFIG_NAME}.{}.{id}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let written = file.write_all(content.as_bytes());
        drop(file);
        let saved = written.and_then(|_| fs::rename(&temp, &path));
        if saved.is_err() {
            let _ = fs::remove_file(temp);
        }
        saved.with_context(|| format!("Could not save {}", path.display()))
    }

    pub fn save_gap(folder: &Path, gap: TimeGap) -> Result<()> {
        ensure!(gap.valid(), "Invalid time gap");
        let mut config = Self::read(folder)?;
        ensure!(config.inputs.len() == 2, "This model has no support frame");
        config.time_gap = Some(gap);
        config.write(folder)
    }

    /// The live graph always determines the input count and training gap.
    /// Only the user's choice is taken from the saved snapshot.
    pub fn for_session(session: &Session, folder: &Path) -> Self {
        let mut config = Self::inspect(session, folder);
        if folder.join(CONFIG_NAME).exists() {
            match Self::read(folder) {
                Ok(saved) if config.time_gap.is_some() => config.time_gap = saved.time_gap,
                Ok(_) => {}
                Err(e) => warn!("Could not read model settings, using Auto: {e:#}"),
            }
        } else if let Err(e) = config.write(folder) {
            warn!(
                "Could not create model settings in {}: {e:#}",
                folder.display()
            );
        }
        config
    }

    /// Inspect older imports once, without building a TensorRT engine or starting capture.
    pub fn open(folder: &Path, runtime: &Path) -> Result<Self> {
        if folder.join(CONFIG_NAME).try_exists()? {
            return Self::read(folder);
        }
        ort::init_from(runtime)?.commit();
        let session = Session::builder()?
            .with_intra_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_optimization_level(GraphOptimizationLevel::Disable)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(model_path(folder))?;
        if folder.join(CONFIG_NAME).try_exists()? {
            return Self::read(folder);
        }
        let config = Self::inspect(&session, folder);
        config.write(folder)?;
        Ok(config)
    }
}

pub fn model_path(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_owned();
    name.push(".onnx");
    folder.join(name)
}

pub fn valid_model_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(part)) if part == name)
        && parts.next().is_none()
        && !name.contains(['/', '\\', ':'])
}

fn is_weights_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("data") || ext.eq_ignore_ascii_case("weight"))
}

/// Publish only complete imports. Keep external data under its original ONNX filename.
pub fn import_model(
    directory: &Path,
    name: &str,
    onnx: &Path,
    weights: Option<&Path>,
    runtime: &Path,
) -> Result<PathBuf> {
    ensure!(valid_model_name(name), "Invalid model name");
    let folder = directory.join(name);
    let target = model_path(&folder);
    let data = weights.map(|source| folder.join(source.file_name().unwrap_or_default()));
    if let Some(path) = &data {
        ensure!(is_weights_path(path), "Invalid weights filename");
    }
    fs::create_dir_all(directory)?;
    fs::create_dir(&folder).with_context(|| format!("Could not create {}", folder.display()))?;
    let result = (|| -> Result<()> {
        fs::copy(onnx, &target).context("Could not copy ONNX model")?;
        if let (Some(source), Some(dest)) = (weights, &data) {
            fs::copy(source, dest).context("Could not copy external weights")?;
        }
        ModelConfig::open(&folder, runtime).context("Could not inspect the imported model")?;
        Ok(())
    })();
    if let Err(error) = result {
        // Never remove an existing library entry or unrelated files.
        let _ = fs::remove_file(target);
        if let Some(path) = data {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(&folder);
        return Err(error);
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(inputs: usize, gap: &str) -> ModelConfig {
        ModelConfig {
            time_gap: (inputs == 2).then_some(TimeGap::Auto),
            producer: None,
            weights: vec![],
            inputs: (0..inputs)
                .map(|i| TensorInfo {
                    name: format!("input{i}"),
                    kind: "Tensor<f32>(batch, 3, height, width)".to_owned(),
                })
                .collect(),
            outputs: vec![],
            metadata: BTreeMap::from([(TIME_GAP_METADATA_KEY.to_owned(), gap.to_owned())]),
        }
    }

    #[test]
    fn only_temporal_models_use_the_training_gap() {
        assert!(config(1, "4").gap_settings().is_none());
        assert_eq!(config(2, " 4 ").gap_settings().unwrap().effective(), 4);
        for missing in ["", "0", "-1", "bad"] {
            let gap = config(2, missing).gap_settings().unwrap();
            assert_eq!(gap.training, None);
            assert_eq!(gap.effective(), DEFAULT_TIME_GAP);
        }
        assert!(TimeGap::parse("0").is_none());
        assert!(TimeGap::parse(&(MAX_MANUAL_GAP + 1).to_string()).is_none());
    }

    #[test]
    fn settings_round_trip_without_changing_the_training_metadata() {
        let root = std::env::temp_dir().join(format!("sonostyle-config-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let original = config(2, "4");
        original.write(&root).unwrap();
        assert!(ModelConfig::save_gap(&root, TimeGap::Frames(0)).is_err());
        assert_eq!(ModelConfig::read(&root).unwrap(), original);
        ModelConfig::save_gap(&root, TimeGap::Frames(3)).unwrap();
        let saved = ModelConfig::read(&root).unwrap();
        assert_eq!(saved.gap_settings().unwrap().effective(), 3);
        assert_eq!(saved.metadata, original.metadata);
        ModelConfig::save_gap(&root, TimeGap::Auto).unwrap();
        assert_eq!(ModelConfig::read(&root).unwrap(), original);
        config(1, "").write(&root).unwrap();
        assert!(ModelConfig::save_gap(&root, TimeGap::Frames(2)).is_err());
        fs::remove_file(root.join(CONFIG_NAME)).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn failed_import_leaves_no_partial_entry_or_overwritten_model() {
        let dir = std::env::temp_dir().join(format!("sonostyle-import-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let missing = dir.join("absent.onnx");
        let folder = dir.join("demo");
        assert!(import_model(&dir, "demo", &missing, None, &missing).is_err());
        assert!(!folder.exists());
        fs::create_dir(&folder).unwrap();
        let path = model_path(&folder);
        fs::write(&path, "original").unwrap();
        assert!(import_model(&dir, "demo", &missing, None, &missing).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn imports_stay_in_one_new_directory() {
        for name in ["", "..", ".", "foo/bar", "../a", "/a", "a\\b", "C:foo"] {
            assert!(!valid_model_name(name));
        }
        assert!(valid_model_name("model.v2"));
        assert_eq!(
            model_path(Path::new("model.v2")),
            Path::new("model.v2/model.v2.onnx")
        );
    }
}
