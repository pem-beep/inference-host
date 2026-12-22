//! Own Docker flags here. A definition supplies only image, GPU choice and
//! arguments after the image. No arbitrary host mounts or Docker options.
use super::{Cli, LaunchPlan, Preset};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Docker {
    image: String,
    #[serde(default)]
    gpu: bool,
}

pub(crate) fn validate_image(image: &str) -> Result<(), String> {
    if !image.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !image.chars().all(|c| c.is_ascii_alphanumeric() || "._-/:@".contains(c))
    {
        return Err("Expected a local Docker image reference".into());
    }
    Ok(())
}

impl Docker {
    pub(super) fn validate(&self) -> Result<(), String> {
        validate_image(&self.image)
    }

    pub(super) fn plan(
        &self,
        cli: &Cli,
        model: &Path,
        preset: &Preset,
    ) -> Result<LaunchPlan, String> {
        let host = std::path::absolute(model).map_err(|e| e.to_string())?;
        let source = host
            .to_str()
            .ok_or("Docker requires a Unicode model path")?;
        if source.contains([',', '"', '\r', '\n']) {
            return Err("Docker model paths cannot contain commas, quotes or line breaks".into());
        }
        let file = host
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Missing model filename")?;
        let target = format!("/models/{file}");
        let mut args = vec![
            "run".into(),
            "--pull=never".into(),
            "--rm".into(),
            "-d".into(),
            "--label".into(),
            "llm-control-panel.managed=true".into(),
            "-p".into(),
            "127.0.0.1:8080:8080".into(),
            "--mount".into(),
            format!("type=bind,source={source},target={target},readonly"),
        ];
        if self.gpu {
            args.extend(["--gpus".into(), "all".into()]);
        }
        args.push(self.image.clone());
        args.extend(cli.arguments(Path::new(&target), preset)?);
        Ok(LaunchPlan {
            program: "docker".into(),
            args,
            requires_restart: true,
            working_dir: None,
        })
    }
}
