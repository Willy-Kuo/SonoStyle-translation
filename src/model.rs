use std::collections::VecDeque;
use std::fs;
use std::path;

use ndarray::{Array3, Array4, ArrayView3, ArrayViewD};
use ort::{ep, init, session::Session};
use tracing::{error as log_error, info};

use crate::{
    error::ModelError,
    model_config::{GapSettings, ModelConfig, TimeGap},
};

/// Name of the supporting-frame input of a temporal model (NEGCUT+WAIT `*_wait.onnx` exports).
const SUPPORT_INPUT_NAME: &str = "support";

/// The last `gap` preprocessed frames, so a temporal model can be fed frame t-gap as its support.
pub struct FrameHistory {
    gap: usize,
    frames: VecDeque<Array4<f32>>,
}

impl FrameHistory {
    pub fn new(gap: usize) -> Self {
        let gap = gap.max(1);
        Self {
            gap,
            frames: VecDeque::new(),
        }
    }

    pub fn gap(&self) -> usize {
        self.gap
    }

    /// Frame t-gap, or `None` while fewer than `gap` frames of `current`'s shape have been seen
    /// (the caller then uses the current frame itself, as the model was trained to do).
    pub fn support(&self, current: &Array4<f32>) -> Option<&Array4<f32>> {
        if self.frames.len() < self.gap {
            return None;
        }
        self.frames
            .front()
            .filter(|frame| frame.shape() == current.shape())
    }

    /// Record the frame just processed. A change of frame shape (e.g. a new crop) restarts the history.
    pub fn push(&mut self, frame: Array4<f32>) {
        if self
            .frames
            .back()
            .is_some_and(|last| last.shape() != frame.shape())
        {
            self.frames.clear();
        }
        self.frames.push_back(frame);
        while self.frames.len() > self.gap {
            self.frames.pop_front();
        }
    }
}

/// Second input of a temporal model: a supporting frame from `gap` frames earlier.
pub struct TemporalInput {
    /// Position of the support input in the session's input order.
    pub support_idx: usize,
    pub settings: GapSettings,
    pub history: FrameHistory,
}

impl TemporalInput {
    pub fn set_time_gap(&mut self, selection: TimeGap) {
        self.settings.selection = selection;
        let gap = self.settings.effective();
        if gap != self.history.gap() {
            self.history = FrameHistory::new(gap);
        }
    }
}

pub struct Model {
    pub session: Session,
    pub model_path: path::PathBuf,
    pub input_shape: Vec<i64>,
    pub output_shape: Vec<i64>,
    /// Set for two-input temporal models (current frame + supporting frame t-gap).
    pub temporal: Option<TemporalInput>,
}

impl Model {
    pub fn new(
        model_path: path::PathBuf,
        cache_path: path::PathBuf,
        dylib_path: Option<path::PathBuf>,
    ) -> Result<Self, ModelError> {
        if !model_path.exists() {
            return Err(ModelError::FileNotFound {
                path: model_path.clone(),
            });
        }

        fs::create_dir_all(&cache_path).map_err(|e| {
            ModelError::SessionInit(format!("Failed to create cache folder: {}", e))
        })?;

        if let Some(path) = dylib_path {
            ort::init_from(path)
                .map_err(|e| {
                    ModelError::SessionInit(format!("Failed to set the dynamic library: {}", e))
                })?
                .commit();
        }

        let session = Session::builder()
            .map_err(|e| {
                ModelError::SessionInit(format!("Failed to create SessionBuilder: {}", e))
            })?
            .with_intra_threads(4)
            .map_err(|e| ModelError::SessionInit(format!("Failed to set intra_threads: {}", e)))?
            .with_execution_providers([
                ep::TensorRT::default()
                    .with_engine_cache(true)
                    .with_engine_cache_path(cache_path.to_string_lossy().to_string())
                    .build()
                    .error_on_failure(),
                ep::CUDA::default().build().error_on_failure(),
            ])
            .map_err(|e| {
                ModelError::SessionInit(format!("Failed to set ExecutionProvider: {}", e))
            })?
            .commit_from_file(&model_path)
            .map_err(|e| {
                ModelError::SessionInit(format!(
                    "Failed to load model file '{}': {}",
                    model_path.to_string_lossy(),
                    e
                ))
            })?;

        Self::from_session(model_path, session)
    }

    fn from_session(model_path: path::PathBuf, session: Session) -> Result<Self, ModelError> {
        let folder = model_path
            .parent()
            .ok_or_else(|| ModelError::SessionInit("Missing model directory".into()))?;
        let config = ModelConfig::for_session(&session, folder);
        let temporal = match session.inputs().len() {
            1 => None,
            2 => {
                let support_idx = session
                    .inputs()
                    .iter()
                    .position(|input| input.name() == SUPPORT_INPUT_NAME)
                    .unwrap_or(1);
                let settings = config.gap_settings().ok_or_else(|| {
                    ModelError::SessionInit("Missing temporal settings".into())
                })?;
                Some(TemporalInput {
                    support_idx,
                    settings,
                    history: FrameHistory::new(settings.effective()),
                })
            }
            n => {
                return Err(ModelError::SessionInit(format!(
                    "Unsupported model: {} inputs (expected 1, or 2 for a temporal model with a '{}' input)",
                    n, SUPPORT_INPUT_NAME
                )))
            }
        };
        let image_idx = match &temporal {
            Some(t) => 1 - t.support_idx,
            None => 0,
        };

        let input_shape = session.inputs()[image_idx]
            .dtype()
            .tensor_shape()
            .ok_or_else(|| ModelError::SessionInit("Failed to get input tensor shape".to_string()))?
            .to_vec();
        let output_shape = session
            .outputs()
            .first()
            .ok_or_else(|| ModelError::SessionInit("Model has no output".into()))?
            .dtype()
            .tensor_shape()
            .ok_or_else(|| {
                ModelError::SessionInit("Failed to get output tensor shape".to_string())
            })?
            .to_vec();

        let input_names: Vec<&str> = session.inputs().iter().map(|i| i.name()).collect();

        info!(
            "Model loaded successfully: {} (inputs: {:?} {:?}, output: {:?}{})",
            model_path.to_string_lossy(),
            input_names,
            input_shape,
            output_shape,
            match &temporal {
                Some(t) => format!(
                    ", temporal: '{}' = frame t-{}",
                    input_names[t.support_idx],
                    t.history.gap()
                ),
                None => String::new(),
            }
        );

        Ok(Self {
            session: session,
            model_path: model_path,
            input_shape: input_shape,
            output_shape: output_shape,
            temporal: temporal,
        })
    }

    pub fn init() {
        if !init().commit() {
            log_error!("ORT Runtime initialization failed");
        }
    }

    pub fn preprocess(&self, input: &ArrayView3<u8>) -> Array4<f32> {
        let shape = input.shape();
        let in_h = shape[0];
        let in_w = shape[1];
        let in_c = shape[2];

        let target_c = if self.input_shape[1] == -1 {
            in_c
        } else {
            self.input_shape[1] as usize
        };

        let target_h = if self.input_shape[2] == -1 {
            // 256
            in_h
        } else {
            self.input_shape[2] as usize
        };

        let target_w = if self.input_shape[3] == -1 {
            // 256
            in_w
        } else {
            self.input_shape[3] as usize
        };

        let h_ratio = in_h as f32 / target_h as f32;
        let w_ratio = in_w as f32 / target_w as f32;

        let resized_array = Array3::from_shape_fn((target_h, target_w, target_c), |(y, x, c)| {
            let src_y = ((y as f32 * h_ratio) as usize).min(in_h - 1);
            let src_x = ((x as f32 * w_ratio) as usize).min(in_w - 1);

            if target_c == 1 {
                let r = input[[src_y, src_x, 0]] as f32;
                let g = input[[src_y, src_x, 1]] as f32;
                let b = input[[src_y, src_x, 2]] as f32;

                0.299 * r + 0.587 * g + 0.114 * b
            } else {
                input[[src_y, src_x, c]] as f32
            }
        });

        let input_f32 = resized_array.mapv(|x| x as f32);

        let input_chw = input_f32.permuted_axes([2, 0, 1]);

        let input_nchw = input_chw.insert_axis(ndarray::Axis(0));

        input_nchw.as_standard_layout().into_owned()
    }

    pub fn postprocess(output: ArrayViewD<f32>) -> Result<Array3<u8>, ModelError> {
        let shape = output.shape();

        let (c, h, w) = if shape.len() == 4 {
            (shape[1], shape[2], shape[3])
        } else {
            (shape[0], shape[1], shape[2])
        };

        let output_chw = output
            .into_shape_with_order((c, h, w))
            .map_err(|e| ModelError::Postprocess(format!("Reshape to CHW failed: {}", e)))?;

        let output_hwc = output_chw.permuted_axes([1, 2, 0]);

        let output_u8 = output_hwc.mapv(|x| {
            let val = (x * 0.5 + 0.5) * 255.0;
            val.clamp(0.0, 255.0) as u8
        });

        Ok(output_u8.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_gaps_uses_the_right_frame_and_restores_auto() {
        let mut temporal = TemporalInput {
            support_idx: 1,
            settings: GapSettings {
                training: Some(3),
                selection: TimeGap::Auto,
            },
            history: FrameHistory::new(3),
        };
        let frame = |value| Array4::from_elem((1, 3, 2, 2), value);
        for n in 1..=3 {
            temporal.history.push(frame(n as f32));
        }
        temporal.set_time_gap(TimeGap::Frames(3));
        assert_eq!(temporal.history.support(&frame(4.)), Some(&frame(1.)));
        temporal.set_time_gap(TimeGap::Frames(1));
        assert_eq!(temporal.history.support(&frame(4.)), None);
        temporal.history.push(frame(4.));
        assert_eq!(temporal.history.support(&frame(5.)), Some(&frame(4.)));
        temporal.set_time_gap(TimeGap::Auto);
        assert_eq!(temporal.history.gap(), 3);
        assert_eq!(temporal.history.support(&frame(5.)), None);
    }
}
